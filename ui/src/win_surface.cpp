#include "win_surface.hpp"

#include <QGuiApplication>
#include <QFileInfo>
#include <QImageReader>
#include <QDir>
#include <QQuickWindow>
#include <QRegion>
#include <QScreen>
#include <QTimer>
#include <QScopedValueRollback>
#include <QMouseEvent>
#include <QPlatformSurfaceEvent>
#include <QUrl>
#include <QVariantMap>
#include <cmath>
#include <algorithm>
#include <cwchar>
#include <string>
#include <utility>
#include <vector>
#include <shellapi.h>
#include <appmodel.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propsys.h>
#include <commdlg.h>
#include <dwmapi.h>

#include "taskbar_target_identity.hpp"

namespace {
constexpr UINT kAppBarCallbackMsg = WM_APP + 0x41;
QHash<HWINEVENTHOOK, WinSurfaceHelper *> layerWatchers;

QScreen *findQtScreenByName(const QString &screenName) {
    if (!screenName.isEmpty()) {
        for (QScreen *s : QGuiApplication::screens()) {
            if (s && s->name().compare(screenName, Qt::CaseInsensitive) == 0) {
                return s;
            }
        }
    }
    return QGuiApplication::primaryScreen();
}

struct MonitorLookupCtx {
    QString targetDevice;
    HMONITOR foundMon{nullptr};
    MONITORINFOEXW foundInfo{};
};

BOOL CALLBACK enumMonitorProc(HMONITOR hMon, HDC, LPRECT, LPARAM lParam) {
    auto *ctx = reinterpret_cast<MonitorLookupCtx *>(lParam);
    MONITORINFOEXW info{};
    info.cbSize = sizeof(MONITORINFOEXW);
    if (GetMonitorInfoW(hMon, &info)) {
        const QString dev = QString::fromWCharArray(info.szDevice);
        if (dev.compare(ctx->targetDevice, Qt::CaseInsensitive) == 0) {
            ctx->foundMon = hMon;
            ctx->foundInfo = info;
            return FALSE;
        }
    }
    return TRUE;
}

bool resolveMonitor(const QString &screenName, HMONITOR &outMon, MONITORINFOEXW &outInfo) {
    if (!screenName.isEmpty()) {
        MonitorLookupCtx ctx;
        ctx.targetDevice = screenName;
        EnumDisplayMonitors(nullptr, nullptr, enumMonitorProc, reinterpret_cast<LPARAM>(&ctx));
        if (ctx.foundMon) {
            outMon = ctx.foundMon;
            outInfo = ctx.foundInfo;
            return true;
        }
    }
    POINT origin{0, 0};
    outMon = MonitorFromPoint(origin, MONITOR_DEFAULTTOPRIMARY);
    outInfo = {};
    outInfo.cbSize = sizeof(MONITORINFOEXW);
    return GetMonitorInfoW(outMon, &outInfo) != FALSE;
}

struct TraySearchCtx {
    RECT monRect;
    int foundHeight{0};
};

constexpr PROPERTYKEY kAppUserModelIdKey = {
    {0x9F4C2855, 0x9F79, 0x4B39, {0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3}}, 5
};

struct ComApartment {
    HRESULT result{CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED)};

    ~ComApartment() {
        if (SUCCEEDED(result)) {
            CoUninitialize();
        }
    }

    bool ready() const {
        return SUCCEEDED(result) || result == RPC_E_CHANGED_MODE;
    }
};

struct RecentEntry {
    std::wstring label;
    std::wstring path;
};

struct TaskbarTarget {
    explicit TaskbarTarget(const QVariantMap &row)
        : hwnd(reinterpret_cast<HWND>(row.value("hwnd").toULongLong())),
          pid(row.value("pid").toUInt()), image(row.value("exe_path").toString().toStdWString()),
          created(row.value("process_created").toString().toULongLong()) {}

    HWND hwnd;
    DWORD pid;
    std::wstring image;
    ULONGLONG created;

    HANDLE open(DWORD access = 0) const {
        HANDLE process = nullptr;
        if (!openValidatedTaskbarTarget(hwnd, pid, image, created, access, &process)) return nullptr;
        if (access & PROCESS_TERMINATE) {
            using CriticalCheck = BOOL (WINAPI *)(HANDLE, PBOOL);
            static const auto isCritical = reinterpret_cast<CriticalCheck>(
                GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "IsProcessCritical"));
            BOOL critical = TRUE;
            DWORD shellPid = 0;
            GetWindowThreadProcessId(GetShellWindow(), &shellPid);
            const auto name = QFileInfo(QString::fromStdWString(image)).fileName().toLower();
            if (pid == GetCurrentProcessId() || pid == shellPid || name == "explorer.exe"
                || name == "celestia-x1.exe" || name == "applicationframehost.exe"
                || name == "svchost.exe" || name == "dllhost.exe" || name == "rundll32.exe"
                || !isCritical || !isCritical(process, &critical) || critical) {
                CloseHandle(process);
                return nullptr;
            }
        }
        return process;
    }

    bool valid(DWORD access = 0) const {
        HANDLE process = open(access);
        if (!process) return false;
        CloseHandle(process);
        return true;
    }
};

QString appUserModelIdForWindow(HWND hwnd) {
    IPropertyStore *store = nullptr;
    if (FAILED(SHGetPropertyStoreForWindow(hwnd, IID_PPV_ARGS(&store))) || !store) {
        return {};
    }
    PROPVARIANT value;
    PropVariantInit(&value);
    QString appId;
    if (SUCCEEDED(store->GetValue(kAppUserModelIdKey, &value))) {
        if (value.vt == VT_LPWSTR && value.pwszVal) {
            appId = QString::fromWCharArray(value.pwszVal);
        } else if (value.vt == VT_BSTR && value.bstrVal) {
            appId = QString::fromWCharArray(value.bstrVal, static_cast<int>(std::wcslen(value.bstrVal)));
        }
    }
    PropVariantClear(&value);
    store->Release();
    return appId.trimmed();
}

