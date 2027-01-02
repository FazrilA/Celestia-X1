#include <QGuiApplication>
#include <QIcon>
#include <QImage>
#include <QPixmap>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QSurfaceFormat>
#include <windows.h>
#include <shellapi.h>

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

    // Drawers veto ordinary window closes. Core shutdown must still reach aboutToQuit.
    QObject::connect(&ipcClient, &IpcClient::shutdownRequested, &app, [] {
        QCoreApplication::exit(0);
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
