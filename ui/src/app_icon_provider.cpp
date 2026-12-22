#include "app_icon_provider.hpp"

#include <QFileInfo>
#include <QUrl>
#include <windows.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <objbase.h>

namespace {

// Resolve `.lnk` shortcut to its custom icon source or target `.exe` so we NEVER
// render the ugly blue Windows shortcut arrow overlay AND get crisp high-res icons!
bool resolveShortcutIconTarget(const QString &lnkPath, QString &outIconFile, int &outIconIdx, QString &outTargetExe) {
    IShellLinkW *psl = nullptr;
    if (FAILED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_IShellLinkW, reinterpret_cast<void **>(&psl))) || !psl) {
        return false;
    }
    IPersistFile *ppf = nullptr;
    bool ok = false;
    if (SUCCEEDED(psl->QueryInterface(IID_IPersistFile, reinterpret_cast<void **>(&ppf))) && ppf) {
        const std::wstring wLnk = lnkPath.toStdWString();
        if (SUCCEEDED(ppf->Load(wLnk.c_str(), STGM_READ))) {
            wchar_t iconBuf[MAX_PATH * 2] = {};
            int idx = 0;
            if (SUCCEEDED(psl->GetIconLocation(iconBuf, MAX_PATH * 2, &idx)) && iconBuf[0] != L'\0') {
                wchar_t expBuf[MAX_PATH * 2] = {};
                if (ExpandEnvironmentStringsW(iconBuf, expBuf, MAX_PATH * 2) > 0) {
                    outIconFile = QString::fromWCharArray(expBuf);
                } else {
                    outIconFile = QString::fromWCharArray(iconBuf);
                }
                outIconIdx = idx;
            }
            wchar_t targetBuf[MAX_PATH * 2] = {};
            if (SUCCEEDED(psl->GetPath(targetBuf, MAX_PATH * 2, nullptr, SLGP_RAWPATH)) && targetBuf[0] != L'\0') {
                wchar_t expTarget[MAX_PATH * 2] = {};
                if (ExpandEnvironmentStringsW(targetBuf, expTarget, MAX_PATH * 2) > 0) {
                    outTargetExe = QString::fromWCharArray(expTarget);
                } else {
                    outTargetExe = QString::fromWCharArray(targetBuf);
                }
            }
            ok = true;
        }
        ppf->Release();
    }
    psl->Release();
    return ok;
}

QImage extractHighResFromShellItem(const QString &filePath, int pxSize) {
    IShellItemImageFactory *factory = nullptr;
    const std::wstring wPath = filePath.toStdWString();
    if (FAILED(SHCreateItemFromParsingName(wPath.c_str(), nullptr, IID_IShellItemImageFactory, reinterpret_cast<void **>(&factory))) || !factory) {
        return QImage();
    }
    SIZE sz{pxSize, pxSize};
    HBITMAP hbm = nullptr;
    // SIIGBF_ICONONLY gets the clean application icon without shortcut overlay arrows!
    HRESULT hr = factory->GetImage(sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK, &hbm);
    factory->Release();
    if (FAILED(hr) || !hbm) {
        return QImage();
    }
    // QImage::fromHBITMAP discards the alpha channel of Shell's 32-bit DIB.
    QImage img;
    BITMAP bitmap{};
    if (GetObjectW(hbm, sizeof(bitmap), &bitmap) && bitmap.bmBitsPixel == 32) {
        BITMAPINFO info{};
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = bitmap.bmWidth;
        info.bmiHeader.biHeight = -bitmap.bmHeight;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        img = QImage(bitmap.bmWidth, bitmap.bmHeight, QImage::Format_ARGB32_Premultiplied);
        HDC dc = CreateCompatibleDC(nullptr);
        if (!dc || img.isNull() || GetDIBits(dc, hbm, 0, bitmap.bmHeight, img.bits(), &info, DIB_RGB_COLORS) != bitmap.bmHeight)
            img = {};
        if (dc) DeleteDC(dc);
    } else {
        img = QImage::fromHBITMAP(hbm);
    }
    DeleteObject(hbm);
    return img;
}

