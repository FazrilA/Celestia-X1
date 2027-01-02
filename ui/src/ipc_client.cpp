#include "ipc_client.hpp"

#include <QCoreApplication>
#include <QDateTime>
#include <QFontDatabase>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QMetaObject>
#include <QUrl>
#include <QFutureWatcher>
#include <QScopeGuard>
#include <QtConcurrent/QtConcurrentRun>
#include <wlanapi.h>
#include <shellapi.h>
#include <algorithm>
#include <utility>

namespace {
constexpr wchar_t kPipeName[] = L"\\\\.\\pipe\\CelestiaX1Core";
constexpr DWORD kIpcWriteTimeoutMs = 250;
constexpr size_t kMaxOutboundCommands = 128;
constexpr qsizetype kMaxOutboundBytes = 1024 * 1024;
}

IpcClient::IpcClient(QObject *parent) : IpcClient(QString::fromWCharArray(kPipeName), parent) {}

IpcClient::IpcClient(const QString &pipeName, QObject *parent) : QObject(parent), m_pipeName(pipeName) {
    m_palette = {
        {QStringLiteral("background"), QStringLiteral("#111318")},
        {QStringLiteral("surface"), QStringLiteral("#151821")},
        {QStringLiteral("surface_container"), QStringLiteral("#1C202B")},
        {QStringLiteral("surface_container_high"), QStringLiteral("#252A38")},
        {QStringLiteral("primary"), QStringLiteral("#A8C7FA")},
        {QStringLiteral("on_primary"), QStringLiteral("#062E6F")},
        {QStringLiteral("secondary"), QStringLiteral("#BEC6DC")},
        {QStringLiteral("on_surface"), QStringLiteral("#E3E6F0")},
        {QStringLiteral("on_surface_variant"), QStringLiteral("#A6ADBE")},
        {QStringLiteral("outline"), QStringLiteral("#3A4154")},
        {QStringLiteral("error"), QStringLiteral("#F2B8B5")},
    };

    // Drive clock locally in C++ (0 bytes IPC/sec and isolated `clockChanged()` signal
    // so ticking seconds NEVER invalidates non-clock QML bindings across 12 windows!)
    updateLocalClock();
    m_clockTimer.setInterval(1000);
    connect(&m_clockTimer, &QTimer::timeout, this, &IpcClient::updateLocalClock);
    m_clockTimer.start();
}

void IpcClient::updateLocalClock() {
    if (m_gamingModeActive) {
        return;
    }
    const QDateTime now = QDateTime::currentDateTime();
    const QTime t = now.time();
    const int h24 = t.hour();
    const int h12 = (h24 % 12 == 0) ? 12 : (h24 % 12);
    // NOTE: Qt's QDateTime::toString("hh:mm") WITHOUT "AP" in the same format string still outputs 24H!
    // Compute 12-hour explicitly so 12H AM/PM works 100% reliably regardless of system locale.
    const QString hm = m_timeFormat12h
        ? QStringLiteral("%1:%2").arg(h12, 2, 10, QLatin1Char('0')).arg(t.minute(), 2, 10, QLatin1Char('0'))
        : QStringLiteral("%1:%2").arg(h24, 2, 10, QLatin1Char('0')).arg(t.minute(), 2, 10, QLatin1Char('0'));
    const QString sec = QStringLiteral("%1").arg(t.second(), 2, 10, QLatin1Char('0'));
    const QString ampm = m_timeFormat12h
        ? (h24 >= 12 ? QStringLiteral("PM") : QStringLiteral("AM"))
        : QString();
    const QString ds = now.toString(QStringLiteral("ddd, dd MMM"));
    const QString df = now.toString(QStringLiteral("dddd, dd MMMM yyyy"));
    if (hm != m_timeHm || sec != m_timeSec || ampm != m_timeAmPm || ds != m_dateShort || df != m_dateFull) {
        m_timeHm = hm;
        m_timeSec = sec;
        m_timeAmPm = ampm;
        m_dateShort = ds;
        m_dateFull = df;
        emit clockChanged();
    }
}

IpcClient::~IpcClient() {
    stop();
}

void IpcClient::start() {
    if (m_workerThread) {
        return;
    }
    m_stopEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    m_outboundEvent = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    if (!m_stopEvent || !m_outboundEvent) {
        if (m_stopEvent) CloseHandle(m_stopEvent);
        if (m_outboundEvent) CloseHandle(m_outboundEvent);
        m_stopEvent = m_outboundEvent = nullptr;
        reportSendError();
        return;
    }
    m_running.store(true);
    m_workerThread = QThread::create([this]() { readerLoop(); });
    m_workerThread->start();
}

void IpcClient::stop() {
    m_running.store(false);
    if (m_stopEvent) SetEvent(m_stopEvent);
    if (m_workerThread) {
        // Only the worker closes the pipe, after draining canceled OVERLAPPED I/O.
        m_workerThread->wait();
        delete m_workerThread;
        m_workerThread = nullptr;
    }
    if (m_stopEvent) CloseHandle(m_stopEvent);
    if (m_outboundEvent) CloseHandle(m_outboundEvent);
    m_stopEvent = m_outboundEvent = nullptr;
    if (m_connected) {
        m_connected = false;
        emit connectedChanged();
    }
    if (m_appIndexRefreshing) {
        m_appIndexRefreshing = false;
        m_appIndexError = QStringLiteral("App refresh was interrupted. Reconnect and try again.");
        emit appIndexStatusChanged();
    }
}