std::vector<RecentEntry> recentEntriesForApp(const QString &appId) {
    std::vector<RecentEntry> entries;
    if (appId.isEmpty()) {
        return entries;
    }

    IApplicationDocumentLists *lists = nullptr;
    if (FAILED(CoCreateInstance(
            CLSID_ApplicationDocumentLists, nullptr, CLSCTX_INPROC_SERVER,
            IID_PPV_ARGS(&lists))) || !lists) {
        return entries;
    }
    const std::wstring appIdWide = appId.toStdWString();
    if (FAILED(lists->SetAppID(appIdWide.c_str()))) {
        lists->Release();
        return entries;
    }

    IObjectArray *objects = nullptr;
    if (FAILED(lists->GetList(ADLT_RECENT, 16, IID_PPV_ARGS(&objects))) || !objects) {
        lists->Release();
        return entries;
    }

    UINT count = 0;
    if (SUCCEEDED(objects->GetCount(&count))) {
        entries.reserve(std::min<UINT>(count, 16));
        for (UINT index = 0; index < count && entries.size() < 16; ++index) {
            IUnknown *unknown = nullptr;
            if (FAILED(objects->GetAt(index, IID_PPV_ARGS(&unknown))) || !unknown) {
                continue;
            }

            std::wstring path;
            std::wstring label;
            IShellItem *shellItem = nullptr;
            if (SUCCEEDED(unknown->QueryInterface(IID_PPV_ARGS(&shellItem))) && shellItem) {
                PWSTR rawPath = nullptr;
                if (SUCCEEDED(shellItem->GetDisplayName(SIGDN_FILESYSPATH, &rawPath)) && rawPath) {
                    path = rawPath;
                    CoTaskMemFree(rawPath);
                }
                PWSTR rawLabel = nullptr;
                if (SUCCEEDED(shellItem->GetDisplayName(SIGDN_NORMALDISPLAY, &rawLabel)) && rawLabel) {
                    label = rawLabel;
                    CoTaskMemFree(rawLabel);
                }
                shellItem->Release();
            } else {
                IShellLinkW *link = nullptr;
                if (SUCCEEDED(unknown->QueryInterface(IID_PPV_ARGS(&link))) && link) {
                    std::vector<wchar_t> pathBuffer(32768);
                    WIN32_FIND_DATAW findData{};
                    if (SUCCEEDED(link->GetPath(pathBuffer.data(), static_cast<int>(pathBuffer.size()),
                                                &findData, SLGP_RAWPATH))
                        && pathBuffer.front() != L'\0') {
                        path = pathBuffer.data();
                    }
                    std::vector<wchar_t> labelBuffer(1024);
                    if (SUCCEEDED(link->GetDescription(labelBuffer.data(), static_cast<int>(labelBuffer.size())))
                        && labelBuffer.front() != L'\0') {
                        label = labelBuffer.data();
                    }
                    link->Release();
                }
            }
            unknown->Release();

            // Only advertise available local documents and folders. A shortcut
            // to a program with arguments is not itself a recent document.
            if (path.size() < 3 || path[1] != L':' || path[2] != L'\\'
                || GetDriveTypeW(path.substr(0, 3).c_str()) != DRIVE_FIXED
                || GetFileAttributesW(path.c_str()) == INVALID_FILE_ATTRIBUTES) {
                continue;
            }
            const auto suffix = QFileInfo(QString::fromStdWString(path)).suffix().toLower();
            if (suffix == "exe" || suffix == "lnk" || suffix == "cmd" || suffix == "bat"
                || suffix == "com" || suffix == "url" || suffix == "ps1") continue;
            if (label.empty()) {
                const size_t separator = path.find_last_of(L"\\/");
                label = separator == std::wstring::npos ? path : path.substr(separator + 1);
            }
            entries.push_back({std::move(label), std::move(path)});
        }
    }
    objects->Release();
    lists->Release();
    return entries;
}

QString safeProcessLabel(const std::wstring &imagePath) {
    const size_t separator = imagePath.find_last_of(L"\\/");
    const std::wstring baseName = separator == std::wstring::npos ? imagePath : imagePath.substr(separator + 1);
    QString label = QString::fromWCharArray(baseName.c_str());
    for (qsizetype index = 0; index < label.size(); ++index) {
        if (!label.at(index).isPrint()) {
            label[index] = QLatin1Char(' ');
        }
    }
    if (label.size() > 120) {
        label.truncate(120);
    }
    return label;
}

BOOL CALLBACK enumTrayProc(HWND hwnd, LPARAM lParam) {
    if (!IsWindowVisible(hwnd)) {
        return TRUE;
    }
    wchar_t cls[64]{};
    const int len = GetClassNameW(hwnd, cls, 64);
    if (len <= 0) {
        return TRUE;
    }
    const QString name = QString::fromWCharArray(cls, len);
    if (name != QStringLiteral("Shell_TrayWnd") && name != QStringLiteral("Shell_SecondaryTrayWnd")) {
        return TRUE;
    }
    auto *ctx = reinterpret_cast<TraySearchCtx *>(lParam);
    RECT rc{};
    if (!GetWindowRect(hwnd, &rc)) {
        return TRUE;
    }
    const bool horizOverlap = rc.right > ctx->monRect.left && rc.left < ctx->monRect.right;
    if (horizOverlap && rc.bottom >= ctx->monRect.bottom - 2 && rc.top > ctx->monRect.top && rc.top < ctx->monRect.bottom) {
        const int h = ctx->monRect.bottom - rc.top;
        if (h > 6) {
            ctx->foundHeight = h;
            return FALSE;
        }
    }
    return TRUE;
}

int queryVisibleTaskbarPhysicalHeight(const RECT &monRect) {
    TraySearchCtx ctx{monRect, 0};
    EnumWindows(enumTrayProc, reinterpret_cast<LPARAM>(&ctx));
    return ctx.foundHeight;
}
// Registration follows the Qt window. Never create a platform surface during a lookup.
HWND layerHandle(QWindow *window) {
    return window && window->handle() ? reinterpret_cast<HWND>(window->winId()) : nullptr;
}
} // namespace

void CALLBACK WinSurfaceHelper::layerReordered(HWINEVENTHOOK hook, DWORD, HWND window,
    LONG, LONG, DWORD, DWORD) {
    if (window != GetDesktopWindow()) return;
    if (auto *helper = layerWatchers.value(hook)) helper->queueLayerCheck();
}

WinSurfaceHelper::WinSurfaceHelper(QObject *parent) : QObject(parent) {
    // Never install a global WH_MOUSE_LL hook on the Qt GUI thread (causes system-wide cursor freezes
    // and scroll lag whenever Qt initializes/paints). Poll mouse button rising edge ONLY when needed.
    m_outsideClickTimer.setInterval(55);
    connect(&m_outsideClickTimer, &QTimer::timeout, this, [this]() {
        const bool down = ((GetAsyncKeyState(VK_LBUTTON) & 0x8000) != 0)
                       || ((GetAsyncKeyState(VK_RBUTTON) & 0x8000) != 0)
                       || ((GetAsyncKeyState(VK_MBUTTON) & 0x8000) != 0);
        if (down && !m_prevMouseDown) {
            POINT pt{};
            if (GetCursorPos(&pt)) {
                emit outsideMousePressed(pt.x, pt.y);
            }
        }
        m_prevMouseDown = down;
    });
    if (qApp) {
        qApp->installNativeEventFilter(this);
        connect(qApp, &QGuiApplication::focusWindowChanged, this, &WinSurfaceHelper::queueLayerCheck);
        // Qt's native filter cannot see another process splitting a popup from its backdrop.
        m_layerReorderHook = SetWinEventHook(EVENT_OBJECT_REORDER, EVENT_OBJECT_REORDER,
            nullptr, &WinSurfaceHelper::layerReordered, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if (m_layerReorderHook) layerWatchers.insert(m_layerReorderHook, this);
        else qWarning("Cannot watch shell layer reordering: %lu", GetLastError());
    }
}

void WinSurfaceHelper::setOutsideClickWatch(bool active) {
    if (active) {
        m_prevMouseDown = ((GetAsyncKeyState(VK_LBUTTON) & 0x8000) != 0)
                       || ((GetAsyncKeyState(VK_RBUTTON) & 0x8000) != 0)
                       || ((GetAsyncKeyState(VK_MBUTTON) & 0x8000) != 0);
        if (!m_outsideClickTimer.isActive()) {
            m_outsideClickTimer.start();
        }
    } else {
        m_outsideClickTimer.stop();
        m_prevMouseDown = false;
    }
}

WinSurfaceHelper::~WinSurfaceHelper() {
    m_outsideClickTimer.stop();
    if (m_layerReorderHook) {
        layerWatchers.remove(m_layerReorderHook);
        UnhookWinEvent(m_layerReorderHook);
    }
    if (qApp) {
        qApp->removeNativeEventFilter(this);
    }
    for (void *rawThumb : std::as_const(m_thumbnails)) {
        if (rawThumb) {
            DwmUnregisterThumbnail(reinterpret_cast<HTHUMBNAIL>(rawThumb));
        }
    }
    m_thumbnails.clear();
    unregisterAllAppBars();
    if (m_appIconBig) {
        DestroyIcon(m_appIconBig);
        m_appIconBig = nullptr;
    }
    if (m_appIconSmall) {
        DestroyIcon(m_appIconSmall);
        m_appIconSmall = nullptr;
    }
}

void WinSurfaceHelper::configureShellWindow(QWindow *window, bool noActivate, bool clickThrough) {
    if (!window) {
        return;
    }
    // Qt's show/activation policy must agree with the native style, including hover/reply changes.
    window->setProperty("_celestiaNoActivate", noActivate);
    window->setProperty("_celestiaClickThrough", clickThrough);
    window->setFlag(Qt::WindowDoesNotAcceptFocus, noActivate);
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    style &= ~(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_BORDER);
    style |= WS_POPUP;
    SetWindowLongPtrW(hwnd, GWL_STYLE, style);

    SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);

    LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    exStyle |= WS_EX_TOOLWINDOW;
    exStyle &= ~WS_EX_APPWINDOW;
    if (noActivate) {
        exStyle |= WS_EX_NOACTIVATE;
    } else {
        exStyle &= ~WS_EX_NOACTIVATE;
    }
    if (clickThrough) {
        exStyle |= (WS_EX_TRANSPARENT | WS_EX_LAYERED);
    } else {
        exStyle &= ~WS_EX_TRANSPARENT;
    }
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, exStyle);

    BOOL disableTransitions = TRUE;
    DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &disableTransitions, sizeof(disableTransitions));
    constexpr DWORD kDwmwaWindowCornerPreference = 33;
    int cornerPref = 1; // DWMWCP_DONOTROUND
    DwmSetWindowAttribute(hwnd, kDwmwaWindowCornerPreference, &cornerPref, sizeof(cornerPref));

    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    );
}

