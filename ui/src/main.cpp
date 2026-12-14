#include <QGuiApplication>
#include <QIcon>
#include <QImage>
#include <QPixmap>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QSurfaceFormat>
#include <QTimer>
#include <windows.h>
#include <shellapi.h>
#include <psapi.h>

#include "app_icon_provider.hpp"
#include "ipc_client.hpp"
#include "win_surface.hpp"

extern "C" __declspec(dllexport) int celestia_run_ui(int argc, char *argv[]) {
    // Enable Per-Monitor DPI v2 before Qt initializes any screen metrics.
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

    // Hardware-accelerated Direct3D 11 RHI backend (native Windows GPU rendering).
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Direct3D11);
    QGuiApplication::setHighDpiScaleFactorRoundingPolicy(
        Qt::HighDpiScaleFactorRoundingPolicy::PassThrough
    );

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("Celestia-X1"));
    app.setOrganizationName(QStringLiteral("CelestiaX1"));
    app.setQuitOnLastWindowClosed(false);

    // Set application-wide Celestia-X1 icon from executable resource so Settings & Taskbar Peek always show it!
    wchar_t exePath[MAX_PATH]{};
    if (GetModuleFileNameW(nullptr, exePath, MAX_PATH) > 0) {
        HICON hBig = nullptr;
        if (ExtractIconExW(exePath, 0, &hBig, nullptr, 1) > 0 && hBig) {
            QImage icoImg = QImage::fromHICON(hBig);
            DestroyIcon(hBig);
            if (!icoImg.isNull()) {
                app.setWindowIcon(QIcon(QPixmap::fromImage(icoImg)));
            }
        }
    }

    IpcClient ipcClient;
    WinSurfaceHelper surfaceHelper;

    QObject::connect(&ipcClient, &IpcClient::shutdownRequested, &app, [&]() {
        surfaceHelper.unregisterAllAppBars();
        ipcClient.stop();
        app.quit();
    });

    QObject::connect(&app, &QCoreApplication::aboutToQuit, [&]() {
        surfaceHelper.unregisterAllAppBars();
        ipcClient.stop();
    });

    QQmlApplicationEngine engine;
    engine.addImageProvider(QStringLiteral("appicon"), new AppIconProvider());
    engine.rootContext()->setContextProperty(QStringLiteral("Core"), &ipcClient);
    engine.rootContext()->setContextProperty(QStringLiteral("WinSurface"), &surfaceHelper);

    ipcClient.start();

    // Idle memory diet: every 30s, hand cold (not recently touched) pages back to Windows.
    // Hot pages fault straight back in on demand, so there is no functional or visual change;
    // it only removes the long-lived "high-water mark" of decoded images / shader & QML compile
    // scratch from the Working Set that Task Manager reports.
    QTimer workingSetTrimTimer;
    workingSetTrimTimer.setInterval(45000);
    QObject::connect(&workingSetTrimTimer, &QTimer::timeout, &app, []() {
        EmptyWorkingSet(GetCurrentProcess());
    });
    workingSetTrimTimer.start();
    QTimer::singleShot(10000, &app, []() { EmptyWorkingSet(GetCurrentProcess()); });

    QObject::connect(
        &engine,
        &QQmlApplicationEngine::objectCreationFailed,
        &app,
        []() { QCoreApplication::exit(-1); },
        Qt::QueuedConnection
    );

    engine.loadFromModule(QStringLiteral("CelestiaUI"), QStringLiteral("Main"));
    return app.exec();
}