void IpcClient::readerLoop() {
    HANDLE readEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    HANDLE writeEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    if (!readEvent || !writeEvent) {
        if (readEvent) CloseHandle(readEvent);
        if (writeEvent) CloseHandle(writeEvent);
        m_running.store(false);
        reportSendError();
        return;
    }

    while (m_running.load()) {
        HANDLE hPipe = CreateFileW(
            reinterpret_cast<LPCWSTR>(m_pipeName.utf16()),
            GENERIC_READ | GENERIC_WRITE,
            0,
            nullptr,
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            nullptr
        );

        if (hPipe == INVALID_HANDLE_VALUE) {
            WaitForSingleObject(m_stopEvent, 350);
            continue;
        }

        QJsonObject hello;
        hello[QStringLiteral("type")] = QStringLiteral("hello");
        hello[QStringLiteral("ui_pid")] = static_cast<qint64>(QCoreApplication::applicationPid());
        QByteArray writePayload = QJsonDocument(hello).toJson(QJsonDocument::Compact) + '\n';
        bool helloPending = true;
        QByteArray buffer;
        char chunk[4096];
        OVERLAPPED ov{};
        ov.hEvent = readEvent;
        OVERLAPPED writeOv{};
        writeOv.hEvent = writeEvent;
        bool readPending = false;
        bool writePending = false;
        ULONGLONG writeStarted = 0;

        while (m_running.load()) {
            if (!readPending) {
                ResetEvent(readEvent);
                DWORD bytesRead = 0;
                const BOOL ok = ReadFile(hPipe, chunk, sizeof(chunk), &bytesRead, &ov);
                if (!ok && GetLastError() != ERROR_IO_PENDING) break;
                readPending = true;
            }

            if (!writePending) {
                if (writePayload.isEmpty()) {
                    QMutexLocker lock(&m_pipeMutex);
                    if (!m_outbound.empty()) {
                        writePayload = std::move(m_outbound.front());
                        m_outbound.pop_front();
                        m_outboundBytes -= writePayload.size();
                    }
                }
                if (!writePayload.isEmpty()) {
                    ResetEvent(writeEvent);
                    DWORD written = 0;
                    const BOOL ok = WriteFile(hPipe, writePayload.constData(),
                        static_cast<DWORD>(writePayload.size()), &written, &writeOv);
                    if (!ok && GetLastError() != ERROR_IO_PENDING) break;
                    writePending = true;
                    writeStarted = GetTickCount64();
                }
            }

            const auto elapsed = GetTickCount64() - writeStarted;
            const DWORD timeout = !writePending ? INFINITE
                : elapsed < kIpcWriteTimeoutMs ? kIpcWriteTimeoutMs - static_cast<DWORD>(elapsed) : 0;
            // Keep draining reads while a write is pending; neither direction may block the other.
            if (writePending && !timeout && WaitForSingleObject(writeEvent, 0) != WAIT_OBJECT_0) break;
            const HANDLE events[] = {m_stopEvent, writeEvent, readEvent, m_outboundEvent};
            const DWORD ready = WaitForMultipleObjects(4, events, FALSE, timeout);
            if (ready == WAIT_OBJECT_0 + 3) continue;
            if (ready == WAIT_OBJECT_0 + 1) {
                DWORD written = 0;
                const BOOL ok = GetOverlappedResult(hPipe, &writeOv, &written, FALSE);
                writePending = false;
                ResetEvent(writeEvent);
                if (!ok || written != writePayload.size()) break;
                writePayload.clear();
                if (helloPending) {
                    helloPending = false;
                    // Only admit GUI commands after hello completes on this connection.
                    {
                        QMutexLocker lock(&m_pipeMutex);
                        if (m_running.load()) m_pipe = hPipe;
                    }
                    QMetaObject::invokeMethod(this, [this]() {
                        {
                            QMutexLocker lock(&m_pipeMutex);
                            if (!m_running.load() || m_pipe == INVALID_HANDLE_VALUE) return;
                        }
                        m_connected = true;
                        emit connectedChanged();
                    }, Qt::QueuedConnection);
                }
                // A stream of completed writes must not starve a completed read.
                if (WaitForSingleObject(readEvent, 0) != WAIT_OBJECT_0) continue;
            }
            if (ready != WAIT_OBJECT_0 + 2 && ready != WAIT_OBJECT_0 + 1) break;
            DWORD bytesRead = 0;
            const BOOL ok = GetOverlappedResult(hPipe, &ov, &bytesRead, FALSE);
            readPending = false;
            if (!ok || bytesRead == 0) {
                break;
            }
            buffer.append(chunk, static_cast<qsizetype>(bytesRead));

            int nl = -1;
            while ((nl = buffer.indexOf('\n')) != -1) {
                QByteArray line = buffer.left(nl).trimmed();
                buffer.remove(0, nl + 1);
                if (line.isEmpty()) {
                    continue;
                }

                QJsonParseError err;
                const QJsonDocument doc = QJsonDocument::fromJson(line, &err);
                if (err.error != QJsonParseError::NoError || !doc.isObject()) {
                    continue;
                }

                const QJsonObject obj = doc.object();
                const QString type = obj.value(QStringLiteral("type")).toString();
                if (type == QStringLiteral("state_snapshot")) {
                    const QVariantMap stateMap = obj.value(QStringLiteral("state")).toObject().toVariantMap();
                    QMetaObject::invokeMethod(this, [this, stateMap]() {
                        applySnapshot(stateMap);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("media_lyrics_update")) {
                    const QVariantMap mediaMap = obj.value(QStringLiteral("media")).toObject().toVariantMap();
                    const QVariantMap lyricsMap = obj.value(QStringLiteral("lyrics")).toObject().toVariantMap();
                    QMetaObject::invokeMethod(this, [this, mediaMap, lyricsMap]() {
                        applyMediaLyricsUpdate(mediaMap, lyricsMap);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("perf_update")) {
                    const QVariantMap perfMap = obj.value(QStringLiteral("perf")).toObject().toVariantMap();
                    const QVariantMap trafficMap = obj.value(QStringLiteral("traffic")).toObject().toVariantMap();
                    QMetaObject::invokeMethod(this, [this, perfMap, trafficMap]() {
                        applyPerfUpdate(perfMap, trafficMap);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("internet_usage")) {
                    const QVariantMap usage = obj.toVariantMap();
                    QMetaObject::invokeMethod(this, [this, usage]() {
                        m_internetUsage = usage;
                        emit internetUsageChanged();
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("clear_usage_result")) {
                    const int requestId = obj.value(QStringLiteral("request_id")).toInt();
                    const bool success = obj.value(QStringLiteral("success")).toBool();
                    QMetaObject::invokeMethod(this, [this, requestId, success]() {
                        emit usageClearFinished(requestId, success);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("toggle_launcher")) {
                    QMetaObject::invokeMethod(this, [this]() {
                        emit toggleLauncherRequested();
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("trigger_shortcut")) {
                    const QString action = obj.value(QStringLiteral("action")).toString();
                    QMetaObject::invokeMethod(this, [this, action]() {
                        emit shortcutTriggered(action);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("app_index_status")) {
                    const bool refreshing = obj.value(QStringLiteral("refreshing")).toBool();
                    const QString error = obj.value(QStringLiteral("error")).toString();
                    QMetaObject::invokeMethod(this, [this, refreshing, error]() {
                        if (!m_connected) return;
                        m_appIndexRefreshing = refreshing;
                        m_appIndexError = error;
                        emit appIndexStatusChanged();
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("launcher_results")) {
                    const QString query = obj.value(QStringLiteral("query")).toString();
                    const QVariantList items = obj.value(QStringLiteral("items")).toArray().toVariantList();
                    QMetaObject::invokeMethod(this, [this, query, items]() {
                        if (query != m_latestLauncherQuery) return;
                        m_launcherResults = items;
                        emit launcherResultsChanged();
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("show_osd")) {
                    const QString kind = obj.value(QStringLiteral("kind")).toString();
                    const int val = obj.value(QStringLiteral("value")).toInt();
                    const bool muted = obj.value(QStringLiteral("muted")).toBool();
                    const QString label = obj.value(QStringLiteral("label")).toString();
                    QMetaObject::invokeMethod(this, [this, kind, val, muted, label]() {
                        emit osdTriggered(kind, val, muted, label);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("audio_spectrum")) {
                    const QVariantList bars = obj.value(QStringLiteral("bars")).toArray().toVariantList();
                    QMetaObject::invokeMethod(this, [this, bars]() {
                        m_spectrumBars = bars;
                        emit spectrumChanged();
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("toast")) {
                    const QString level = obj.value(QStringLiteral("level")).toString();
                    const QString msg = obj.value(QStringLiteral("message")).toString();
                    QMetaObject::invokeMethod(this, [this, level, msg]() {
                        m_lastToast = msg;
                        emit toastReceived(level, msg);
                    }, Qt::QueuedConnection);
                } else if (type == QStringLiteral("shutdown")) {
                    QMetaObject::invokeMethod(this, [this]() {
                        emit shutdownRequested();
                    }, Qt::QueuedConnection);
                    m_running.store(false);
                    break;
                }
            }
        }

        bool droppedCommands = false;
        {
            QMutexLocker lock(&m_pipeMutex);
            m_pipe = INVALID_HANDLE_VALUE;
            droppedCommands = !m_outbound.empty() || !writePayload.isEmpty();
            m_outbound.clear();
            m_outboundBytes = 0;
            ResetEvent(m_outboundEvent);
        }
        if (readPending || writePending) CancelIoEx(hPipe, nullptr);
        if (readPending) {
            DWORD ignored = 0;
            GetOverlappedResult(hPipe, &ov, &ignored, TRUE);
        }
        if (writePending) {
            DWORD ignored = 0;
            GetOverlappedResult(hPipe, &writeOv, &ignored, TRUE);
        }
        CloseHandle(hPipe);
        if (droppedCommands && m_running.load()) reportSendError();

        QMetaObject::invokeMethod(this, [this]() {
            {
                QMutexLocker lock(&m_pipeMutex);
                if (m_pipe != INVALID_HANDLE_VALUE) return;
            }
            m_connected = false;
            emit connectedChanged();
            if (m_appIndexRefreshing) {
                m_appIndexRefreshing = false;
                m_appIndexError = QStringLiteral("App refresh was interrupted. Reconnect and try again.");
                emit appIndexStatusChanged();
            }
        }, Qt::QueuedConnection);

        if (m_running.load()) {
            WaitForSingleObject(m_stopEvent, 400);
        }
    }

    CloseHandle(readEvent);
    CloseHandle(writeEvent);
}

bool IpcClient::sendJsonLine(const QByteArray &jsonLine) {
    {
        QMutexLocker lock(&m_pipeMutex);
        if (m_running.load() && m_pipe != INVALID_HANDLE_VALUE
            && m_outbound.size() < kMaxOutboundCommands
            && jsonLine.size() < kMaxOutboundBytes - m_outboundBytes) {
            m_outbound.push_back(jsonLine + '\n');
            m_outboundBytes += m_outbound.back().size();
            SetEvent(m_outboundEvent);
            return true;
        }
    }
    reportSendError();
    return false;
}

void IpcClient::reportSendError() {
    // Coalesce failures so a disconnected slider cannot flood the GUI event queue.
    if (m_sendErrorPending.exchange(true)) return;
    QMetaObject::invokeMethod(this, [this]() {
        m_sendErrorPending.store(false);
        m_lastToast = QStringLiteral("Could not send the request to Celestia Core (disconnected, busy, or timed out). Please try again.");
        emit toastReceived(QStringLiteral("error"), m_lastToast);
    }, Qt::QueuedConnection);
}

void IpcClient::sendAppCommand(const QJsonObject &command) {
    sendJsonLine(QJsonDocument(command).toJson(QJsonDocument::Compact));
}

void IpcClient::applySnapshot(const QVariantMap &s) {
    const int prevBarWidth = m_barWidth;
    const QString prevBarPos = m_barPosition;
    const QString prevDrawerEdge = m_drawerEdge;
    const bool prevReserve = m_reserveWorkArea;
    const bool prevTaskbarHidden = m_taskbarHidden;
    const bool prevBorderEnabled = m_borderEnabled;
    const int prevBorderThickness = m_borderThickness;
    const QString prevFrameStyle = m_frameStyle;
    const QVariantMap prevPresentation = m_presentationConfig;
    const QVariantList previousBluetooth = m_bluetoothDevices;

    m_version = s.value(QStringLiteral("version"), m_version).toString();
    m_corePid = s.value(QStringLiteral("core_pid"), 0).toInt();
    m_watchdogActive = s.value(QStringLiteral("watchdog_active"), false).toBool();
    m_taskbarHidden = s.value(QStringLiteral("taskbar_hidden"), false).toBool();
    m_fullscreenActive = s.value(QStringLiteral("fullscreen_active"), false).toBool();
    m_maximizedActive = s.value(QStringLiteral("maximized_active"), false).toBool();
    m_autostartEnabled = s.value(QStringLiteral("autostart_enabled"), false).toBool();
    m_gamingModeActive = s.value(QStringLiteral("gaming_mode_active"), false).toBool();
    m_everythingAvailable = s.value(QStringLiteral("everything_available"), false).toBool();
    m_vdBackend = s.value(QStringLiteral("virtual_desktop_backend"), m_vdBackend).toString();
    // Clock fields are driven locally by `m_clockTimer` (`clockChanged()`) to avoid 1Hz IPC churn.
    m_activeWindowTitle = s.value(QStringLiteral("active_window_title"), QStringLiteral("Desktop")).toString();
    m_configWarning = s.value(QStringLiteral("config_warning")).toString();

    const QVariantMap cfg = s.value(QStringLiteral("config")).toMap();
    m_shellMode = cfg.value(QStringLiteral("mode"), QStringLiteral("safe_companion")).toString();
    m_gamingLowUsage = cfg.value(QStringLiteral("gaming_low_usage"), true).toBool();
    m_lowMemoryRenderLoop = cfg.value(QStringLiteral("low_memory_render_loop"), false).toBool();
    m_presentationConfig = cfg.value(QStringLiteral("presentation")).toMap();

    const QVariantMap bar = cfg.value(QStringLiteral("bar")).toMap();
    m_barWidth = bar.value(QStringLiteral("width"), 52).toInt();
    m_barPosition = bar.value(QStringLiteral("position"), QStringLiteral("left")).toString();
    m_drawerEdge = bar.value(QStringLiteral("drawer_edge"), QStringLiteral("auto")).toString();
    m_barFontScale = bar.value(QStringLiteral("font_scale"), 1.0).toDouble();
    m_barIconScale = bar.value(QStringLiteral("icon_scale"), 1.0).toDouble();
    m_barClockStyle = bar.value(QStringLiteral("clock_style"), QStringLiteral("stacked")).toString();
    m_barWidgetStyle = bar.value(QStringLiteral("widget_style"), QStringLiteral("filled")).toString();
    m_reserveWorkArea = bar.value(QStringLiteral("reserve_work_area"), true).toBool();

    const QVariantMap border = cfg.value(QStringLiteral("border")).toMap();
    m_borderEnabled = border.value(QStringLiteral("enabled"), true).toBool();
    m_borderThickness = border.value(QStringLiteral("thickness"), 8).toInt();
    m_innerRadius = border.value(QStringLiteral("inner_radius"), 20).toInt();
    m_frameStyle = border.value(QStringLiteral("frame_style"), QStringLiteral("full")).toString();

    const QVariantMap drawers = cfg.value(QStringLiteral("drawers")).toMap();
    m_topDrawerEnabled = drawers.value(QStringLiteral("top_dashboard_enabled"), true).toBool();
    m_topHoverEnabled = drawers.value(QStringLiteral("top_hover_trigger"), true).toBool();
    m_topHoverDisableMaximized = drawers.value(QStringLiteral("disable_hover_when_maximized"), true).toBool();
    m_hoverDelayMs = drawers.value(QStringLiteral("hover_delay_ms"), 180).toInt();
    m_drawerMediaStyle = drawers.value(QStringLiteral("media_style"), QStringLiteral("default")).toString();
    m_barHoverPopout = drawers.value(QStringLiteral("bar_hover_popout"), false).toBool();
    m_visualizerWhitelist = drawers.value(QStringLiteral("visualizer_whitelist")).toStringList();

    const QVariantMap theme = cfg.value(QStringLiteral("theme")).toMap();
    m_darkMode = theme.value(QStringLiteral("dark_mode"), true).toBool();
    m_surfaceOpacity = theme.value(QStringLiteral("surface_opacity"), 0.94).toDouble();

    m_visualizerConfig = cfg.value(QStringLiteral("visualizer")).toMap();
    m_hotkeysConfig = cfg.value(QStringLiteral("hotkeys")).toMap();
    m_wallpaperConfig = cfg.value(QStringLiteral("wallpaper")).toMap();

    const QVariantMap widgetsCfg = cfg.value(QStringLiteral("widgets")).toMap();
    m_clockStyle = widgetsCfg.value(QStringLiteral("clock_style"), QStringLiteral("cookie")).toString();
    const bool prev12h = m_timeFormat12h;
    m_timeFormat12h = widgetsCfg.value(QStringLiteral("time_format_12h"), false).toBool();
    if (prev12h != m_timeFormat12h) {
        updateLocalClock();
    }
    m_mediaWidgetStyle = widgetsCfg.value(QStringLiteral("media_widget_style"), QStringLiteral("poster")).toString();
    m_systemWidgetStyle = widgetsCfg.value(QStringLiteral("system_widget_style"), QStringLiteral("bars")).toString();
    m_widgetSurfaceMode = widgetsCfg.value(QStringLiteral("widget_surface_mode"), QStringLiteral("glass")).toString();
    m_clockAutoPlace = widgetsCfg.value(QStringLiteral("clock_auto_place"), true).toBool();
    m_clockSmoothAutoPlace = widgetsCfg.value(QStringLiteral("clock_smooth_auto_place"), true).toBool();
    m_clockAutoPlaceDurationMs = widgetsCfg.value(QStringLiteral("clock_auto_place_duration_ms"), 480).toInt();
    m_clockAutoPlaceEasing = widgetsCfg.value(QStringLiteral("clock_auto_place_easing"), QStringLiteral("out_cubic")).toString();
    m_clockAutoPlaceSensitivityPx = widgetsCfg.value(QStringLiteral("clock_auto_place_sensitivity_px"), 24).toInt();
    m_pinnedTrayApps = widgetsCfg.value(QStringLiteral("pinned_tray_apps")).toStringList();
    m_lyricsConfig = widgetsCfg.value(QStringLiteral("lyrics")).toMap();
    m_lyricsWhitelist = m_lyricsConfig.value(QStringLiteral("whitelist")).toStringList();
    m_widgetVisibility = widgetsCfg.value(QStringLiteral("visibility")).toMap();
    const QVariantList newBarLayout = widgetsCfg.value(QStringLiteral("bar_layout")).toList();
    if (!newBarLayout.isEmpty() && newBarLayout != m_barLayout) {
        m_barLayout = newBarLayout;
        emit barLayoutChanged();
    }
    m_configuredCryptoCoins = widgetsCfg.value(QStringLiteral("crypto_coins")).toStringList();
    m_primaryDiskDrive = widgetsCfg.value(QStringLiteral("disk_primary_drive"), QStringLiteral("C")).toString();

    auto parseColor = [](const QVariantMap &map, const QString &key, const QColor &fallback) -> QColor {
        const QString hex = map.value(key).toString();
        if (!hex.isEmpty()) {
            const QColor c(hex);
            if (c.isValid()) {
                return c;
            }
        }
        return fallback;
    };

    const QVariantMap pal = s.value(QStringLiteral("palette")).toMap();
    if (!pal.isEmpty()) {
        m_palette = pal;
        m_paletteSource = pal.value(QStringLiteral("source_label"), QStringLiteral("Default")).toString();
        m_colorBackground = parseColor(pal, QStringLiteral("background"), m_colorBackground);
        m_colorSurface = parseColor(pal, QStringLiteral("surface"), m_colorSurface);
        m_colorSurfaceContainer = parseColor(pal, QStringLiteral("surface_container"), m_colorSurfaceContainer);
        m_colorSurfaceContainerHigh = parseColor(pal, QStringLiteral("surface_container_high"), m_colorSurfaceContainerHigh);
        m_colorPrimary = parseColor(pal, QStringLiteral("primary"), m_colorPrimary);
        m_colorOnPrimary = parseColor(pal, QStringLiteral("on_primary"), m_darkMode ? QColor(QStringLiteral("#FFFFFF")) : QColor(QStringLiteral("#111318")));
        m_colorSecondary = parseColor(pal, QStringLiteral("secondary"), m_colorSecondary);
        m_colorOnSurface = parseColor(pal, QStringLiteral("on_surface"), m_darkMode ? QColor(QStringLiteral("#FFFFFF")) : QColor(QStringLiteral("#111318")));
        m_colorOnSurfaceVariant = parseColor(pal, QStringLiteral("on_surface_variant"), m_darkMode ? QColor(QStringLiteral("#DCE2EE")) : QColor(QStringLiteral("#333947")));
        m_colorOutline = parseColor(pal, QStringLiteral("outline"), m_colorOutline);
        m_colorError = parseColor(pal, QStringLiteral("error"), m_colorError);
    }

    const QVariantMap sys = s.value(QStringLiteral("system")).toMap();
    if (!sys.isEmpty()) {
        m_volumePercent = sys.value(QStringLiteral("volume_percent"), 50).toInt();
        m_muted = sys.value(QStringLiteral("muted"), false).toBool();
        m_batteryPercent = sys.value(QStringLiteral("battery_percent"), 100).toInt();
        m_batteryCharging = sys.value(QStringLiteral("battery_charging"), true).toBool();
        m_hasBattery = sys.value(QStringLiteral("has_battery"), false).toBool();
        m_networkConnected = sys.value(QStringLiteral("network_connected"), true).toBool();
        m_networkLabel = sys.value(QStringLiteral("network_label"), QStringLiteral("Online")).toString();
        m_networkType = sys.value(QStringLiteral("network_type"), QStringLiteral("ethernet")).toString();
    }

    bool mediaStateChanged = false;
    bool lyricsProgressStateChanged = false;
    bool lyricsContentStateChanged = false;

    const QVariantMap media = s.value(QStringLiteral("media")).toMap();
    if (!media.isEmpty()) {
        const bool hasMedia = media.value(QStringLiteral("has_media"), false).toBool();
        const QString title = media.value(QStringLiteral("title")).toString();
        const QString artist = media.value(QStringLiteral("artist")).toString();
        const QString app = media.value(QStringLiteral("app_name")).toString();
        const bool playing = media.value(QStringLiteral("is_playing"), false).toBool();
        const QString thumbPath = media.value(QStringLiteral("thumbnail_path")).toString();
        const QString thumbnailUrl = thumbPath.isEmpty() ? QString() : QUrl::fromLocalFile(thumbPath).toString();
        const qint64 positionMs = media.value(QStringLiteral("position_ms"), 0).toLongLong();
        const qint64 durationMs = media.value(QStringLiteral("duration_ms"), 0).toLongLong();
        mediaStateChanged = hasMedia != m_hasMedia || title != m_mediaTitle || artist != m_mediaArtist
            || app != m_mediaApp || playing != m_mediaPlaying || thumbnailUrl != m_mediaThumbnailUrl
            || positionMs != m_mediaPositionMs || durationMs != m_mediaDurationMs;
        m_hasMedia = hasMedia;
        m_mediaTitle = title;
        m_mediaArtist = artist;
        m_mediaApp = app;
        m_mediaPlaying = playing;
        m_mediaThumbnailUrl = thumbnailUrl;
        m_mediaPositionMs = positionMs;
        m_mediaDurationMs = durationMs;
    }

    const QVariantMap lyrics = s.value(QStringLiteral("lyrics")).toMap();
    const bool lyricsHasLyrics = lyrics.value(QStringLiteral("has_lyrics"), false).toBool();
    const QString lyricsCurrentLine = lyrics.value(QStringLiteral("current_line")).toString();
    const QString lyricsNextLine = lyrics.value(QStringLiteral("next_line")).toString();
    const int lyricsActiveIndex = lyrics.value(QStringLiteral("active_index"), -1).toInt();
    const double lyricsLineProgress = lyrics.value(QStringLiteral("line_progress"), 0.0).toDouble();
    const qint64 lyricsLineStartMs = lyrics.value(QStringLiteral("line_start_ms"), 0).toLongLong();
    const qint64 lyricsLineEndMs = lyrics.value(QStringLiteral("line_end_ms"), 0).toLongLong();
    const QString lyricsSourceId = lyrics.value(QStringLiteral("source_id")).toString();
    const QString lyricsSource = lyrics.value(QStringLiteral("source")).toString();
    const QString lyricsOrigin = lyrics.value(QStringLiteral("origin")).toString();
    const bool lyricsHasManualFile = lyrics.value(QStringLiteral("has_manual_file"), false).toBool();
    const QString lyricsManualDir = lyrics.value(QStringLiteral("manual_dir")).toString();
    const int lyricsCacheCount = lyrics.value(QStringLiteral("cache_entries_count"), 0).toInt();
    const QString lyricsStatusNote = lyrics.value(QStringLiteral("status_note")).toString();
    const QVariantList lyricsAvailableSources = lyrics.value(QStringLiteral("available_sources")).toList();
    const QVariantList lyricsLines = lyrics.value(QStringLiteral("lines")).toList();
    lyricsProgressStateChanged = lyricsCurrentLine != m_lyricsCurrentLine
        || lyricsNextLine != m_lyricsNextLine || lyricsActiveIndex != m_lyricsActiveIndex
        || lyricsLineProgress != m_lyricsLineProgress || lyricsLineStartMs != m_lyricsLineStartMs
        || lyricsLineEndMs != m_lyricsLineEndMs;
    lyricsContentStateChanged = lyricsHasLyrics != m_lyricsHasLyrics
        || lyricsSourceId != m_lyricsSourceId || lyricsSource != m_lyricsSource
        || lyricsOrigin != m_lyricsOrigin || lyricsHasManualFile != m_lyricsHasManualFile
        || lyricsManualDir != m_lyricsManualDir || lyricsCacheCount != m_lyricsCacheCount
        || lyricsStatusNote != m_lyricsStatusNote || lyricsAvailableSources != m_lyricsAvailableSources
        || lyricsLines != m_lyricsLines;
    m_lyricsHasLyrics = lyricsHasLyrics;
    m_lyricsCurrentLine = lyricsCurrentLine;
    m_lyricsNextLine = lyricsNextLine;
    m_lyricsActiveIndex = lyricsActiveIndex;
    m_lyricsLineProgress = lyricsLineProgress;
    m_lyricsLineStartMs = lyricsLineStartMs;
    m_lyricsLineEndMs = lyricsLineEndMs;
    m_lyricsSourceId = lyricsSourceId;
    m_lyricsTrackKey = lyrics.value(QStringLiteral("track_key")).toString();
    m_lyricsSource = lyricsSource;
    m_lyricsOrigin = lyricsOrigin;
    m_lyricsHasManualFile = lyricsHasManualFile;
    m_lyricsManualDir = lyricsManualDir;
    m_lyricsCacheCount = lyricsCacheCount;
    m_lyricsStatusNote = lyricsStatusNote;
    if (lyricsAvailableSources != m_lyricsAvailableSources)
        m_lyricsAvailableSources = lyricsAvailableSources;
    if (lyricsLines != m_lyricsLines)
        m_lyricsLines = lyricsLines;

    const QVariantMap perf = s.value(QStringLiteral("perf")).toMap();
    const QVariantMap traffic = s.value(QStringLiteral("traffic")).toMap();
    applyPerfUpdate(perf, traffic);

    const QVariantMap controls = s.value(QStringLiteral("controls")).toMap();
    if (!controls.isEmpty()) {
        m_brightnessPercent = controls.value(QStringLiteral("brightness_percent"), 75).toInt();
        m_brightnessSupported = controls.value(QStringLiteral("brightness_supported"), false).toBool();
        m_dndEnabled = controls.value(QStringLiteral("dnd_enabled"), false).toBool();
        m_audioSessions = controls.value(QStringLiteral("sessions")).toList();
        m_wifiEnabled = controls.value(QStringLiteral("wifi_enabled"), true).toBool();
        const auto currentSsid = controls.value(QStringLiteral("wifi_connected_ssid")).toString();
        if (!m_wifiJoining && (!m_wifiEnabled || currentSsid != m_wifiConnectedSsid))
            m_wifiFeedback.clear();
        m_wifiConnectedSsid = currentSsid;
        m_wifiNetworks = controls.value(QStringLiteral("wifi_networks")).toList();
        m_wifiStatus = controls.value(QStringLiteral("wifi_status")).toString();
        m_wifiBusy = controls.value(QStringLiteral("wifi_busy")).toBool();
        m_bluetoothEnabled = controls.value(QStringLiteral("bluetooth_enabled"), false).toBool();
        m_bluetoothSupported = controls.value(QStringLiteral("bluetooth_supported"), false).toBool();
        m_bluetoothConnectedName = controls.value(QStringLiteral("bluetooth_connected_name")).toString();
        m_bluetoothDevices = controls.value(QStringLiteral("bluetooth_devices")).toList();
        m_bluetoothBusy = controls.value(QStringLiteral("bluetooth_busy")).toBool();
        m_bluetoothMessage = controls.value(QStringLiteral("bluetooth_message")).toString();
        m_hotspotEnabled = controls.value(QStringLiteral("hotspot_enabled"), false).toBool();
        m_hotspotSupported = controls.value(QStringLiteral("hotspot_supported"), false).toBool();
        m_nightLightEnabled = controls.value(QStringLiteral("night_light_enabled"));
        m_powerProfile = controls.value(QStringLiteral("power_profile"), QStringLiteral("balanced")).toString();
        m_activePowerPlanName = controls.value(QStringLiteral("active_power_plan_name"), QStringLiteral("Balanced")).toString();
        m_powerPlans = controls.value(QStringLiteral("power_plans")).toList();
        m_micVolumePercent = controls.value(QStringLiteral("mic_volume_percent"), 80).toInt();
        m_micMuted = controls.value(QStringLiteral("mic_muted"), false).toBool();
        m_hasMic = controls.value(QStringLiteral("has_mic"), false).toBool();
        m_outputDevices = controls.value(QStringLiteral("output_devices")).toList();
        m_inputDevices = controls.value(QStringLiteral("input_devices")).toList();
    }

    const auto previousNotifications = m_notifications;
    m_notifications = s.value(QStringLiteral("notifications")).toList();
    m_notificationsAccessAllowed = s.value(QStringLiteral("notifications_access_allowed"), true).toBool();
    const auto previousApps = m_launchpadApps;
    const auto previousWindows = m_runningWindows;
    const auto previousTray = m_trayApps;
    m_launchpadApps = s.value(QStringLiteral("launchpad_apps")).toList();
    m_hotkeyStatuses = s.value(QStringLiteral("hotkey_statuses")).toList();
    m_wallpapers = s.value(QStringLiteral("wallpapers")).toMap();
    m_calendarEvents = s.value(QStringLiteral("calendar_events")).toList();
    QVariantList audioApps;
    for (const auto &value : s.value(QStringLiteral("running_audio_apps")).toList()) {
        QVariantMap app = value.toMap();
        app.remove(QStringLiteral("peak"));
        audioApps.append(app);
    }
    std::sort(audioApps.begin(), audioApps.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value(QStringLiteral("pid")).toUInt() < b.toMap().value(QStringLiteral("pid")).toUInt();
    });
    const bool audioAppsChanged = audioApps != m_runningAudioApps;
    if (audioAppsChanged) m_runningAudioApps = std::move(audioApps);
    m_runningWindows = s.value(QStringLiteral("running_windows")).toList();
    m_trayApps = s.value(QStringLiteral("tray_apps")).toList();
    m_weather = s.value(QStringLiteral("weather")).toMap();
    const QVariantMap previousCrypto = m_crypto;
    m_crypto = s.value(QStringLiteral("crypto")).toMap();
    m_disks = s.value(QStringLiteral("disks")).toList();
    m_smartClockXNorm = s.value(QStringLiteral("smart_clock_x_norm"), 0.72).toDouble();
    m_smartClockYNorm = s.value(QStringLiteral("smart_clock_y_norm"), 0.12).toDouble();
    m_smartClockOnLight = s.value(QStringLiteral("smart_clock_on_light"), false).toBool();
    m_widgetsEditMode = s.value(QStringLiteral("widgets_edit_mode"), false).toBool();
    m_widgetsDir = s.value(QStringLiteral("widgets_dir")).toString();

    const QVariantList rawWidgets = s.value(QStringLiteral("desktop_widgets")).toList();
    QVariantList structuralWidgets;
    QVariantMap newDataMap;
    structuralWidgets.reserve(rawWidgets.size());
    for (const QVariant &v : rawWidgets) {
        QVariantMap wm = v.toMap();
        const QString wid = wm.value(QStringLiteral("id")).toString();
        newDataMap.insert(wid, wm.value(QStringLiteral("data_json")).toString());
        wm.remove(QStringLiteral("data_json"));
        structuralWidgets.append(wm);
    }
    if (structuralWidgets != m_desktopWidgets) {
        m_desktopWidgets = structuralWidgets;
        emit desktopWidgetsChanged();
    }
    if (newDataMap != m_widgetDataMap) {
        m_widgetDataMap = newDataMap;
        emit widgetDataMapChanged();
    }

    m_desktops = s.value(QStringLiteral("desktops")).toList();
    if (prevPresentation != m_presentationConfig) emit presentationConfigChanged();
    if (previousBluetooth != m_bluetoothDevices) emit bluetoothDevicesChanged();
    if (previousApps != m_launchpadApps) emit launchpadAppsChanged();
    if (previousNotifications != m_notifications) emit notificationsChanged();
    if (previousWindows != m_runningWindows) emit runningWindowsChanged();
    if (audioAppsChanged) emit runningAudioAppsChanged();
    if (previousTray != m_trayApps) emit trayAppsChanged();
    if (previousCrypto != m_crypto) emit cryptoChanged();
    emit stateChanged();
    if (mediaStateChanged)
        emit mediaChanged();
    if (lyricsProgressStateChanged)
        emit lyricsProgressChanged();
    if (lyricsContentStateChanged)
        emit lyricsContentChanged();

    if (prevBarWidth != m_barWidth ||
        prevBarPos != m_barPosition ||
        prevDrawerEdge != m_drawerEdge ||
        prevReserve != m_reserveWorkArea ||
        prevTaskbarHidden != m_taskbarHidden ||
        prevBorderEnabled != m_borderEnabled ||
        prevBorderThickness != m_borderThickness ||
        prevFrameStyle != m_frameStyle || prevPresentation != m_presentationConfig) {
        emit layoutConfigChanged();
    }
}

void IpcClient::applyMediaLyricsUpdate(const QVariantMap &media, const QVariantMap &lyrics) {
    const bool hasMedia = media.value(QStringLiteral("has_media"), false).toBool();
    const QString title = media.value(QStringLiteral("title")).toString();
    const QString artist = media.value(QStringLiteral("artist")).toString();
    const QString app = media.value(QStringLiteral("app_name")).toString();
    const bool playing = media.value(QStringLiteral("is_playing"), false).toBool();
    const QString thumbPath = media.value(QStringLiteral("thumbnail_path")).toString();
    const QString thumbnailUrl = thumbPath.isEmpty() ? QString() : QUrl::fromLocalFile(thumbPath).toString();
    const qint64 positionMs = media.value(QStringLiteral("position_ms"), 0).toLongLong();
    const qint64 durationMs = media.value(QStringLiteral("duration_ms"), 0).toLongLong();
    const bool mediaStateChanged = hasMedia != m_hasMedia || title != m_mediaTitle || artist != m_mediaArtist
        || app != m_mediaApp || playing != m_mediaPlaying || thumbnailUrl != m_mediaThumbnailUrl
        || positionMs != m_mediaPositionMs || durationMs != m_mediaDurationMs;
    m_hasMedia = hasMedia;
    m_mediaTitle = title;
    m_mediaArtist = artist;
    m_mediaApp = app;
    m_mediaPlaying = playing;
    m_mediaThumbnailUrl = thumbnailUrl;
    m_mediaPositionMs = positionMs;
    m_mediaDurationMs = durationMs;

    const QString currentLine = lyrics.value(QStringLiteral("current_line")).toString();
    const QString nextLine = lyrics.value(QStringLiteral("next_line")).toString();
    const int activeIndex = lyrics.value(QStringLiteral("active_index"), -1).toInt();
    const double lineProgress = lyrics.value(QStringLiteral("line_progress"), 0.0).toDouble();
    const qint64 lineStartMs = lyrics.value(QStringLiteral("line_start_ms"), 0).toLongLong();
    const qint64 lineEndMs = lyrics.value(QStringLiteral("line_end_ms"), 0).toLongLong();
    const bool lyricsProgressStateChanged = currentLine != m_lyricsCurrentLine
        || nextLine != m_lyricsNextLine || activeIndex != m_lyricsActiveIndex
        || lineProgress != m_lyricsLineProgress || lineStartMs != m_lyricsLineStartMs
        || lineEndMs != m_lyricsLineEndMs;
    m_lyricsCurrentLine = currentLine;
    m_lyricsNextLine = nextLine;
    m_lyricsActiveIndex = activeIndex;
    m_lyricsLineProgress = lineProgress;
    m_lyricsLineStartMs = lineStartMs;
    m_lyricsLineEndMs = lineEndMs;

    if (mediaStateChanged)
        emit mediaChanged();
    if (lyricsProgressStateChanged)
        emit lyricsProgressChanged();
}

void IpcClient::applyPerfUpdate(const QVariantMap &perf, const QVariantMap &traffic) {
    bool changed = false;
    if (!perf.isEmpty()) {
        const int cpu = perf.value(QStringLiteral("cpu_percent"), 0).toInt();
        const double ru = perf.value(QStringLiteral("ram_used_gb"), 0.0).toDouble();
        const double rt = perf.value(QStringLiteral("ram_total_gb"), 0.0).toDouble();
        const int rp = perf.value(QStringLiteral("ram_percent"), 0).toInt();
        const double nd = perf.value(QStringLiteral("net_down_kbps"), 0.0).toDouble();
        const double nu = perf.value(QStringLiteral("net_up_kbps"), 0.0).toDouble();
        const QVariantList ch = perf.value(QStringLiteral("cpu_history")).toList();
        const QVariantList rh = perf.value(QStringLiteral("ram_history")).toList();
        if (cpu != m_cpuPercent || ru != m_ramUsedGb || rt != m_ramTotalGb || rp != m_ramPercent
            || nd != m_netDownKbps || nu != m_netUpKbps || ch != m_cpuHistory || rh != m_ramHistory) {
            m_cpuPercent = cpu;
            m_ramUsedGb = ru;
            m_ramTotalGb = rt;
            m_ramPercent = rp;
            m_netDownKbps = nd;
            m_netUpKbps = nu;
            m_cpuHistory = ch;
            m_ramHistory = rh;
            changed = true;
        }
    }
    if (!traffic.isEmpty() && traffic != m_traffic) {
        m_traffic = traffic;
        changed = true;
    }
    if (changed) {
        emit perfChanged();
    }
}

void IpcClient::pinShellWindows(const QVariantList &hwnds) {
    QJsonArray arr;
    for (const QVariant &v : hwnds) {
        arr.append(static_cast<qint64>(v.toULongLong()));
    }
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("pin_shell_windows");
    obj[QStringLiteral("hwnds")] = arr;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setShellMode(const QString &mode) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_shell_mode");
    obj[QStringLiteral("mode")] = mode;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setAutostart(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_autostart");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setLowMemoryRenderLoop(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_low_memory_render_loop");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setGamingLowUsage(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_gaming_low_usage");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setTopDrawerHoverConfig(bool hoverEnabled, bool disableWhenMaximized) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_top_drawer_hover_config");
    obj[QStringLiteral("hover_enabled")] = hoverEnabled;
    obj[QStringLiteral("disable_when_maximized")] = disableWhenMaximized;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setFrameStyle(const QString &style) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_frame_style");
    obj[QStringLiteral("style")] = style;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updatePresentationConfig(const QVariantMap &patch) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_presentation_config");
    obj[QStringLiteral("patch")] = QJsonObject::fromVariantMap(patch);
    sendAppCommand(obj);
}

void IpcClient::setDrawerMediaStyle(const QString &style) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_drawer_media_style");
    obj[QStringLiteral("style")] = style;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setBarHoverPopout(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_bar_hover_popout");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setTimeFormat12h(bool use12h) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_time_format12h");
    obj[QStringLiteral("use_12h")] = use12h;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateBarAppearance(
    const QString &position,
    const QString &drawerEdge,
    int width,
    double fontScale,
    double iconScale,
    const QString &clockStyle,
    const QString &widgetStyle
) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_bar_appearance");
    obj[QStringLiteral("position")] = position;
    obj[QStringLiteral("drawer_edge")] = drawerEdge;
    obj[QStringLiteral("width")] = width;
    obj[QStringLiteral("font_scale")] = fontScale;
    obj[QStringLiteral("icon_scale")] = iconScale;
    obj[QStringLiteral("clock_style")] = clockStyle;
    obj[QStringLiteral("widget_style")] = widgetStyle;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setDarkMode(bool dark) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_dark_mode");
    obj[QStringLiteral("dark")] = dark;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setSurfaceOpacity(double opacity) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_surface_opacity");
    obj[QStringLiteral("opacity")] = opacity;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::switchDesktop(int index) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("switch_desktop");
    obj[QStringLiteral("index")] = index;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::moveRunningAppToDesktop(const QString &groupKey, int index) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("move_running_app_to_desktop");
    obj[QStringLiteral("group_key")] = groupKey;
    obj[QStringLiteral("index")] = index;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::cycleDesktop(int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("cycle_desktop");
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::renameDesktop(int index, const QString &name) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("rename_desktop");
    obj[QStringLiteral("index")] = index;
    obj[QStringLiteral("name")] = name;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::deleteDesktop(int index) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("delete_desktop");
    obj[QStringLiteral("index")] = index;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setVolume(int percent) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_volume");
    obj[QStringLiteral("percent")] = percent;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::adjustVolume(int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("adjust_volume");
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleMute() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_mute");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setAppVolume(int pid, int percent) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_app_volume");
    obj[QStringLiteral("pid")] = pid;
    obj[QStringLiteral("percent")] = percent;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleAppMute(int pid) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_app_mute");
    obj[QStringLiteral("pid")] = pid;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setBrightness(int percent) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_brightness");
    obj[QStringLiteral("percent")] = percent;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleDnd() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_dnd");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleWifi() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_wifi");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshWifi() {
    if (wifiBusy()) return;
    m_wifiFeedback.clear();
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_wifi");
    sendAppCommand(obj);
}

void IpcClient::connectWifi(const QString &ssid, bool manual, bool open) {
    if (wifiBusy()) return;
    m_wifiFeedback.clear();
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("connect_wifi");
    obj[QStringLiteral("ssid")] = ssid;
    obj[QStringLiteral("manual")] = manual;
    obj[QStringLiteral("open")] = open;
    sendAppCommand(obj);
}

QString IpcClient::wifiInputError(const QString &ssid, const QString &password) const {
    if (ssid.trimmed().isEmpty() || !ssid.isValidUtf16() || ssid.toUtf8().size() > 32
        || ssid.contains(QChar::Null))
        return QStringLiteral("Enter a network name of 1 to 32 UTF-8 bytes.");
    if (!password.isEmpty() && (password.size() < 8 || password.size() > 63
        || std::any_of(password.cbegin(), password.cend(), [](QChar c) {
            return c.unicode() < 32 || c.unicode() > 126;
        }))) return QStringLiteral("Use 8 to 63 printable ASCII characters.");
    return {};
}

void IpcClient::joinPersonalWifi(const QString &ssid, bool hidden, const QString &password) {
    if (!wifiEnabled() || wifiBusy()) return;
    m_wifiFeedback = wifiInputError(ssid, password);
    if (m_wifiFeedback.isEmpty() && password.isEmpty()) m_wifiFeedback = QStringLiteral("Enter a password.");
    if (!m_wifiFeedback.isEmpty()) {
        emit stateChanged();
        return;
    }
    m_wifiJoining = true;
    m_wifiFeedback = QStringLiteral("Connecting to %1...").arg(ssid);
    emit stateChanged();
    auto *watcher = new QFutureWatcher<QString>(this);
    connect(watcher, &QFutureWatcher<QString>::finished, this, [this, watcher] {
        m_wifiJoining = false;
        m_wifiFeedback = watcher->result();
        watcher->deleteLater();
        emit stateChanged();
    });
    watcher->setFuture(QtConcurrent::run([ssid, hidden, key = QString(password.constData(), password.size())]() mutable -> QString {
        auto wipeKey = qScopeGuard([&] { SecureZeroMemory(key.data(), key.size() * sizeof(QChar)); });
        const auto error = [](DWORD code) {
            return code == ERROR_ACCESS_DENIED ? QStringLiteral("Wi-Fi access denied. Check Windows location permissions.")
                : QStringLiteral("Wi-Fi request failed (Windows error %1).").arg(code);
        };
        HANDLE handle = nullptr;
        DWORD version = 0;
        DWORD code = WlanOpenHandle(2, nullptr, &version, &handle);
        if (code) return error(code);
        auto close = qScopeGuard([&] { WlanCloseHandle(handle, nullptr); });
        WLAN_INTERFACE_INFO_LIST *interfaces = nullptr;
        code = WlanEnumInterfaces(handle, nullptr, &interfaces);
        if (code) return error(code);
        auto freeInterfaces = qScopeGuard([&] { WlanFreeMemory(interfaces); });
        if (!interfaces->dwNumberOfItems) return QStringLiteral("No Wi-Fi adapter found.");
        const GUID *guid = &interfaces->InterfaceInfo[0].InterfaceGuid;
        const auto bytes = ssid.toUtf8();
        const auto matches = [&](const DOT11_SSID &id) {
            return id.uSSIDLength == bytes.size() && !memcmp(id.ucSSID, bytes.constData(), bytes.size());
        };
        WLAN_AVAILABLE_NETWORK_LIST *networks = nullptr;
        code = WlanGetAvailableNetworkList(handle, guid, 0, nullptr, &networks);
        if (code) return error(code);
        auto freeNetworks = qScopeGuard([&] { WlanFreeMemory(networks); });
        bool found = false, personal = false, sae = false;
        // MinGW 13 lacks DOT11_AUTH_ALGO_WPA3_SAE (9).
        for (DWORD i = 0; i < networks->dwNumberOfItems; ++i) {
            const auto &net = networks->Network[i];
            if (!matches(net.dot11Ssid)) continue;
            found = true;
            if (!net.bSecurityEnabled || net.dot11DefaultCipherAlgorithm != DOT11_CIPHER_ALGO_CCMP) continue;
            sae |= net.dot11DefaultAuthAlgorithm == 9;
            personal |= net.dot11DefaultAuthAlgorithm == DOT11_AUTH_ALGO_RSNA_PSK;
        }
        if (!found && !hidden) return QStringLiteral("Network unavailable. Refresh and try again.");
        if (found && !personal && !sae) return QStringLiteral("Security changed or unsupported. Use WPA2/WPA3 Personal with AES.");

        QString xml = QStringLiteral("<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">"
            "<name>%1</name><SSIDConfig><SSID><hex>%2</hex></SSID><nonBroadcast>%3</nonBroadcast></SSIDConfig>"
            "<connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security>"
            "<authEncryption><authentication>%4</authentication><encryption>AES</encryption><useOneX>false</useOneX>"
            "</authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>")
            .arg(ssid.toHtmlEscaped(), QString::fromLatin1(bytes.toHex()), hidden ? QStringLiteral("true") : QStringLiteral("false"),
                 sae ? QStringLiteral("WPA3SAE") : QStringLiteral("WPA2PSK"));
        xml.reserve(xml.size() + 512);
        for (const QChar c : std::as_const(key)) {
            if (c == '&') xml += QStringLiteral("&amp;");
            else if (c == '<') xml += QStringLiteral("&lt;");
            else if (c == '>') xml += QStringLiteral("&gt;");
            else xml += c;
        }
        SecureZeroMemory(key.data(), key.size() * sizeof(QChar));
        xml += QStringLiteral("</keyMaterial></sharedKey></security></MSM></WLANProfile>");
        WLAN_CONNECTION_PARAMETERS params{};
        params.wlanConnectionMode = wlan_connection_mode_temporary_profile;
        params.strProfile = reinterpret_cast<LPCWSTR>(xml.utf16());
        params.dot11BssType = dot11_BSS_type_infrastructure;
        code = WlanConnect(handle, guid, &params, nullptr);
        SecureZeroMemory(xml.data(), xml.size() * sizeof(QChar));
        if (code) return error(code);
        for (int poll = 0; poll < 50; ++poll) {
            QThread::msleep(500);
            DWORD size = 0;
            void *data = nullptr;
            code = WlanQueryInterface(handle, guid, wlan_intf_opcode_current_connection, nullptr, &size, &data, nullptr);
            if (code == ERROR_INVALID_STATE) continue;
            if (code) return error(code);
            auto release = qScopeGuard([&] { WlanFreeMemory(data); });
            const auto *current = static_cast<const WLAN_CONNECTION_ATTRIBUTES *>(data);
            if (size < sizeof(*current) || current->isState != wlan_interface_state_connected
                || !matches(current->wlanAssociationAttributes.dot11Ssid) || !current->wlanSecurityAttributes.bSecurityEnabled) continue;
            if (current->wlanConnectionMode == wlan_connection_mode_temporary_profile
                && WlanSaveTemporaryProfile(handle, guid, reinterpret_cast<LPCWSTR>(ssid.utf16()), nullptr,
                                            WLAN_PROFILE_USER, FALSE, nullptr))
                return QStringLiteral("Connected, but Windows could not save this profile.");
            return QStringLiteral("Connected to %1").arg(ssid);
        }
        return QStringLiteral("Connection timed out. Check network name, password and security.");
    }));
}

void IpcClient::disconnectWifi() {
    if (wifiBusy()) return;
    m_wifiFeedback.clear();
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("disconnect_wifi");
    sendAppCommand(obj);
}

void IpcClient::toggleBluetooth() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_bluetooth");
    sendAppCommand(obj);
}

void IpcClient::refreshBluetooth() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_bluetooth");
    sendAppCommand(obj);
}

void IpcClient::scanBluetooth() {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("scan_bluetooth")}});
}

void IpcClient::pairBluetooth(const QString &address) {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("pair_bluetooth")},
                    {QStringLiteral("address"), address}});
}

void IpcClient::connectBluetooth(const QString &address, const QVariant &connect) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("connect_bluetooth");
    obj[QStringLiteral("address")] = address;
    if (connect.isValid()) obj[QStringLiteral("connect")] = connect.toBool();
    sendAppCommand(obj);
}

void IpcClient::toggleHotspot() {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("toggle_hotspot")}});
}

void IpcClient::toggleNightLight() {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("toggle_night_light")}});
}

void IpcClient::activateMagnifier() {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("activate_magnifier")}});
}

void IpcClient::cyclePowerProfile() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("cycle_power_profile");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setPowerPlan(const QString &guid) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_power_plan");
    obj[QStringLiteral("guid")] = guid;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::addCalendarEvent(const QString &date, const QString &title, const QString &timeHm) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("add_calendar_event");
    obj[QStringLiteral("date")] = date;
    obj[QStringLiteral("title")] = title;
    obj[QStringLiteral("time_hm")] = timeHm;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::deleteCalendarEvent(qint64 id) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("delete_calendar_event");
    obj[QStringLiteral("id")] = id;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::addVisualizerWhitelist(const QString &app) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("add_visualizer_whitelist");
    obj[QStringLiteral("app")] = app;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::removeVisualizerWhitelist(const QString &app) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("remove_visualizer_whitelist");
    obj[QStringLiteral("app")] = app;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::addLyricsWhitelist(const QString &app) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("add_lyrics_whitelist");
    obj[QStringLiteral("app")] = app;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::removeLyricsWhitelist(const QString &app) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("remove_lyrics_whitelist");
    obj[QStringLiteral("app")] = app;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWidgetsEditMode(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_widgets_edit_mode");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWidgetEnabled(const QString &id, bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_widget_enabled");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::moveWidget(const QString &id, int x, int y) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("move_widget");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("x")] = x;
    obj[QStringLiteral("y")] = y;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::resizeWidget(const QString &id, double scale) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("resize_widget");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("scale")] = scale;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::resetWidgetPositions() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reset_widget_positions");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::reloadWidgets() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reload_widgets");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::openWidgetsDir() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_widgets_dir");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setClockStyle(const QString &style) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_clock_style");
    obj[QStringLiteral("style")] = style;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWidgetStyle(const QString &target, const QString &style) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_widget_style");
    obj[QStringLiteral("target")] = target;
    obj[QStringLiteral("style")] = style;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setClockAutoPlace(bool enabled) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_clock_auto_place");
    obj[QStringLiteral("enabled")] = enabled;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateClockAnimConfig(bool smooth, int durationMs, const QString &easing, int sensitivityPx) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_clock_anim_config");
    obj[QStringLiteral("smooth")] = smooth;
    obj[QStringLiteral("duration_ms")] = durationMs;
    obj[QStringLiteral("easing")] = easing;
    obj[QStringLiteral("sensitivity_px")] = sensitivityPx;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::moveRunningApp(const QString &groupKey, const QString &targetKey) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("move_running_app");
    obj[QStringLiteral("group_key")] = groupKey;
    obj[QStringLiteral("target_key")] = targetKey;
    sendAppCommand(obj);
}