QImage extractIconByIndex(const QString &filePath, int iconIndex, int pxSize) {
    const std::wstring wPath = filePath.toStdWString();
    HICON hIcon = nullptr;
    UINT iconId = 0;
    UINT got = PrivateExtractIconsW(wPath.c_str(), iconIndex, pxSize, pxSize, &hIcon, &iconId, 1, LR_DEFAULTCOLOR);
    if (got > 0 && hIcon != nullptr) {
        QImage img = QImage::fromHICON(hIcon);
        DestroyIcon(hIcon);
        if (!img.isNull()) {
            return img;
        }
    }
    HICON largeIcon = nullptr;
    if (ExtractIconExW(wPath.c_str(), iconIndex, &largeIcon, nullptr, 1) > 0 && largeIcon != nullptr) {
        QImage img = QImage::fromHICON(largeIcon);
        DestroyIcon(largeIcon);
        return img;
    }
    return QImage();
}

// Extract a window's OWN live HICON (exact YASB `get_own_icon` path!):
// Chrome / Edge / Brave automatically badge their per-profile avatar onto WM_GETICON(ICON_BIG)!
// NOTE: Never DestroyIcon() handles returned by WM_GETICON / GetClassLongPtrW (window owns them).
QImage extractLiveWindowIcon(HWND hwnd) {
    if (!hwnd || !IsWindow(hwnd)) {
        return QImage();
    }
    auto queryMsg = [&](WPARAM kind) -> HICON {
        DWORD_PTR res = 0;
        if (SendMessageTimeoutW(hwnd, WM_GETICON, kind, 0, SMTO_ABORTIFHUNG, 40, &res) != 0 && res != 0) {
            return reinterpret_cast<HICON>(res);
        }
        return nullptr;
    };

    HICON hIcon = queryMsg(ICON_BIG);
    if (!hIcon) hIcon = queryMsg(ICON_SMALL2);
    if (!hIcon) hIcon = reinterpret_cast<HICON>(GetClassLongPtrW(hwnd, GCLP_HICON));
    if (!hIcon) hIcon = queryMsg(ICON_SMALL);
    if (!hIcon) hIcon = reinterpret_cast<HICON>(GetClassLongPtrW(hwnd, GCLP_HICONSM));

    if (hIcon) {
        QImage img = QImage::fromHICON(hIcon);
        if (!img.isNull() && img.width() >= 16 && img.height() >= 16) {
            return img;
        }
    }
    return QImage();
}

} // namespace

AppIconProvider::AppIconProvider()
    : QQuickImageProvider(QQuickImageProvider::Image, QQuickImageProvider::ForceAsynchronousImageLoading) {}