void WinSurfaceHelper::configureAppWindow(QWindow *window) {
    if (!window) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    // Keep clean frameless style without Win32 thick rectangular frame/border behind rounded QML corners
    LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    style &= ~(WS_CAPTION | WS_THICKFRAME | WS_BORDER);
    style |= (WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU);
    SetWindowLongPtrW(hwnd, GWL_STYLE, style);

    LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    exStyle &= ~(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
    exStyle |= WS_EX_APPWINDOW;
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, exStyle);
    if (window->objectName() == QStringLiteral("celestiaShellSettings")) {
        SetPropW(hwnd, L"Celestia.X1.ShellSettings", hwnd);
    }

    // Disable DWM rectangular frame/border & extend alpha transparency cleanly across entire client area
    constexpr DWORD kDwmwaWindowCornerPreference = 33;
    int cornerPref = 1; // DWMWCP_DONOTROUND (QML draws our exact radius: 16 anti-aliased curve!)
    DwmSetWindowAttribute(hwnd, kDwmwaWindowCornerPreference, &cornerPref, sizeof(cornerPref));
    constexpr DWORD kDwmwaBorderColor = 34;
    DWORD colorNone = 0xFFFFFFFEu; // DWMWA_COLOR_NONE
    DwmSetWindowAttribute(hwnd, kDwmwaBorderColor, &colorNone, sizeof(colorNone));
    MARGINS margins{-1, -1, -1, -1};
    DwmExtendFrameIntoClientArea(hwnd, &margins);

    // Attach Celestia-X1 embedded executable icon to HWND (Taskbar, Alt+Tab, Taskbar Peek!)
    if (!m_appIconBig && !m_appIconSmall) {
        wchar_t exePath[MAX_PATH]{};
        if (GetModuleFileNameW(nullptr, exePath, MAX_PATH) > 0) {
            ExtractIconExW(exePath, 0, &m_appIconBig, &m_appIconSmall, 1);
        }
    }
    if (m_appIconBig) {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, reinterpret_cast<LPARAM>(m_appIconBig));
    }
    if (m_appIconSmall) {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, reinterpret_cast<LPARAM>(m_appIconSmall));
    }

    SetWindowPos(
        hwnd,
        HWND_NOTOPMOST,
        0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    );
}

void WinSurfaceHelper::focusShellWindow(QWindow *window) {
    HWND hwnd = layerHandle(window);
    if (!hwnd || !window->isVisible()) {
        return;
    }

    window->setProperty("_celestiaNoActivate", false);
    window->setFlag(Qt::WindowDoesNotAcceptFocus, false);
    hwnd = layerHandle(window);
    if (!hwnd) return;
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & ~WS_EX_NOACTIVATE);

    // Settings also uses this path to restore focus after a native picker.
    const bool appWindow = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_APPWINDOW) != 0;
    // Never share a busy foreground application's input queue with the shell GUI.
    SetWindowPos(hwnd, appWindow ? HWND_NOTOPMOST : HWND_TOPMOST, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    SetForegroundWindow(hwnd);
    SetActiveWindow(hwnd);
    SetFocus(hwnd);
    window->requestActivate();

    // Activating a transparent popup raises only its HWND, leaving its backdrop behind.
    enforceZOrder();
    Q_ASSERT(!appWindow || !(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST));
}

void WinSurfaceHelper::registerShellLayer(QWindow *window, const QString &screenName, const QString &role) {
    static const QHash<QString, QPointer<QWindow> ScreenLayers::*> roles{
        {"frame", &ScreenLayers::frame}, {"bar", &ScreenLayers::bar}, {"tooltip", &ScreenLayers::tooltip},
        {"lyrics", &ScreenLayers::lyrics}, {"peek", &ScreenLayers::peek},
        {"popout", &ScreenLayers::popout}, {"drawer", &ScreenLayers::drawer},
        {"launcher", &ScreenLayers::launcher}, {"launchpad", &ScreenLayers::launchpad},
        {"osd", &ScreenLayers::osd}, {"notif_popup", &ScreenLayers::notifPopup}
    };
    const auto slot = roles.value(role);
    if (!window || !slot || !window->winId()) return;
    window->installEventFilter(this);
    const QString key = screenName.isEmpty() ? QStringLiteral("primary") : screenName;

    // Screen changes must move a window out of its old z-order band.
    m_layersByScreen.removeIf([window](auto it) {
        bool empty = true;
        for (auto member : roles) {
            auto &layer = it.value().*member;
            if (layer == window) layer.clear();
            if (layer) empty = false;
        }
        return empty;
    });
    auto &owner = m_layersByScreen[key].*slot;
    if (owner) {
        clearWindowThumbnail(owner);
        unregisterAppBar(owner);
        if (HWND hwnd = layerHandle(owner)) m_desktopWidgets.remove(reinterpret_cast<quintptr>(hwnd));
        owner->setProperty("_celestiaPopout", false);
        owner->setProperty("_celestiaRestorePending", false);
        owner->removeEventFilter(this);
        disconnect(owner, &QWindow::visibleChanged, this, &WinSurfaceHelper::queueLayerCheck);
    }
    owner = window;
    // Hover-open and fullscreen recovery may show a surface without activating it.
    if (role != QStringLiteral("lyrics") && role != QStringLiteral("peek")) {
        connect(window, &QWindow::visibleChanged, this, &WinSurfaceHelper::queueLayerCheck, Qt::UniqueConnection);
    } else {
        disconnect(window, &QWindow::visibleChanged, this, &WinSurfaceHelper::queueLayerCheck);
    }
    window->setProperty("_celestiaPopout", role == QStringLiteral("popout"));
    enforceZOrder();
}