void IpcClient::activateWindow(qulonglong hwnd) {
    // The no-activate bar receives the input, but Core performs the window switch.
    if (m_corePid > 0) AllowSetForegroundWindow(static_cast<DWORD>(m_corePid));
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("activate_window");
    obj[QStringLiteral("hwnd")] = static_cast<qint64>(hwnd);
    sendAppCommand(obj);
}

void IpcClient::closeWindow(qulonglong hwnd) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("close_window");
    obj[QStringLiteral("hwnd")] = static_cast<qint64>(hwnd);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::closeWindowChecked(qulonglong hwnd, uint pid, const QString &exePath, const QString &processCreated) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("close_window_checked");
    obj[QStringLiteral("hwnd")] = static_cast<qint64>(hwnd);
    obj[QStringLiteral("pid")] = static_cast<qint64>(pid);
    obj[QStringLiteral("exe_path")] = exePath;
    obj[QStringLiteral("process_created")] = processCreated;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::activateTrayApp(qulonglong hwnd, int pid) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("activate_tray_app");
    obj[QStringLiteral("hwnd")] = static_cast<qint64>(hwnd);
    obj[QStringLiteral("pid")] = pid;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::trayIconAction(const QString &id, const QString &button) {
    // The UI received the mouse click, so it can grant the tray app foreground rights directly.
    for (const auto &item : std::as_const(m_trayApps)) {
        const auto icon = item.toMap();
        if (icon.value(QStringLiteral("id")).toString() != id) continue;
        const auto pid = icon.value(QStringLiteral("pid")).toUInt();
        if (pid) AllowSetForegroundWindow(pid);
        break;
    }
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("tray_icon_action");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("button")] = button;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::togglePinTrayApp(const QString &appKey) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_pin_tray_app");
    obj[QStringLiteral("app_key")] = appKey;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::movePinnedTrayApp(const QString &appKey, int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("move_pinned_tray_app");
    obj[QStringLiteral("app_key")] = appKey;
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshTrayIcons() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_tray_icons");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshWeather() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_weather");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWeatherLocation(const QString &location) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_weather_location");
    obj[QStringLiteral("location")] = location;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::cycleCryptoCoin(int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("cycle_crypto_coin");
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::selectCryptoCoin(int index) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("select_crypto_coin");
    obj[QStringLiteral("index")] = index;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleCryptoCurrency() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_crypto_currency");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::requestCryptoChart(const QString &coinId, int days) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("request_crypto_chart");
    obj[QStringLiteral("coin_id")] = coinId;
    obj[QStringLiteral("days")] = days;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshCrypto() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_crypto");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::addCryptoCoin(const QString &coin) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("add_crypto_coin");
    obj[QStringLiteral("coin")] = coin;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::removeCryptoCoin(const QString &coinId) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("remove_crypto_coin");
    obj[QStringLiteral("coin_id")] = coinId;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWidgetVisibility(const QString &key, bool visible) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_widget_visibility");
    obj[QStringLiteral("key")] = key;
    obj[QStringLiteral("visible")] = visible;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setBarWidgetSection(const QString &id, const QString &section) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_bar_widget_section");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("section")] = section;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::reorderBarWidget(const QString &id, const QString &target) {
    sendJsonLine(QJsonDocument(QJsonObject{{"type", "reorder_bar_widget"}, {"id", id}, {"target", target}}).toJson(QJsonDocument::Compact));
}