QImage AppIconProvider::requestImage(const QString &id, QSize *size, const QSize &requestedSize) {
    const QString decoded = QUrl::fromPercentEncoding(id.toUtf8()).trimmed();
    if (decoded.isEmpty()) {
        return QImage();
    }

    // hwnd:<u64>|<fallback_exe_path>|<group_key>
    if (decoded.startsWith(QStringLiteral("hwnd:"))) {
        const QString rest = decoded.mid(5);
        const int sep = rest.indexOf(QLatin1Char('|'));
        const QString hwndStr = (sep >= 0) ? rest.left(sep) : rest;
        const QString fallbackPath = rest.section('|', 1, 1);
        const QString appId = rest.section('|', 2, 2);
        // Explorer's live icon represents the current folder or This PC.
        if (QFileInfo(fallbackPath).fileName().compare(QStringLiteral("explorer.exe"), Qt::CaseInsensitive) == 0)
            return requestImage(QUrl::toPercentEncoding(fallbackPath), size, requestedSize);
        // ApplicationFrameHost publishes its own generic icon for hosted Windows apps.
        if (appId.contains('!') && !appId.contains(':') && !appId.contains('\\') && !appId.contains('/')) {
            const QString item = QStringLiteral("shell:AppsFolder\\") + appId;
            auto icon = requestImage(QUrl::toPercentEncoding(item), size, requestedSize);
            if (!icon.isNull()) return icon;
        }
        bool ok = false;
        const qulonglong raw = hwndStr.toULongLong(&ok);
        if (ok && raw != 0) {
            const QString cacheKey = QStringLiteral("hwnd:") + hwndStr + QLatin1Char('|') + fallbackPath;
            {
                QMutexLocker lock(&m_mutex);
                if (const auto cached = m_cache.object(cacheKey)) {
                    QImage img = *cached;
                    lock.unlock();
                    if (requestedSize.isValid() && !img.isNull()) {
                        img = img.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                    }
                    if (size) {
                        *size = img.size();
                    }
                    return img;
                }
            }
            HWND hwnd = reinterpret_cast<HWND>(static_cast<uintptr_t>(raw));
            QImage liveImg = extractLiveWindowIcon(hwnd);
            if (!liveImg.isNull()) {
                {
                    QMutexLocker lock(&m_mutex);
                    m_cache.insert(cacheKey, new QImage(liveImg), liveImg.sizeInBytes());
                }
                if (requestedSize.isValid()) {
                    liveImg = liveImg.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
                }
                if (size) {
                    *size = liveImg.size();
                }
                return liveImg;
            }
        }
        if (fallbackPath.isEmpty()) {
            return QImage();
        }
        return requestImage(QUrl::toPercentEncoding(fallbackPath), size, requestedSize);
    }

    {
        QMutexLocker lock(&m_mutex);
        if (const auto cached = m_cache.object(decoded)) {
            QImage img = *cached;
            lock.unlock();
            if (requestedSize.isValid() && !img.isNull()) {
                img = img.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
            }
            if (size) {
                *size = img.size();
            }
            return img;
        }
    }

    const HRESULT com = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);

    QString targetPath = decoded;
    if (!targetPath.contains(QLatin1Char('\\')) && !targetPath.contains(QLatin1Char('/'))) {
        wchar_t resolved[MAX_PATH]{};
        const std::wstring wName = targetPath.toStdWString();
        if (SearchPathW(nullptr, wName.c_str(), L".exe", MAX_PATH, resolved, nullptr) > 0) {
            targetPath = QString::fromWCharArray(resolved);
        }
    }

    QImage iconImg;
    const int desiredPx = 128;
    if (targetPath.startsWith(QStringLiteral("shell:AppsFolder\\"), Qt::CaseInsensitive)) {
        iconImg = extractHighResFromShellItem(targetPath, desiredPx);
    }

    // 1. If it's a `.lnk` shortcut, resolve its real icon or target `.exe` (ZERO shortcut arrow + crisp 128px!)
    if (targetPath.endsWith(QStringLiteral(".lnk"), Qt::CaseInsensitive)) {
        QString customIconFile;
        int customIconIdx = 0;
        QString resolvedExe;
        if (resolveShortcutIconTarget(targetPath, customIconFile, customIconIdx, resolvedExe)) {
            if (!customIconFile.isEmpty() && QFileInfo::exists(customIconFile)) {
                if (customIconFile.endsWith(QStringLiteral(".png"), Qt::CaseInsensitive)
                    || customIconFile.endsWith(QStringLiteral(".jpg"), Qt::CaseInsensitive)
                    || customIconFile.endsWith(QStringLiteral(".ico"), Qt::CaseInsensitive)) {
                    iconImg = QImage(customIconFile);
                }
                if (iconImg.isNull()) {
                    iconImg = extractIconByIndex(customIconFile, customIconIdx, desiredPx);
                }
                if (iconImg.isNull()) {
                    iconImg = extractHighResFromShellItem(customIconFile, desiredPx);
                }
            }
            if (iconImg.isNull() && !resolvedExe.isEmpty() && QFileInfo::exists(resolvedExe)) {
                targetPath = resolvedExe;
            }
        }
    }

    // 2. High-res 128x128 extraction via IShellItemImageFactory / PrivateExtractIconsW (arrow-free!)
    if (iconImg.isNull() && QFileInfo::exists(targetPath)) {
        if (targetPath.endsWith(QStringLiteral(".exe"), Qt::CaseInsensitive)
            || targetPath.endsWith(QStringLiteral(".ico"), Qt::CaseInsensitive)) {
            iconImg = extractIconByIndex(targetPath, 0, desiredPx);
        }
        if (iconImg.isNull()) {
            iconImg = extractHighResFromShellItem(targetPath, desiredPx);
        }
    }

    // 3. Final fallback: SHGetFileInfoW
    if (iconImg.isNull()) {
        const std::wstring wPath = targetPath.toStdWString();
        SHFILEINFOW sfi{};
        if (SHGetFileInfoW(wPath.c_str(), 0, &sfi, sizeof(sfi), SHGFI_ICON | SHGFI_LARGEICON) != 0 && sfi.hIcon != nullptr) {
            iconImg = QImage::fromHICON(sfi.hIcon);
            DestroyIcon(sfi.hIcon);
        }
    }

    if (SUCCEEDED(com)) CoUninitialize();
    if (!iconImg.isNull()) {
        QMutexLocker lock(&m_mutex);
        m_cache.insert(decoded, new QImage(iconImg), iconImg.sizeInBytes());
    }

    if (requestedSize.isValid() && !iconImg.isNull()) {
        iconImg = iconImg.scaled(requestedSize, Qt::KeepAspectRatio, Qt::SmoothTransformation);
    }
    if (size) {
        *size = iconImg.size();
    }
    return iconImg;
}