bool WinSurfaceHelper::eventFilter(QObject *object, QEvent *event) {
    QPointer<QWindow> window = qobject_cast<QWindow *>(object);
    if (event->type() == QEvent::Hide && window) {
        if (m_lowMemoryRenderLoop) {
            QTimer::singleShot(2500, this, [this, window] {
                if (window && !window->isVisible() && m_lowMemoryRenderLoop) {
                    releaseWindowResources(window);
                }
            });
        }
    }
    if (event->type() != QEvent::PlatformSurface) return false;
    if (static_cast<QPlatformSurfaceEvent *>(event)->surfaceEventType() == QPlatformSurfaceEvent::SurfaceAboutToBeDestroyed) {
        window->setProperty("_celestiaRestorePending", false);
        if (HWND h = layerHandle(window)) {
            clearWindowThumbnail(window);
            m_desktopWidgets.remove(reinterpret_cast<quintptr>(h));
            unregisterAppBar(window);
        }
    } else {
        // Let Qt finish creating the HWND before restoring native styles and desktop pins.
        window->setProperty("_celestiaRestorePending", true);
        QMetaObject::invokeMethod(this, [this, window] {
            if (!layerHandle(window) || !window->property("_celestiaRestorePending").toBool()) return;
            window->setProperty("_celestiaRestorePending", false);
            if (window->property("_celestiaDesktopWidget").toBool()) {
                configureDesktopWidget(window, m_widgetsEditMode);
                return;
            }
            configureShellWindow(window, window->property("_celestiaNoActivate").toBool(),
                                 window->property("_celestiaClickThrough").toBool());
            for (const auto &layers : std::as_const(m_layersByScreen)) {
                if (layers.lyrics == window) setLyricsLayerMode(window, m_lyricsLayerMode, m_lyricsExpanded);
            }
            emit shellSurfaceCreated(window);
            queueLayerCheck();
        }, Qt::QueuedConnection);
    }
    return false;
}

void WinSurfaceHelper::queueLayerCheck() {
    if (m_arrangingLayers || m_layerCheckQueued) return;
    m_layerCheckQueued = true;
    QMetaObject::invokeMethod(this, [this] {
        m_layerCheckQueued = false;
        arrangeLayers(true);
    }, Qt::QueuedConnection);
}

void WinSurfaceHelper::enforceZOrder() {
    arrangeLayers(false);
}

void WinSurfaceHelper::arrangeLayers(bool repairOnly) {
    if (m_arrangingLayers) return;
    QScopedValueRollback<bool> guard(m_arrangingLayers, true);
    // Keep content and its shared background in a single topmost band.
    constexpr UINT flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    for (auto it = m_layersByScreen.cbegin(); it != m_layersByScreen.cend(); ++it) {
        const ScreenLayers &l = it.value();
        const bool lyricsOnTop = (m_lyricsLayerMode == QStringLiteral("always_on_top"))
                                 || (m_lyricsLayerMode == QStringLiteral("normal") && m_lyricsExpanded);
        // Reconcile only after Qt has finished its show/hide and creation events.
        if (repairOnly) {
            for (const auto &window : {l.frame, l.drawer, l.popout, l.launcher, l.launchpad}) {
                const HWND h = layerHandle(window);
                if (h && window->isVisible() && (!IsWindowVisible(h) || IsIconic(h))) {
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                    if (auto *quick = qobject_cast<QQuickWindow *>(window.data())) quick->update();
                }
            }
        }
        HWND ordered[11] = {
            layerHandle(l.peek), layerHandle(l.notifPopup), layerHandle(l.launchpad), layerHandle(l.launcher),
            layerHandle(l.drawer), layerHandle(l.popout), layerHandle(l.osd),
            lyricsOnTop ? layerHandle(l.lyrics) : nullptr, layerHandle(l.tooltip), layerHandle(l.bar),
            layerHandle(l.frame),
        };
        int validCount = 0;
        for (HWND h : ordered) {
            if (h && IsWindowVisible(h) && !IsIconic(h)) {
                ordered[validCount++] = h;
            }
        }
        if (validCount == 0) {
            continue;
        }
        if (repairOnly) {
            // A later activation can split the band without changing visibility.
            // Check topmost state at both ends of the band and consecutive HWNDs throughout.
            bool intact = (GetWindowLongPtrW(ordered[0], GWL_EXSTYLE) & WS_EX_TOPMOST) != 0
                          && (GetWindowLongPtrW(ordered[validCount - 1], GWL_EXSTYLE) & WS_EX_TOPMOST) != 0;
            for (int i = 1; intact && i < validCount; ++i) {
                HWND above = GetWindow(ordered[i], GW_HWNDPREV);
                while (above && !IsWindowVisible(above)) above = GetWindow(above, GW_HWNDPREV);
                if (above != ordered[i - 1]) {
                    intact = false;
                }
            }
            if (intact) continue;
        }
        // Apply sequential SetWindowPos rather than mixing HWND_TOPMOST and un-committed sibling
        // handles in a single DeferWindowPos batch, guaranteeing ScreenFrame never slips behind popouts.
        HWND prev = HWND_TOPMOST;
        for (int i = 0; i < validCount; ++i) {
            if (SetWindowPos(ordered[i], prev, 0, 0, 0, 0, flags)) prev = ordered[i];
        }
    }
}

QVariantList WinSurfaceHelper::registeredHwnds() const {
    QVariantList list;
    for (auto it = m_layersByScreen.cbegin(); it != m_layersByScreen.cend(); ++it) {
        const ScreenLayers &layers = it.value();
        for (const auto &layer : {layers.frame, layers.bar, layers.tooltip, layers.lyrics, layers.peek, layers.popout,
                                  layers.drawer, layers.launcher, layers.launchpad, layers.osd, layers.notifPopup}) {
            if (HWND h = layerHandle(layer); h && IsWindow(h))
                list.append(static_cast<qulonglong>(reinterpret_cast<uintptr_t>(h)));
        }
    }
    return list;
}

bool WinSurfaceHelper::pointInsideWindow(QWindow *window, int x, int y) const {
    HWND target = layerHandle(window);
    if (!target || !IsWindow(target)) {
        return false;
    }
    POINT point{x, y};
    HWND hit = WindowFromPoint(point);
    return hit && (hit == target || GetAncestor(hit, GA_ROOT) == target);
}

QVariantMap WinSurfaceHelper::monitorMetrics(QWindow *window, const QString &screenName, bool taskbarHidden) {
    QVariantMap out;
    HMONITOR mon = nullptr;
    MONITORINFOEXW mi{};
    resolveMonitor(screenName, mon, mi);

    QScreen *qtScreen = findQtScreenByName(screenName);
    qreal dpr = 1.0;
    if (qtScreen && qtScreen->devicePixelRatio() > 0.0) {
        dpr = qtScreen->devicePixelRatio();
    } else if (window && window->devicePixelRatio() > 0.0) {
        dpr = window->devicePixelRatio();
    }

    const int physW = mi.rcMonitor.right - mi.rcMonitor.left;
    const int physH = mi.rcMonitor.bottom - mi.rcMonitor.top;
    const int physTaskbarH = taskbarHidden ? 0 : queryVisibleTaskbarPhysicalHeight(mi.rcMonitor);
    const int usablePhysH = physH - physTaskbarH;

    const RECT work = taskbarHidden ? mi.rcMonitor : mi.rcWork;
    out[QStringLiteral("workX")] = (work.left - mi.rcMonitor.left) / dpr;
    out[QStringLiteral("workY")] = (work.top - mi.rcMonitor.top) / dpr;
    out[QStringLiteral("workWidth")] = (work.right - work.left) / dpr;
    out[QStringLiteral("workHeight")] = (work.bottom - work.top) / dpr;

    out[QStringLiteral("x")] = qtScreen ? qtScreen->geometry().x() : 0;
    out[QStringLiteral("y")] = qtScreen ? qtScreen->geometry().y() : 0;
    out[QStringLiteral("width")] = static_cast<int>(std::round(physW / dpr));
    out[QStringLiteral("height")] = static_cast<int>(std::round(usablePhysH / dpr));
    out[QStringLiteral("fullHeight")] = static_cast<int>(std::round(physH / dpr));
    out[QStringLiteral("taskbarHeight")] = static_cast<int>(std::round(physTaskbarH / dpr));
    out[QStringLiteral("dpr")] = dpr;
    return out;
}