void IpcClient::moveBarWidget(const QString &id, int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("move_bar_widget");
    obj[QStringLiteral("id")] = id;
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::resetBarLayout() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reset_bar_layout");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::openDrivePath(const QString &letter) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_drive_path");
    obj[QStringLiteral("letter")] = letter;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setPrimaryDiskDrive(const QString &letter) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_primary_disk_drive");
    obj[QStringLiteral("letter")] = letter;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::resetTrafficSession() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reset_traffic_session");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::watchInternetUsage(int days) {
    if (m_connected)
        sendAppCommand(QJsonObject{{"type", "watch_internet_usage"}, {"days", days}});
}

bool IpcClient::startUsageHelper() {
    if (!connected() || !QCoreApplication::arguments().contains(QStringLiteral("--ui"))) return false;
    const auto exe = QCoreApplication::applicationFilePath().toStdWString();
    return reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, L"runas", exe.c_str(),
        L"--keyhook --usage-only", nullptr, SW_HIDE)) > 32;
}

int IpcClient::clearUsageHistory() {
    m_usageClearRequestId = m_usageClearRequestId == 2147483647 ? 1 : m_usageClearRequestId + 1;
    const auto command = QJsonObject{{"type", "clear_usage_history"}, {"request_id", m_usageClearRequestId}};
    return sendJsonLine(QJsonDocument(command).toJson(QJsonDocument::Compact)) ? m_usageClearRequestId : 0;
}

void IpcClient::selectLyricsSource(const QString &sourceId) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("select_lyrics_source");
    obj[QStringLiteral("track_key")] = m_lyricsTrackKey;
    obj[QStringLiteral("source_id")] = sourceId;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshLyrics() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_lyrics");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::clearLyricsCache() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("clear_lyrics_cache");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::openManualLyricsDir() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_manual_lyrics_dir");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::importManualLyrics(const QString &filePath) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("import_manual_lyrics");
    obj[QStringLiteral("file_path")] = filePath;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::deleteManualLyrics() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("delete_manual_lyrics");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateLyricsConfig(const QVariantMap &cfg) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_lyrics_config");
    obj[QStringLiteral("lyrics")] = QJsonObject::fromVariantMap(cfg);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

QStringList IpcClient::systemFontFamilies() const {
    return QFontDatabase::families();
}

void IpcClient::setMicVolume(int percent) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_mic_volume");
    obj[QStringLiteral("percent")] = percent;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::toggleMicMute() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("toggle_mic_mute");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setDefaultAudioDevice(const QString &deviceId, bool isInput) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_default_audio_device");
    obj[QStringLiteral("device_id")] = deviceId;
    obj[QStringLiteral("is_input")] = isInput;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::clearNotifications() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("clear_notifications");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::dismissNotification(qulonglong id) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("dismiss_notification");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::activateNotification(qulonglong id) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("activate_notification");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::replyNotification(qulonglong id, const QString &inputId, const QString &text, const QString &arguments) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reply_notification");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    obj[QStringLiteral("input_id")] = inputId;
    obj[QStringLiteral("text")] = text;
    obj[QStringLiteral("arguments")] = arguments;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::actionNotification(qulonglong id, const QString &arguments, const QString &activationType) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("action_notification");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    obj[QStringLiteral("arguments")] = arguments;
    obj[QStringLiteral("activation_type")] = activationType;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshNotifications() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_notifications");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::testNotification() {
    // This is a UI-only preview; it must never create or alter a Windows notification.
    emit testNotificationRequested();
}