void WinSurfaceHelper::placeFlushOnScreen(
    QWindow *window,
    const QString &screenName,
    int localLeft,
    int localTop,
    int logicalWidth,
    int logicalHeight
) {
    if (!window) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    HMONITOR mon = nullptr;
    MONITORINFOEXW mi{};
    resolveMonitor(screenName, mon, mi);

    QScreen *qtScreen = findQtScreenByName(screenName);
    qreal dpr = 1.0;
    if (qtScreen && qtScreen->devicePixelRatio() > 0.0) {
        dpr = qtScreen->devicePixelRatio();
    } else if (window->devicePixelRatio() > 0.0) {
        dpr = window->devicePixelRatio();
    }

    const int physX = mi.rcMonitor.left + static_cast<int>(std::round(localLeft * dpr));
    const int physY = mi.rcMonitor.top + static_cast<int>(std::round(localTop * dpr));
    const int physW = static_cast<int>(std::round(logicalWidth * dpr));
    const int physH = static_cast<int>(std::round(logicalHeight * dpr));

    RECT curRc{};
    if (GetWindowRect(hwnd, &curRc)) {
        if (curRc.left == physX && curRc.top == physY
            && (curRc.right - curRc.left) == physW
            && (curRc.bottom - curRc.top) == physH) {
            return;
        }
    }

    // Never call enforceZOrder() here — SWP_NOZORDER preserves z-order without triggering DWM redraw flicker!
    SetWindowPos(hwnd, HWND_TOPMOST, physX, physY, physW, physH, SWP_NOACTIVATE | SWP_NOZORDER);
}

void WinSurfaceHelper::registerAppBar(QWindow *window, const QString &screenName, const QString &edge, int logicalSize, bool taskbarHidden) {
    if (!window || logicalSize <= 0) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    int edgeCode = 0; // 0=left, 1=right, 2=top, 3=bottom
    UINT uEdge = ABE_LEFT;
    if (edge == QStringLiteral("right")) {
        edgeCode = 1;
        uEdge = ABE_RIGHT;
    } else if (edge == QStringLiteral("top")) {
        edgeCode = 2;
        uEdge = ABE_TOP;
    } else if (edge == QStringLiteral("bottom")) {
        edgeCode = 3;
        uEdge = ABE_BOTTOM;
    }

    HMONITOR mon = nullptr;
    MONITORINFOEXW mi{};
    resolveMonitor(screenName, mon, mi);

    QScreen *qtScreen = findQtScreenByName(screenName);
    qreal dpr = 1.0;
    if (qtScreen && qtScreen->devicePixelRatio() > 0.0) {
        dpr = qtScreen->devicePixelRatio();
    } else if (window->devicePixelRatio() > 0.0) {
        dpr = window->devicePixelRatio();
    }

    const int physSize = static_cast<int>(std::round(logicalSize * dpr));
    const int physTaskbarH = taskbarHidden ? 0 : queryVisibleTaskbarPhysicalHeight(mi.rcMonitor);
    const int monL = mi.rcMonitor.left;
    const int monT = mi.rcMonitor.top;
    const int monR = mi.rcMonitor.right;
    const int monB = mi.rcMonitor.bottom - physTaskbarH;

    const quintptr key = reinterpret_cast<quintptr>(hwnd);
    const QString cacheSig = QStringLiteral("%1:%2:%3:%4:%5:%6:%7:%8")
        .arg(edgeCode).arg(physSize).arg(monL).arg(monT).arg(monR).arg(monB)
        .arg(dpr).arg(taskbarHidden);
    if (m_registeredAppBarWidths.value(key) == cacheSig) return;

    APPBARDATA abd{};
    abd.cbSize = sizeof(APPBARDATA);
    abd.hWnd = hwnd;
    abd.uCallbackMessage = kAppBarCallbackMsg;
    if (!m_registeredAppBarWidths.contains(key)) SHAppBarMessage(ABM_NEW, &abd);
    m_registeredAppBarWidths.insert(key, cacheSig);

    abd.uEdge = uEdge;
    if (uEdge == ABE_LEFT) {
        abd.rc = {monL, monT, monL + physSize, monB};
    } else if (uEdge == ABE_RIGHT) {
        abd.rc = {monR - physSize, monT, monR, monB};
    } else if (uEdge == ABE_TOP) {
        abd.rc = {monL, monT, monR, monT + physSize};
    } else {
        abd.rc = {monL, monB - physSize, monR, monB};
    }

    SHAppBarMessage(ABM_QUERYPOS, &abd);
    if (uEdge == ABE_LEFT) {
        abd.rc.left = monL;
        abd.rc.right = monL + physSize;
    } else if (uEdge == ABE_RIGHT) {
        abd.rc.right = monR;
        abd.rc.left = monR - physSize;
    } else if (uEdge == ABE_TOP) {
        abd.rc.top = monT;
        abd.rc.bottom = monT + physSize;
    } else {
        abd.rc.bottom = monB;
        abd.rc.top = monB - physSize;
    }
    SHAppBarMessage(ABM_SETPOS, &abd);

    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        abd.rc.left,
        abd.rc.top,
        abd.rc.right - abd.rc.left,
        abd.rc.bottom - abd.rc.top,
        SWP_NOACTIVATE | SWP_NOZORDER
    );
    enforceZOrder();
}

void WinSurfaceHelper::unregisterAppBar(QWindow *window) {
    HWND hwnd = layerHandle(window);
    if (!hwnd) {
        return;
    }
    const quintptr key = reinterpret_cast<quintptr>(hwnd);
    if (!m_registeredAppBarWidths.remove(key)) {
        return;
    }

    APPBARDATA abd{};
    abd.cbSize = sizeof(APPBARDATA);
    abd.hWnd = hwnd;
    SHAppBarMessage(ABM_REMOVE, &abd);
}

void WinSurfaceHelper::unregisterAllAppBars() {
    const auto keys = m_registeredAppBarWidths.keys();
    for (quintptr key : keys) {
        APPBARDATA abd{};
        abd.cbSize = sizeof(APPBARDATA);
        abd.hWnd = reinterpret_cast<HWND>(key);
        SHAppBarMessage(ABM_REMOVE, &abd);
    }
    m_registeredAppBarWidths.clear();
}