void IpcClient::testReminderSound() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("test_reminder_sound");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::launchLaunchpadApp(const QString &path) {
    if (m_corePid > 0) AllowSetForegroundWindow(static_cast<DWORD>(m_corePid));
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("launch_launchpad_app");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::addLaunchpadApp(const QString &title, const QString &path, const QString &icon, const QString &group) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("add_launchpad_app");
    obj[QStringLiteral("title")] = title;
    obj[QStringLiteral("path")] = path;
    obj[QStringLiteral("icon")] = icon;
    obj[QStringLiteral("group")] = group;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateLaunchpadApp(qulonglong id, const QString &title, const QString &path, const QString &icon, const QString &group) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_launchpad_app");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    obj[QStringLiteral("title")] = title;
    obj[QStringLiteral("path")] = path;
    obj[QStringLiteral("icon")] = icon;
    obj[QStringLiteral("group")] = group;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::importYasbLaunchpad() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("import_yasb_launchpad");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::moveLaunchpadApp(const QVariantList &ids) {
    sendAppCommand({{QStringLiteral("type"), QStringLiteral("move_launchpad_app")},
                    {QStringLiteral("ids"), QJsonArray::fromVariantList(ids)}});
}

void IpcClient::removeLaunchpadApp(qulonglong id) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("remove_launchpad_app");
    obj[QStringLiteral("id")] = static_cast<qint64>(id);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::openLaunchpadDir() {
    if (m_corePid > 0) AllowSetForegroundWindow(static_cast<DWORD>(m_corePid));
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_launchpad_dir");
    sendAppCommand(obj);
}

void IpcClient::updateVisualizerConfig(const QVariantMap &cfg) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_visualizer_config");
    obj[QStringLiteral("visualizer")] = QJsonObject::fromVariantMap(cfg);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateHotkeysConfig(const QVariantMap &cfg) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_hotkeys_config");
    obj[QStringLiteral("hotkeys")] = QJsonObject::fromVariantMap(cfg);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setWallpaperFolder(const QString &folder) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_wallpaper_folder");
    obj[QStringLiteral("folder")] = folder;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::selectWallpaper(const QString &path) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("select_wallpaper");
    obj[QStringLiteral("path")] = path;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::cycleWallpaper(int delta) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("cycle_wallpaper");
    obj[QStringLiteral("delta")] = delta;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::randomWallpaper() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("random_wallpaper");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::updateWallpaperConfig(const QVariantMap &cfg) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("update_wallpaper_config");
    obj[QStringLiteral("wallpaper")] = QJsonObject::fromVariantMap(cfg);
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshWallpapers() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_wallpapers");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::openSystemSettings(const QString &uri) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_system_settings");
    obj[QStringLiteral("uri")] = uri;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::searchApps(const QString &query) {
    m_latestLauncherQuery = query;
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("search_apps");
    obj[QStringLiteral("query")] = query;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshApps() {
    if (m_appIndexRefreshing) return;
    m_appIndexError.clear();
    m_appIndexRefreshing = sendJsonLine(QByteArrayLiteral("{\"type\":\"refresh_apps\"}"));
    if (!m_appIndexRefreshing)
        m_appIndexError = QStringLiteral("Could not request app refresh. Reconnect and try again.");
    emit appIndexStatusChanged();
}

void IpcClient::launchApp(const QString &path) {
    if (m_corePid > 0) AllowSetForegroundWindow(static_cast<DWORD>(m_corePid));
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("launch_app");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::launchAppAdmin(const QString &path) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("launch_app_admin");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::openFileLocation(const QString &path) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("open_file_location");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::copyFilePath(const QString &path) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("copy_file_path");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::copyFile(const QString &path) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("copy_file");
    obj[QStringLiteral("path")] = path;
    sendAppCommand(obj);
}

void IpcClient::mediaAction(const QString &action) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("media_action");
    obj[QStringLiteral("action")] = action;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::mediaSeek(qint64 positionMs) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("media_seek");
    obj[QStringLiteral("position_ms")] = positionMs;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setDashboardOpen(bool open) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_dashboard_open");
    obj[QStringLiteral("open")] = open;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setDashboardTab(int tab) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_dashboard_tab");
    obj[QStringLiteral("tab")] = tab;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::setPopoutState(bool open, const QString &section) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("set_popout_state");
    obj[QStringLiteral("open")] = open;
    obj[QStringLiteral("section")] = section;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::refreshWallpaperTheme() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("refresh_wallpaper_theme");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::reloadConfig() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("reload_config");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::powerAction(const QString &action) {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("power_action");
    obj[QStringLiteral("action")] = action;
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::triggerRescue() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("trigger_rescue");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::restartShell() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("restart_shell");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}

void IpcClient::quitShell() {
    QJsonObject obj;
    obj[QStringLiteral("type")] = QStringLiteral("quit_shell");
    sendJsonLine(QJsonDocument(obj).toJson(QJsonDocument::Compact));
}