void WinSurfaceHelper::configureDesktopWidget(QWindow *window, bool editMode) {
    if (!window) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    style &= ~(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_BORDER);
    style |= WS_POPUP;
    SetWindowLongPtrW(hwnd, GWL_STYLE, style);

    SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);

    LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    exStyle |= (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
    exStyle &= ~(WS_EX_APPWINDOW | WS_EX_TOPMOST);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, exStyle);

    BOOL disableTransitions = TRUE;
    DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &disableTransitions, sizeof(disableTransitions));
    constexpr DWORD kDwmwaWindowCornerPreference = 33;
    int cornerPref = 1; // DWMWCP_DONOTROUND
    DwmSetWindowAttribute(hwnd, kDwmwaWindowCornerPreference, &cornerPref, sizeof(cornerPref));

    window->installEventFilter(this);
    window->setProperty("_celestiaDesktopWidget", true);
    m_desktopWidgets.insert(reinterpret_cast<quintptr>(hwnd));
    m_widgetsEditMode = editMode;

    SetWindowPos(
        hwnd,
        editMode ? HWND_TOPMOST : HWND_BOTTOM,
        0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    );
    if (editMode) {
        enforceZOrder();
    }
}

void WinSurfaceHelper::configureWallpaperOverlay(QWindow *window) {
    if (!window) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd) {
        return;
    }

    LONG_PTR style = GetWindowLongPtrW(hwnd, GWL_STYLE);
    style &= ~(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU | WS_BORDER);
    style |= WS_POPUP;
    SetWindowLongPtrW(hwnd, GWL_STYLE, style);

    LONG_PTR exStyle = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    exStyle |= (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT);
    exStyle &= ~(WS_EX_APPWINDOW | WS_EX_TOPMOST);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, exStyle);

    BOOL disableTransitions = TRUE;
    DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &disableTransitions, sizeof(disableTransitions));

    SetWindowPos(
        hwnd,
        HWND_BOTTOM,
        0, 0, 0, 0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED
    );
}

void WinSurfaceHelper::unregisterDesktopWidget(QWindow *window) {
    if (!window || !window->property("_celestiaDesktopWidget").toBool()) return;
    window->removeEventFilter(this);
    window->setProperty("_celestiaDesktopWidget", false);
    window->setProperty("_celestiaRestorePending", false);
    if (HWND hwnd = layerHandle(window)) {
        m_desktopWidgets.remove(reinterpret_cast<quintptr>(hwnd));
    }
}

void WinSurfaceHelper::setDesktopWidgetsEditMode(bool editMode) {
    m_widgetsEditMode = editMode;
    for (quintptr key : std::as_const(m_desktopWidgets)) {
        HWND hwnd = reinterpret_cast<HWND>(key);
        if (hwnd && IsWindow(hwnd)) {
            SetWindowPos(
                hwnd,
                editMode ? HWND_TOPMOST : HWND_BOTTOM,
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
            );
        }
    }
    if (editMode) {
        enforceZOrder();
    }
}

void WinSurfaceHelper::sinkDesktopWidgets() {
    if (m_widgetsEditMode || m_desktopWidgets.isEmpty()) {
        return;
    }
    for (quintptr raw : std::as_const(m_desktopWidgets)) {
        HWND hwnd = reinterpret_cast<HWND>(raw);
        if (hwnd && IsWindow(hwnd)) {
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
            );
        }
    }
}

void WinSurfaceHelper::setLyricsLayerMode(QWindow *window, const QString &mode, bool expanded) {
    m_lyricsLayerMode = mode.isEmpty() ? QStringLiteral("always_on_top") : mode;
    m_lyricsExpanded = expanded;
    if (!window) {
        return;
    }

    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd || !IsWindow(hwnd)) {
        return;
    }
    const quintptr key = reinterpret_cast<quintptr>(hwnd);

    const bool desktop = m_lyricsLayerMode == QStringLiteral("desktop");
    const bool topmost = !desktop && (m_lyricsLayerMode != QStringLiteral("normal") || expanded);
    if (desktop) m_desktopWidgets.insert(key);
    else m_desktopWidgets.remove(key);
    const LONG_PTR ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    const LONG_PTR desired = desktop ? ex | WS_EX_NOACTIVATE : ex & ~WS_EX_NOACTIVATE;
    if (desired != ex) SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
    // Topmost is a z-order operation, not a frame change; an unchanged mode needs no redraw.
    if (desktop || topmost != bool(ex & WS_EX_TOPMOST)) {
        SetWindowPos(hwnd, desktop ? HWND_BOTTOM : topmost ? HWND_TOPMOST : HWND_NOTOPMOST,
                     0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

void WinSurfaceHelper::setLyricsMask(QWindow *window, const QRectF &pill, const QRectF &panel) {
    if (!window || !pill.isValid()) return;
    // Windows also clips drawing to this region; retain fractional antialiased edge pixels.
    QRegion mask(pill.adjusted(-1, -1, 1, 1).toAlignedRect());
    if (panel.isValid()) mask += panel.adjusted(-1, -1, 1, 1).toAlignedRect();
    if (auto *quick = qobject_cast<QQuickWindow *>(window)) {
        if (quick->property("_celestiaLyricsMask").value<QRegion>() == mask) return;
        quick->setProperty("_celestiaLyricsMask", QVariant::fromValue(mask));
        const auto generation = quick->property("_celestiaLyricsMaskGeneration").toULongLong() + 1;
        quick->setProperty("_celestiaLyricsMaskGeneration", generation);
        const auto covering = quick->mask() | mask;
        if (quick->mask() != covering) quick->setMask(covering);
        if (covering == mask) return;
        // A swap may already be in flight. Keep both extents until a subsequent frame is presented.
        const auto once = Qt::ConnectionType(Qt::QueuedConnection | Qt::SingleShotConnection);
        connect(quick, &QQuickWindow::frameSwapped, quick, [quick, mask, generation, once] {
            if (quick->property("_celestiaLyricsMaskGeneration").toULongLong() != generation) return;
            connect(quick, &QQuickWindow::frameSwapped, quick, [quick, mask, generation] {
                if (quick->property("_celestiaLyricsMaskGeneration").toULongLong() == generation && quick->mask() != mask)
                    quick->setMask(mask);
            }, once);
            quick->update();
        }, once);
        quick->update();
    } else if (window->mask() != mask) {
        window->setMask(mask);
    }
}

void WinSurfaceHelper::setLyricsClickThrough(QWindow *window, bool enabled) {
    if (!window) {
        return;
    }
    HWND hwnd = reinterpret_cast<HWND>(window->winId());
    if (!hwnd || !IsWindow(hwnd)) {
        return;
    }
    window->setProperty("_celestiaClickThrough", enabled);
    configureShellWindow(window, false, enabled);
    setLyricsLayerMode(window, m_lyricsLayerMode, m_lyricsExpanded);
}

QString WinSurfaceHelper::toFileUrl(const QString &localPath) const {
    if (localPath.isEmpty()) {
        return QString();
    }
    return QUrl::fromLocalFile(localPath).toString();
}

QSize WinSurfaceHelper::x1MediaSize(const QString &source) const {
    const QUrl url(source);
    const QString path = url.toLocalFile();
    if (!url.isLocalFile() || !url.host().isEmpty() || path.size() < 3
        || !path.at(0).isLetter() || path.mid(1, 2) != ":/") return {};
    const QFileInfo file(path);
    const auto ext = file.suffix().toLower();
    const bool gif = ext == "gif";
    if (!gif && ext != "png" && ext != "jpg" && ext != "jpeg") return {};
    if (!file.isFile() || file.size() > 16 * 1024 * 1024) return {};
    QImageReader reader(path);
    reader.setAutoDetectImageFormat(false);
    reader.setFormat(ext == "jpg" ? QByteArrayLiteral("jpeg") : ext.toLatin1());
    const auto size = reader.size();
    if (size.isEmpty() || qint64(size.width()) * size.height() > (gif ? 4194304 : 16777216)) return {};
    return size.boundedTo(QSize(512, 512)) == size ? size : size.scaled(512, 512, Qt::KeepAspectRatio);
}

QString WinSurfaceHelper::pickFileDialog(const QString &title, const QString &filterName, const QString &filterPattern) const {
    wchar_t fileBuf[MAX_PATH * 2] = {};
    QString filter = filterName + QChar('\0') + filterPattern + QChar('\0')
                   + QStringLiteral("All Files (*.*)") + QChar('\0') + QStringLiteral("*.*")
                   + QChar('\0') + QChar('\0');
    std::wstring wTitle = title.toStdWString();
    std::wstring wFilter = filter.toStdWString();

    OPENFILENAMEW ofn{};
    ofn.lStructSize = sizeof(ofn);
    ofn.hwndOwner = GetActiveWindow();
    ofn.lpstrTitle = wTitle.c_str();
    ofn.lpstrFilter = wFilter.c_str();
    ofn.lpstrFile = fileBuf;
    ofn.nMaxFile = static_cast<DWORD>(std::size(fileBuf));
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_NODEREFERENCELINKS;

    if (GetOpenFileNameW(&ofn)) {
        return QString::fromWCharArray(fileBuf);
    }
    return QString();
}

QString WinSurfaceHelper::pickFolderDialog(const QString &title) const {
    std::wstring wTitle = title.toStdWString();
    BROWSEINFOW bi{};
    bi.hwndOwner = GetActiveWindow();
    bi.lpszTitle = wTitle.c_str();
    bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_USENEWUI;
    PIDLIST_ABSOLUTE pidl = SHBrowseForFolderW(&bi);
    if (!pidl) {
        return QString();
    }
    wchar_t pathBuf[MAX_PATH * 2] = {};
    QString out;
    if (SHGetPathFromIDListW(pidl, pathBuf)) {
        out = QString::fromWCharArray(pathBuf);
    }
    CoTaskMemFree(pidl);
    return out;
}

bool WinSurfaceHelper::showWindowThumbnail(
    QWindow *destWindow,
    qulonglong srcHwndVal,
    int logicalX,
    int logicalY,
    int logicalW,
    int logicalH
) {
    if (!destWindow || srcHwndVal == 0 || logicalW <= 0 || logicalH <= 0) {
        return false;
    }
    clearWindowThumbnail(destWindow);

    HWND destHwnd = reinterpret_cast<HWND>(destWindow->winId());
    HWND srcHwnd = reinterpret_cast<HWND>(static_cast<uintptr_t>(srcHwndVal));
    if (!destHwnd || !srcHwnd || !IsWindow(srcHwnd)) {
        return false;
    }

    HTHUMBNAIL thumb = nullptr;
    if (FAILED(DwmRegisterThumbnail(destHwnd, srcHwnd, &thumb)) || !thumb) {
        return false;
    }

    qreal dpr = destWindow->devicePixelRatio();
    if (dpr <= 0.0) {
        dpr = 1.0;
    }

    const int boxX = static_cast<int>(std::round(logicalX * dpr));
    const int boxY = static_cast<int>(std::round(logicalY * dpr));
    const int boxW = static_cast<int>(std::round(logicalW * dpr));
    const int boxH = static_cast<int>(std::round(logicalH * dpr));

    SIZE srcSize{};
    int dstW = boxW;
    int dstH = boxH;
    if (SUCCEEDED(DwmQueryThumbnailSourceSize(thumb, &srcSize)) && srcSize.cx > 0 && srcSize.cy > 0) {
        const double sx = static_cast<double>(boxW) / static_cast<double>(srcSize.cx);
        const double sy = static_cast<double>(boxH) / static_cast<double>(srcSize.cy);
        const double scale = (sx < sy) ? sx : sy;
        dstW = std::max(1, static_cast<int>(std::round(srcSize.cx * scale)));
        dstH = std::max(1, static_cast<int>(std::round(srcSize.cy * scale)));
    }
    const int offX = boxX + (boxW - dstW) / 2;
    const int offY = boxY + (boxH - dstH) / 2;

    DWM_THUMBNAIL_PROPERTIES props{};
    props.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY;
    props.rcDestination = {offX, offY, offX + dstW, offY + dstH};
    props.opacity = 255;
    props.fVisible = TRUE;
    props.fSourceClientAreaOnly = FALSE;

    if (FAILED(DwmUpdateThumbnailProperties(thumb, &props))) {
        DwmUnregisterThumbnail(thumb);
        return false;
    }

    m_thumbnails.insert(reinterpret_cast<quintptr>(destHwnd), reinterpret_cast<void *>(thumb));
    return true;
}

void WinSurfaceHelper::clearWindowThumbnail(QWindow *destWindow) {
    HWND destHwnd = layerHandle(destWindow);
    if (!destHwnd) {
        return;
    }
    const quintptr key = reinterpret_cast<quintptr>(destHwnd);
    if (m_thumbnails.contains(key)) {
        void *rawThumb = m_thumbnails.take(key);
        if (rawThumb) {
            DwmUnregisterThumbnail(reinterpret_cast<HTHUMBNAIL>(rawThumb));
        }
    }
}

QVariantMap WinSurfaceHelper::taskbarMenu(QWindow *bar, QVariantList windows) {
    if (!bar || !bar->isVisible() || !bar->handle()) return {};
    if (std::none_of(m_layersByScreen.cbegin(), m_layersByScreen.cend(),
                     [bar](const ScreenLayers &layers) { return layers.bar == bar; })) return {};
    QVariantList targets, processes;
    QSet<DWORD> seen;
    QVariantMap primary;
    for (const auto &window : std::as_const(windows)) {
        auto row = window.toMap();
        const TaskbarTarget item(row);
        if (!item.valid()) continue;
        if (primary.isEmpty() || row.value("active").toBool()) primary = row;
        targets.append(row);
        if (!seen.contains(item.pid)) {
            row.insert("canEnd", item.valid(PROCESS_TERMINATE));
            processes.append(row);
            seen.insert(item.pid);
        }
    }
    if (targets.empty()) return {};

    ComApartment apartment;
    std::vector<RecentEntry> recent;
    const TaskbarTarget app(primary);
    const auto image = QDir::fromNativeSeparators(QString::fromStdWString(app.image));
    const bool isVSCode = image.endsWith("/Microsoft VS Code/Code.exe", Qt::CaseInsensitive);
    if (apartment.ready()) {
        QString appId = appUserModelIdForWindow(app.hwnd);
        if (appId.isEmpty()) {
            if (HANDLE process = app.open()) {
                wchar_t id[256]{};
                UINT32 length = 256;
                if (GetApplicationUserModelId(process, &length, id) == ERROR_SUCCESS)
                    appId = QString::fromWCharArray(id);
                CloseHandle(process);
            }
        }
        // Desktop apps can register a Shell ID without publishing it on their HWND.
        if (appId.isEmpty()) {
            wchar_t windowsDir[MAX_PATH]{};
            const UINT length = GetWindowsDirectoryW(windowsDir, MAX_PATH);
            if (length && length < MAX_PATH && image.compare(
                    QDir::fromNativeSeparators(QString::fromWCharArray(windowsDir)) + "/explorer.exe",
                    Qt::CaseInsensitive) == 0) {
                appId = QStringLiteral("Microsoft.Windows.Explorer");
            } else if (isVSCode) {
                appId = QStringLiteral("Microsoft.VisualStudioCode");
            }
        }
        recent = recentEntriesForApp(appId);
    }

    m_recentOwner = primary;
    m_recentOwner.insert("isVSCode", isVSCode);
    m_recentPaths.clear();
    QStringList labels;
    for (const auto &entry : recent) {
        labels.append(QString::fromStdWString(entry.label));
        m_recentPaths.append(QString::fromStdWString(entry.path));
    }
    return {{"name", safeProcessLabel(app.image)}, {"windows", targets},
            {"processes", processes}, {"recent", labels}};
}

bool WinSurfaceHelper::openTaskbarRecent(QWindow *popout, int index) {
    if (!popout || !popout->isVisible() || !popout->property("_celestiaPopout").toBool()
        || index < 0 || index >= m_recentPaths.size()) return false;
    const TaskbarTarget app(m_recentOwner);
    if (!app.valid()) return false;
    ComApartment apartment;
    const bool isVSCode = m_recentOwner.value("isVSCode").toBool();
    const std::wstring path = m_recentPaths.at(index).toStdWString();
    const std::wstring argument = L"\"" + path + L"\"";
    SHELLEXECUTEINFOW execute{};
    execute.cbSize = sizeof(execute);
    execute.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    execute.hwnd = reinterpret_cast<HWND>(popout->winId());
    execute.lpVerb = L"open";
    execute.lpFile = isVSCode ? app.image.c_str() : path.c_str();
    execute.lpParameters = isVSCode ? argument.c_str() : nullptr;
    execute.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&execute);
}

TaskbarEndButton::TaskbarEndButton() {
    setAcceptedMouseButtons(Qt::LeftButton);
    setCursor(Qt::PointingHandCursor);
}

void TaskbarEndButton::mousePressEvent(QMouseEvent *event) {
    m_pressed.clear();
    if (event->button() == Qt::LeftButton && window() && window()->property("_celestiaPopout").toBool()
        && window()->property("expanded").toBool() && window()->property("section") == "task_menu") {
        m_pressed = m_target;
    }
    event->setAccepted(!m_pressed.isEmpty());
}

void TaskbarEndButton::mouseReleaseEvent(QMouseEvent *event) {
    const auto pressed = std::exchange(m_pressed, {});
    if (event->button() != Qt::LeftButton || pressed.isEmpty() || pressed != m_target
        || !contains(event->position()) || !isVisible() || !isEnabled() || !window()
        || !window()->isVisible() || !window()->property("expanded").toBool()
        || window()->property("section") != "task_menu") return;
    HANDLE process = TaskbarTarget(pressed).open(PROCESS_TERMINATE);
    const bool ended = process && TerminateProcess(process, 1);
    if (process) CloseHandle(process);
    emit finished(ended);
}

bool WinSurfaceHelper::isNativeMenuOrPopupOpen(QWindow *ignoreWindow) const {
    // 1. Classic Win32 TrackPopupMenu window (`#32768` — Everything, Windhawk, Taskbar Hide, etc.)
    HWND menuWnd = FindWindowW(L"#32768", nullptr);
    if (menuWnd && IsWindowVisible(menuWnd)) {
        return true;
    }

    // 2. Custom Electron / Chromium / Qt tray context popup (Discord, Steam, YT Music)
    HWND fg = GetForegroundWindow();
    if (!fg || !IsWindowVisible(fg)) {
        return false;
    }
    if (ignoreWindow && reinterpret_cast<HWND>(ignoreWindow->winId()) == fg) {
        return false;
    }
    const LONG_PTR style = GetWindowLongPtrW(fg, GWL_STYLE);
    const bool isPopup = (style & WS_POPUP) != 0 && (style & WS_CAPTION) != WS_CAPTION;
    if (isPopup) {
        RECT rc{};
        if (GetWindowRect(fg, &rc)) {
            const int w = rc.right - rc.left;
            const int h = rc.bottom - rc.top;
            if (w >= 70 && w <= 480 && h >= 40 && h <= 760) {
                return true;
            }
        }
    }
    return false;
}

void WinSurfaceHelper::cancelNativeMenu() const {
    HWND menuWnd = FindWindowW(L"#32768", nullptr);
    if (!menuWnd || !IsWindowVisible(menuWnd)) return;
    HWND owner = GetWindow(menuWnd, GW_OWNER);
    if (owner) PostMessageW(owner, WM_CANCELMODE, 0, 0);
    PostMessageW(menuWnd, WM_CANCELMODE, 0, 0);
    PostMessageW(menuWnd, WM_KEYDOWN, VK_ESCAPE, 0);
    PostMessageW(menuWnd, WM_KEYUP, VK_ESCAPE, 0);
}

bool WinSurfaceHelper::cursorInWindow(QWindow *window) const {
    POINT cursor{};
    RECT bounds{};
    return window && GetCursorPos(&cursor)
        && GetWindowRect(reinterpret_cast<HWND>(window->winId()), &bounds)
        && PtInRect(&bounds, cursor);
}

void WinSurfaceHelper::setLowMemoryRenderLoop(bool enabled) {
    m_lowMemoryRenderLoop = enabled;
}

void WinSurfaceHelper::requestWindowUpdate(QWindow *window) {
    if (auto *qw = qobject_cast<QQuickWindow *>(window)) {
        if (qw->isVisible()) {
            qw->update();
        }
    }
}

void WinSurfaceHelper::releaseWindowResources(QWindow *window) {
    if (auto *qw = qobject_cast<QQuickWindow *>(window)) {
        if (!qw->isVisible()) {
            // Qt otherwise retains the scene graph and RHI even after releaseResources().
            qw->setPersistentSceneGraph(false);
            qw->setPersistentGraphics(false);
            qw->releaseResources();
        }
    }
}

bool WinSurfaceHelper::nativeEventFilter(const QByteArray &eventType, void *message, qintptr *result) {
    if (eventType != "windows_generic_MSG" && eventType != "windows_dispatcher_MSG") {
        return false;
    }
    MSG *msg = static_cast<MSG *>(message);
    if (!msg) return false;
    // A different window in this process can split the band without moving a shell HWND.
    if (msg->message == WM_WINDOWPOSCHANGED) {
        const auto *pos = reinterpret_cast<const WINDOWPOS *>(msg->lParam);
        if (pos && (!(pos->flags & SWP_NOZORDER) || (pos->flags & (SWP_SHOWWINDOW | SWP_HIDEWINDOW))))
            queueLayerCheck();
    } else if ((msg->message == WM_SIZE && msg->wParam == SIZE_MINIMIZED) || msg->message == WM_SHOWWINDOW) {
        queueLayerCheck();
    }
    if (m_widgetsEditMode || !m_desktopWidgets.contains(reinterpret_cast<quintptr>(msg->hwnd))) {
        return false;
    }
    if (msg->message == WM_MOUSEACTIVATE) {
        // Clicking interactive controls on a desktop widget (e.g. Play/Pause) MUST NEVER activate or raise it above apps!
        if (result) {
            *result = MA_NOACTIVATE;
        }
        return true;
    }
    if (msg->message == WM_WINDOWPOSCHANGING) {
        auto *wp = reinterpret_cast<WINDOWPOS *>(msg->lParam);
        if (wp) {
            // Moves and resizes must not reshuffle the desktop widget stack.
            if (!(wp->flags & SWP_NOZORDER)) wp->hwndInsertAfter = HWND_BOTTOM;
            wp->flags |= SWP_NOACTIVATE;
        }
    }
    return false;
}
