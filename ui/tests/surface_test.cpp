#include "ipc_client.hpp"
#include "app_icon_provider.hpp"
#include "win_surface.hpp"
#include <QImage>
#include <QPainter>
#include <QLibrary>
#include <QJsonDocument>
#include <QJsonObject>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickWindow>
#include <QProcess>
#include <QRegion>
#include <QScopeGuard>
#include <QTemporaryDir>
#include <QUrl>
#include <QtTest>
#include <psapi.h>
#include <algorithm>

// Keep the real QML disconnected from the shell and never reserve desktop space.
class DrawerCore : public IpcClient {
    Q_OBJECT
    Q_PROPERTY(bool reserveWorkArea READ disabled CONSTANT)
    Q_PROPERTY(bool taskbarHidden MEMBER taskbarHidden NOTIFY layoutConfigChanged)
    Q_PROPERTY(bool topHoverEnabled READ disabled CONSTANT)
    Q_PROPERTY(bool fullscreenActive MEMBER fullscreen NOTIFY fullscreenChanged)
    Q_PROPERTY(QString frameStyle READ frame CONSTANT)
    Q_PROPERTY(QString barPosition MEMBER edge NOTIFY layoutConfigChanged)
    Q_PROPERTY(QVariantMap presentationConfig MEMBER config NOTIFY presentationConfigChanged)
    Q_PROPERTY(double surfaceOpacity MEMBER fillOpacity NOTIFY stateChanged)
    Q_PROPERTY(QColor colorSurface MEMBER surfaceColor NOTIFY stateChanged)
    Q_PROPERTY(QVariantList runningAudioApps MEMBER audioApps NOTIFY runningAudioAppsChanged)
    Q_PROPERTY(QString drawerMediaStyle MEMBER mediaStyle NOTIFY stateChanged)
    Q_PROPERTY(bool hasMedia MEMBER mediaAvailable NOTIFY mediaChanged)
    Q_PROPERTY(QString mediaThumbnailUrl MEMBER coverUrl NOTIFY mediaChanged)
public:
    QVariantList audioApps;
    QString mediaStyle = "default";
    bool mediaAvailable = false;
    QString coverUrl;
    QStringList visualizerAdds, lyricsAdds;
    Q_INVOKABLE void addLyricsWhitelist(const QString &app) { lyricsAdds.append(app); }
    Q_INVOKABLE void addVisualizerWhitelist(const QString &app) { visualizerAdds.append(app); }
    double fillOpacity = 0.94;
    QColor surfaceColor = QColor("#151821");
    bool fullscreen = false;
    bool taskbarHidden = false;
    QString edge = "left";
    bool disabled() const { return false; }
    QString frame() const { return QStringLiteral("left_only"); }
    QVariantMap config = {{"launchpad_mode", "drawer"}, {"launcher_position", "widget"}};
signals:
    void fullscreenChanged();
};

class WorkspaceCore : public DrawerCore {
    Q_OBJECT
    Q_PROPERTY(QString virtualDesktopBackend READ backend CONSTANT)
    Q_PROPERTY(QVariantList desktops READ items NOTIFY stateChanged)
public:
    int current = 1;
    QList<int> switches, cycles;
    QVariantList pinned;
    Q_INVOKABLE void pinShellWindows(const QVariantList &windows) { pinned = windows; }
    QString backend() const { return QStringLiteral("Win11 Native COM"); }
    QVariantList items() const {
        QVariantList result;
        for (int i = 1; i <= 3; ++i)
            result << QVariantMap{{"index", i}, {"active", i == current}, {"occupied", true}};
        return result;
    }
    Q_INVOKABLE void switchDesktop(int index) { switches << index; }
    Q_INVOKABLE void cycleDesktop(int delta) { cycles << delta; }
};

class PeekCore : public DrawerCore {
    Q_OBJECT
    Q_PROPERTY(QVariantList runningWindows MEMBER windows NOTIFY runningWindowsChanged)
public:
    QVariantList windows;
    QList<qulonglong> activated;
    QVariantList closed;
    Q_INVOKABLE void activateWindow(qulonglong hwnd) { activated.append(hwnd); }
    Q_INVOKABLE void closeWindowChecked(qulonglong hwnd, uint pid, const QString &path, const QString &created) {
        closed.append(QVariantMap{{"hwnd", hwnd}, {"pid", pid}, {"exe_path", path}, {"process_created", created}});
    }
};

class LauncherRefreshCore : public DrawerCore {
    Q_OBJECT
    Q_PROPERTY(bool connected MEMBER online NOTIFY connectedChanged)
    Q_PROPERTY(bool appIndexRefreshing MEMBER refreshing NOTIFY appIndexStatusChanged)
    Q_PROPERTY(QString appIndexError MEMBER refreshError NOTIFY appIndexStatusChanged)
public:
    bool online = true;
    bool refreshing = false;
    QString refreshError;
    QStringList searches;
    int refreshes = 0;
    Q_INVOKABLE void searchApps(const QString &query) { searches.append(query); }
    Q_INVOKABLE void refreshApps() {
        ++refreshes;
        refreshing = true;
        emit appIndexStatusChanged();
    }
};

class LaunchpadCore : public IpcClient {
    Q_OBJECT
    Q_PROPERTY(QVariantMap presentationConfig MEMBER config NOTIFY presentationConfigChanged)
    Q_PROPERTY(QVariantList launchpadApps MEMBER apps NOTIFY launchpadAppsChanged)
public:
    QVariantMap config;
    QVariantList apps;
    QVariantList moved;
    int launches = 0, folders = 0;
    Q_INVOKABLE void moveLaunchpadApp(const QVariantList &ids) { moved = ids; }
    Q_INVOKABLE void launchLaunchpadApp(const QString &) { ++launches; }
    Q_INVOKABLE void openLaunchpadDir() { ++folders; }
    Q_INVOKABLE void updatePresentationConfig(const QVariantMap &patch) {
        config = QJsonObject::fromVariantMap(patch).toVariantMap();
        emit presentationConfigChanged();
    }
};

class ChartCore : public IpcClient {
    Q_OBJECT
    Q_PROPERTY(bool darkMode MEMBER dark NOTIFY modeChanged)
    Q_PROPERTY(QVariantMap traffic READ trafficData CONSTANT)
    Q_PROPERTY(QVariantMap crypto READ cryptoData CONSTANT)
public:
    bool dark = true;
    QVariantMap trafficData() const { return {{"down_history", QVariantList{10, 55, 25}}, {"up_history", QVariantList{5, 20, 10}}}; }
    QVariantMap cryptoData() const { return {{"chart_points", QVariantList{10, 11, 15}}}; }
signals:
    void modeChanged();
};

class UsageCore : public IpcClient {
    Q_OBJECT
    Q_PROPERTY(bool connected MEMBER online NOTIFY connectedChanged)
    Q_PROPERTY(QVariantMap internetUsage MEMBER usage NOTIFY internetUsageChanged)
public:
    bool online = true;
    QVariantMap usage;
    QList<int> watches;
    int clears = 0;
    Q_INVOKABLE void watchInternetUsage(int days) { watches.append(days); }
    int helperRequests = 0;
    Q_INVOKABLE bool startUsageHelper() { ++helperRequests; return true; }
    Q_INVOKABLE int clearUsageHistory() { return ++clears; }
};

class ControlsCore : public IpcClient {
    Q_OBJECT
    Q_PROPERTY(bool brightnessSupported MEMBER displaySupported NOTIFY stateChanged)
    Q_PROPERTY(QVariantList notifications MEMBER notices NOTIFY notificationsChanged)
    Q_PROPERTY(bool hasMedia MEMBER mediaAvailable NOTIFY mediaChanged)
    Q_PROPERTY(QString mediaThumbnailUrl MEMBER coverUrl NOTIFY mediaChanged)
    Q_PROPERTY(QString mediaTitle MEMBER song NOTIFY mediaChanged)
    Q_PROPERTY(QString mediaApp MEMBER player NOTIFY mediaChanged)
    Q_PROPERTY(QVariant nightLightEnabled MEMBER nightLightState NOTIFY stateChanged)
    Q_PROPERTY(bool wifiBusy MEMBER wifiPending NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap presentationConfig READ configuration NOTIFY presentationConfigChanged)
    Q_PROPERTY(bool bluetoothEnabled MEMBER enabled NOTIFY stateChanged)
    Q_PROPERTY(bool bluetoothSupported READ supported CONSTANT)
    Q_PROPERTY(QVariantList bluetoothDevices MEMBER devices NOTIFY bluetoothDevicesChanged)
public:
    bool displaySupported = false;
    bool enabled = true;
    bool wifiPending = false;
    QVariantList notices;
    bool mediaAvailable = false;
    QString coverUrl, song, player;
    int dismissed = 0;
    Q_INVOKABLE void dismissNotification(qulonglong id) { dismissed = int(id); }
    QVariantList wifiRequests;
    QVariantList personalRequests;
    void joinPersonalWifi(const QString &ssid, bool hidden, const QString &password) override {
        personalRequests.append(QVariantList{ssid, hidden, !password.isEmpty()});
        wifiPending = true;
        emit stateChanged();
    }
    Q_INVOKABLE void connectWifi(const QString &ssid, bool manual, bool open) {
        wifiRequests.append(QVariantList{ssid, manual, open});
        wifiPending = true;
        emit stateChanged();
    }
    QVariantMap config;
    bool supported() const { return true; }
    QString requestedAddress;
    QString pairAddress;
    QString bluetoothUri;
    int hotspotClicks = 0;
    QString addedCoin;
    Q_INVOKABLE void addCryptoCoin(const QString &coin) { addedCoin = coin; }
    int nightLightClicks = 0;
    QVariant nightLightState = false;
    int magnifierClicks = 0;
    Q_INVOKABLE void toggleHotspot() { ++hotspotClicks; }
    Q_INVOKABLE void toggleNightLight() { ++nightLightClicks; }
    Q_INVOKABLE void activateMagnifier() { ++magnifierClicks; }
    Q_INVOKABLE void pairBluetooth(const QString &address) { pairAddress = address; }
    Q_INVOKABLE void launchApp(const QString &uri) { bluetoothUri = uri; }
    QVariant requestedState;
    Q_INVOKABLE void connectBluetooth(const QString &address, const QVariant &connect) {
        requestedAddress = address;
        requestedState = connect;
    }
    QVariantMap configuration() const { return config; }
    QVariantList devices;
    Q_INVOKABLE void updatePresentationConfig(const QVariantMap &patch) {
        for (auto it = patch.cbegin(); it != patch.cend(); ++it) config.insert(it.key(), it.value());
        emit presentationConfigChanged();
    }
};

class LyricsCore : public ControlsCore {
    Q_OBJECT
    Q_PROPERTY(bool lyricsHasLyrics READ supported CONSTANT)
    Q_PROPERTY(bool mediaPlaying MEMBER playing NOTIFY mediaChanged)
    Q_PROPERTY(qint64 mediaPositionMs MEMBER positionMs NOTIFY mediaChanged)
    Q_PROPERTY(QString lyricsCurrentLine MEMBER line NOTIFY lyricsProgressChanged)
    Q_PROPERTY(QVariantList lyricsLines MEMBER lines NOTIFY lyricsContentChanged)
    Q_PROPERTY(int lyricsActiveIndex MEMBER activeIndex NOTIFY lyricsProgressChanged)
public:
    bool playing = true;
    qint64 positionMs = 0;
    QString line = QStringLiteral("A long lyric line that fills the compact pill before it shrinks");
    QVariantList lines;
    int activeIndex = -1;
};

class SurfaceTest : public QObject {
    Q_OBJECT

private slots:
    void initTestCase() {
        QLibrary library(UI_DLL);
        library.setLoadHints(QLibrary::PreventUnloadHint);
        QVERIFY2(library.load(), qPrintable(library.errorString()));
    }

    void detectsTrayPopupWithoutActivation() {
        WinSurfaceHelper surface;
        const auto popup = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, L"STATIC", L"",
            WS_POPUP, 10, 10, 190, 130, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        QVERIFY(popup);
        const auto cleanup = qScopeGuard([popup] { DestroyWindow(popup); });
        const auto pid = GetCurrentProcessId();
        QVERIFY(!surface.isNativeMenuOrPopupOpen(pid));
        ShowWindow(popup, SW_SHOWNOACTIVATE);
        QVERIFY(GetForegroundWindow() != popup);
        QVERIFY(surface.isNativeMenuOrPopupOpen(pid));
        QVERIFY(!surface.isNativeMenuOrPopupOpen(0));
        ShowWindow(popup, SW_HIDE);
        QVERIFY(!surface.isNativeMenuOrPopupOpen(pid));
    }

    void settingsIcon() {
        AppIconProvider provider;
        const QString id = QStringLiteral("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel");
        const auto img = provider.requestImage(QUrl::toPercentEncoding("hwnd:0||" + id), nullptr, QSize(32, 32));
        QCOMPARE(img.size(), QSize(32, 32));
        QVERIFY(img.hasAlphaChannel());
        QVERIFY(img.pixelColor(0, 0).alpha() < 32);
        QVERIFY(img.pixelColor(16, 16).alpha() > 128);
    }

    void artworkLoadsAtDisplayResolutionAndUnloadsWhenHidden() {
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        QImage image(3000, 1500, QImage::Format_RGB32);
        image.fill(Qt::red);
        {
            QPainter painter(&image);
            painter.fillRect(QRect(750, 0, 1500, 1500), Qt::green);
        }
        const QString path = temp.filePath("large-art.png");
        QVERIFY(image.save(path));
        QQmlApplicationEngine engine;
        engine.loadFromModule("CelestiaUI", "RoundedImage");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto item = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(item);
        QQuickWindow window;
        window.setColor(Qt::transparent);
        window.resize(120, 120);
        item->setParentItem(window.contentItem());
        item->setSize(window.size());
        QVERIFY(item->setProperty("source", QUrl::fromLocalFile(path)));
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QTRY_COMPARE(item->property("status").toInt(), 1);
        auto source = item->findChild<QQuickItem *>("roundedImageSource");
        QVERIFY(source);
        const auto decoded = source->property("sourceSize").toSize();
        qInfo() << "3000x1500 artwork decoded at" << decoded;
        QVERIFY(decoded.width() < 3000 && decoded.height() < 1500);
        QVERIFY(decoded.width() >= 120 * window.devicePixelRatio());
        QVERIFY(decoded.height() >= 120 * window.devicePixelRatio());
        auto frame = window.grabWindow();
        QVERIFY(!frame.isNull());
        const auto color = frame.pixelColor(frame.width() / 2, frame.height() / 2);
        QVERIFY(color.green() > 240 && color.red() < 10);
        QVERIFY(frame.pixelColor(frame.width() / 10, frame.height() / 2).green() > 240);
        QVERIFY(frame.pixelColor(frame.width() * 9 / 10, frame.height() / 2).green() > 240);
        QVERIFY(frame.pixelColor(0, 0).alpha() < 10);
        QVERIFY(item->setProperty("imageScale", 1.75));
        QTRY_VERIFY(source->property("sourceSize").toSize().width() >= 210 * window.devicePixelRatio());
        item->setVisible(false);
        QTRY_VERIFY(source->property("source").toUrl().isEmpty());
        item->setVisible(true);
        QTRY_COMPARE(item->property("status").toInt(), 1);
        window.hide();
        QTRY_VERIFY(source->property("source").toUrl().isEmpty());
        window.show();
        QTRY_COMPARE(item->property("status").toInt(), 1);
        item->setParentItem(nullptr);
    }

    void chartColors() {
        ChartCore core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "TrafficView");
        engine.loadFromModule("CelestiaUI", "CryptoView");
        QCOMPARE(engine.rootObjects().size(), 2);
        auto traffic = engine.rootObjects().first();
        auto crypto = engine.rootObjects().last();
        QObject *graph = nullptr;
        for (auto item : traffic->findChildren<QQuickItem *>()) {
            if (item->property("downloadColor").isValid()) graph = item;
        }
        QVERIFY(graph);
        for (bool dark : {true, false, true}) {
            core.dark = dark;
            emit core.modeChanged();
            const QColor green(dark ? "#a6e3a1" : "#126137");
            QCOMPARE(crypto->property("colorUp").value<QColor>(), green);
            QCOMPARE(graph->property("downloadColor").value<QColor>(), green);
            QCOMPARE(graph->property("uploadColor").value<QColor>(), dark ? core.colorPrimary() : QColor("#175c91"));
        }
    }

    void internetUsageRangeAndClear() {
        UsageCore core;
        QQuickWindow window;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "InternetUsageView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);
        view->setParentItem(window.contentItem());
        view->setSize(QSizeF(260, 480));
        window.resize(260, 480);
        window.show();
        window.requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(&window));
        QCOMPARE(core.watches, QList<int>{7});

        const auto publish = [&](int days, int download) {
            const QVariantMap measuredDay{{"start", days == 30 ? "2026-12-01" : "2026-12-29"}, {"end", "2026-12-29"},
                {"bytes", QVariantMap{{"download", download}, {"upload", 90}}}};
            const QVariantMap unknownDay{{"start", "2026-12-30"}, {"end", "2026-12-30"}};
            core.usage = {{"days", days}, {"buckets", download ? QVariantList{measuredDay, unknownDay} : QVariantList{unknownDay}},
                {"connection", QVariantMap{{"kind", "ethernet"}, {"name", "Test LAN"}, {"adapter", "Test adapter"}}}};
            emit core.internetUsageChanged();
        };
        const auto totals = [&]() { return view->property("totals").value<QJSValue>().toVariant().toMap(); };
        const auto displayedDays = [&]() { return view->property("usage").toMap().value("days").toInt(); };
        const auto connectionName = [&]() { return view->property("connection").toMap().value("name").toString(); };
        publish(7, 1000);
        QCOMPARE(totals().value("download").toInt(), 1000);
        QCOMPARE(totals().value("upload").toInt(), 90);
        QCOMPARE(view->property("dateRange").toString(), QString::fromUtf8("29 Dec 2026 – 30 Dec 2026"));
        QCOMPARE(view->property("networkStatus").toString(), QString::fromUtf8("Connected · default route"));

        QQuickItem *range = nullptr;
        QList<QQuickItem *> pending{view};
        while (!pending.isEmpty()) {
            auto item = pending.takeLast();
            if (item->objectName() == "internetUsageRange30") { range = item; break; }
            pending.append(item->childItems());
        }
        QVERIFY(range);
        range->forceActiveFocus();
        QTest::keyClick(&window, Qt::Key_Space);
        QCOMPARE(view->property("days").toInt(), 30);
        QCOMPARE(core.watches.last(), 30);
        for (int days : {90, 7, 30}) {
            QVERIFY(view->setProperty("days", days));
            publish(days == 90 ? 30 : 90, 500);
            QCOMPARE(connectionName(), "Test LAN");
            QCOMPARE(displayedDays(), 7);
            QCOMPARE(totals().value("download").toInt(), 1000);
            QCOMPARE(view->property("dateRange").toString(), QString::fromUtf8("29 Dec 2026 – 30 Dec 2026"));
        }
        publish(30, 2000);
        QCOMPARE(displayedDays(), 30);
        QCOMPARE(totals().value("download").toInt(), 2000);
        QVariantList apps;
        for (int i = 0; i < 12; ++i)
            apps.append(QVariantMap{{"name", QString("Long test app name %1").arg(i)},
                {"download", 12345 - i}, {"upload", 6789}});
        core.usage.insert("apps", apps);
        core.usage.insert("app_status", "ready");
        emit core.internetUsageChanged();
        QTRY_COMPARE(view->property("apps").toList().size(), 12);
        QTRY_VERIFY(view->property("contentHeight").toReal() > 1550);
        view->setProperty("contentY", 1000);
        publish(30, 2000); // A totals-only update omits the unchanged list.
        QCOMPARE(view->property("apps").toList().size(), 12);
        apps.append(QVariantMap{{"name", "New player"}, {"download", 5}, {"upload", 2}});
        core.usage.insert("apps", apps);
        core.usage.insert("app_status", "dps_stopped");
        emit core.internetUsageChanged();
        auto status = view->findChild<QObject *>("appUsageStatus");
        QVERIFY(status && status->property("text").toString().contains("DPS"));
        auto helper = view->findChild<QObject *>("startUsageHelper");
        QVERIFY(helper && helper->property("visible").toBool());
        QVERIFY(QMetaObject::invokeMethod(helper, "clicked"));
        QCOMPARE(core.helperRequests, 1);
        core.usage.insert("app_status", "etw");
        emit core.internetUsageChanged();
        QVERIFY(!helper->property("visible").toBool());
        QVERIFY(status->property("text").toString().contains("TCP/UDP"));
        QTest::qWait(50);
        QCOMPARE(view->property("contentY").toReal(), 1000.0);
        QCOMPARE(view->property("dateRange").toString(), QString::fromUtf8("1 Dec 2026 – 30 Dec 2026"));

        auto dialog = view->findChild<QObject *>("internetUsageClearDialog");
        auto clear = view->findChild<QObject *>("internetUsageClearButton");
        auto cancel = dialog ? dialog->findChild<QObject *>("internetUsageCancelClear") : nullptr;
        auto confirm = dialog ? dialog->findChild<QObject *>("internetUsageConfirmClear") : nullptr;
        QVERIFY(dialog && clear && cancel && confirm);
        QVERIFY(QMetaObject::invokeMethod(clear, "clicked"));
        QTRY_VERIFY(cancel->property("activeFocus").toBool());
        QTest::keyClick(&window, Qt::Key_Space);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(core.clears, 0);
        QVERIFY(QMetaObject::invokeMethod(clear, "clicked"));
        QTRY_VERIFY(cancel->property("activeFocus").toBool());
        QTest::keyClick(&window, Qt::Key_Escape);
        QTRY_VERIFY(!dialog->property("visible").toBool());
        QCOMPARE(core.clears, 0);
        QVERIFY(QMetaObject::invokeMethod(clear, "clicked"));
        QVERIFY(QMetaObject::invokeMethod(confirm, "clicked"));
        QCOMPARE(core.clears, 1);
        emit core.usageClearFinished(1, false);
        QCOMPARE(view->property("apps").toList().size(), 13);
        QVERIFY(!view->property("clearError").toString().isEmpty());
        QCOMPARE(totals().value("download").toInt(), 2000);
        QVERIFY(QMetaObject::invokeMethod(clear, "clicked"));
        QVERIFY(QMetaObject::invokeMethod(confirm, "clicked"));
        emit core.usageClearFinished(2, true);
        QVERIFY(view->property("apps").toList().isEmpty());
        QVERIFY(!totals().value("measured").toBool());
        QCOMPARE(connectionName(), "Test LAN");
        publish(30, 0);
        QVERIFY(view->property("clearError").toString().isEmpty());
        QVERIFY(!totals().value("measured").toBool());
        window.showMinimized();
        QTRY_COMPARE(core.watches.last(), 0);
        window.showNormal();
        QTRY_COMPARE(core.watches.last(), 30);
        view->setVisible(false);
        QCOMPARE(core.watches, (QList<int>{7, 30, 90, 7, 30, 0, 30, 0}));
        publish(30, 1000);
        core.online = false;
        emit core.connectedChanged();
        QVERIFY(!totals().value("measured").toBool());
        QVERIFY(connectionName().isEmpty());
        view->setParentItem(nullptr);
    }

    void bluetoothDevices() {
        ControlsCore core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "ControlCenterView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);
        QQuickWindow window;
        window.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
        window.resize(354, 450);
        view->setParentItem(window.contentItem());
        view->setSize(window.size());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        auto list = view->findChild<QQuickItem *>("bluetoothList");
        QVERIFY(list);
        auto tile = view->findChild<QQuickItem *>("bluetoothTile");
        QVERIFY(tile);
        QVERIFY(!tile->findChild<QObject *>("bluetoothTileTip"));
        for (auto name : {"bluetoothClose", "powerModeClose"})
            QCOMPARE(view->findChild<QObject *>(name)->property("caption"), view->findChild<QObject *>("wifiClose")->property("caption"));
        auto currentRow = [list] { return qobject_cast<QQuickItem *>(list->property("currentItem").value<QObject *>()); };
        auto currentAction = [&]() -> QQuickItem * {
            auto row = currentRow();
            return row ? row->findChild<QQuickItem *>("audioAction") : nullptr;
        };
        QVERIFY(view->setProperty("expandedPanel", "bluetooth"));
        for (int pct : {0, 87, 100, 101, -1}) {
            core.devices = {QVariantMap{{"connected", true}, {"kind", "audio"}, {"name", "Headphones"}, {"address", "fixture"},
                                        {"battery_percent", pct < 0 ? QVariant() : QVariant(pct)}, {"can_toggle", true}},
                            QVariantMap{{"connected", false}, {"name", "Mouse"}, {"remembered", true}, {"battery_percent", 42}}};
            emit core.bluetoothDevicesChanged();
            QCOMPARE(view->property("primaryBattery").toString(), pct >= 0 && pct <= 100 ? QString::number(pct) + "%" : QString());
            QTRY_COMPARE(list->property("count").toInt(), 2);
            QTRY_VERIFY(currentAction() && currentAction()->isVisible() && currentAction()->width() > 0 && currentAction()->x() > 0);
            QCOMPARE(currentRow()->property("battery").toString(), view->property("primaryBattery").toString());
            QVERIFY(!currentRow()->findChild<QObject *>("bluetoothDeviceTip"));
            const QPoint click = currentAction()->mapToScene({10, 10}).toPoint();
            QVERIFY(window.contentItem()->contains(click));
            QTest::mouseClick(&window, Qt::LeftButton, {}, click);
            QCOMPARE(core.requestedAddress, QString("fixture"));
            QCOMPARE(core.requestedState, QVariant(false));
            core.requestedState.clear();
        }
        core.devices.removeFirst();
        emit core.bluetoothDevicesChanged();
        QCOMPARE(view->property("primaryBattery").toString(), QString());
        QTRY_COMPARE(list->property("count").toInt(), 1);
        QTRY_VERIFY(currentAction() && !currentAction()->isVisible());
        QVERIFY(currentRow()->property("battery").toString().isEmpty());
        core.devices.append(QVariantMap{{"connected", false}, {"remembered", false}, {"address", "nearby"}, {"name", "Keyboard"}});
        emit core.bluetoothDevicesChanged();
        QTRY_COMPARE(list->property("count").toInt(), 1);
        auto footer = list->property("footerItem").value<QQuickItem *>();
        QVERIFY(footer);
        QQuickItem *pair = nullptr;
        for (auto child : footer->childItems()) {
            if ((pair = child->findChild<QQuickItem *>("bluetoothPair"))) break;
        }
        QVERIFY(pair);
        QVERIFY(QMetaObject::invokeMethod(pair, "clicked"));
        QCOMPARE(core.pairAddress, QString("nearby"));
        auto settings = view->findChild<QQuickItem *>("bluetoothSettings");
        QVERIFY(settings);
        QVERIFY(QMetaObject::invokeMethod(settings, "clicked"));
        QCOMPARE(core.bluetoothUri, QString("ms-settings:bluetooth"));
        for (auto name : {"bluetoothRefresh", "bluetoothClose"}) {
            auto button = view->findChild<QQuickItem *>(name);
            QVERIFY(button && button->isEnabled());
            QTest::mouseMove(&window, QPoint(2, 2));
            QTRY_COMPARE(button->property("color"), settings->property("color"));
            const auto rest = button->property("color");
            QTest::mouseMove(&window, button->mapToScene(button->boundingRect().center()).toPoint());
            QTRY_VERIFY(button->property("color") != rest);
        }
        core.devices.last() = QVariantMap{{"connected", false}, {"remembered", true}, {"address", "nearby"}, {"name", "Keyboard"}};
        emit core.bluetoothDevicesChanged();
        QTRY_COMPARE(list->property("count").toInt(), 2);
        core.devices = {QVariantMap{{"connected", QVariant()}, {"name", "Headphones"}, {"can_toggle", true}, {"battery_percent", 42}}};
        emit core.bluetoothDevicesChanged();
        QTRY_VERIFY(currentRow() && currentRow()->property("statusText").toString().startsWith("Status unavailable"));
        QVERIFY(!currentAction()->isVisible());
        QVERIFY(currentRow()->property("battery").toString().isEmpty());
        core.enabled = false;
        emit core.stateChanged();
        QTRY_COMPARE(list->property("count").toInt(), 0);
        view->setParentItem(nullptr);
    }

    void wifiManualWorkflow() {
        ControlsCore core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "ControlCenterView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = engine.rootObjects().first();
        view->setProperty("expandedPanel", "wifi");
        auto settings = view->findChild<QQuickItem *>("wifiSettings");
        QVERIFY(settings && QMetaObject::invokeMethod(settings, "clicked"));
        QCOMPARE(core.bluetoothUri, QString("ms-settings:network-wifi"));
        auto toggle = view->findChild<QQuickItem *>("wifiManualToggle");
        auto ssid = view->findChild<QQuickItem *>("wifiManualSsid");
        auto connect = view->findChild<QQuickItem *>("wifiManualConnect");
        auto mode = view->findChild<QQuickItem *>("wifiOpenMode");
        QVERIFY(toggle && ssid && connect && mode);
        QVERIFY(QMetaObject::invokeMethod(toggle, "click"));
        QVERIFY(ssid->isVisible());
        QVERIFY(!connect->isEnabled());
        ssid->setProperty("text", " hidden ");
        QVERIFY(connect->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(connect, "click"));
        QVERIFY(!connect->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(connect, "click"));
        QCOMPARE(core.wifiRequests, QVariantList({" hidden ", true, false}));
        core.wifiPending = false;
        emit core.stateChanged();
        QVERIFY(QMetaObject::invokeMethod(mode, "click"));
        QVERIFY(QMetaObject::invokeMethod(ssid, "accepted"));
        QCOMPARE(core.wifiRequests.mid(3), QVariantList({" hidden ", true, true}));
        core.wifiPending = false;
        emit core.stateChanged();
        auto key = view->findChild<QQuickItem *>("wifiPassword");
        auto panel = view->findChild<QQuickItem *>("wifiPanel");
        auto refresh = view->findChild<QQuickItem *>("wifiRefresh");
        auto close = view->findChild<QQuickItem *>("wifiClose");
        QVERIFY(key && panel && refresh && close);
        QVERIFY(!key->isVisible());
        QVERIFY(QMetaObject::invokeMethod(mode, "click"));
        QVERIFY(key->isVisible());
        key->setProperty("text", "short");
        QVERIFY(!connect->isEnabled());
        key->setProperty("text", "test<&>1");
        QVERIFY(key->property("displayText").toString() != key->property("text").toString());
        auto reveal = view->findChild<QQuickItem *>("wifiReveal");
        QVERIFY(reveal && reveal->isVisible());
        auto slash = reveal->findChild<QQuickItem *>("wifiSlash");
        QVERIFY(slash && slash->isVisible());
        QVERIFY(QMetaObject::invokeMethod(reveal, "click"));
        QVERIFY(!slash->isVisible());
        QCOMPARE(key->property("displayText").toString(), QString("test<&>1"));
        QVERIFY(QMetaObject::invokeMethod(reveal, "click"));
        QVERIFY(key->property("displayText") != key->property("text"));
        QVERIFY(QMetaObject::invokeMethod(reveal, "click"));
        QVERIFY(connect->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(key, "accepted"));
        QCOMPARE(core.personalRequests, QVariantList({" hidden ", true, true}));
        QVERIFY(!reveal->property("checked").toBool());
        QVERIFY(key->property("text").toString().isEmpty());
        QVERIFY(refresh->isEnabled() && close->isEnabled());
        QVERIFY(QMetaObject::invokeMethod(close, "clicked"));
        QVERIFY(!panel->isVisible());
        core.wifiPending = false;
        emit core.stateChanged();
        view->setProperty("expandedPanel", "wifi");
        QVERIFY(QMetaObject::invokeMethod(panel, "editNetwork", Q_ARG(QVariant, QVariant("Cafe")), Q_ARG(QVariant, QVariant(false))));
        QVERIFY(ssid->property("readOnly").toBool() && !mode->isVisible() && !connect->isEnabled());
        key->setProperty("text", "12345678");
        QVERIFY(QMetaObject::invokeMethod(connect, "click"));
        QCOMPARE(core.personalRequests.mid(3), QVariantList({"Cafe", false, true}));
        QCOMPARE(core.wifiRequests.size(), 6);
        QVERIFY(key->property("text").toString().isEmpty());
        QVERIFY(!core.wifiInputError(QString(17, QChar(0xe9)), {}).isEmpty());
        QVERIFY(!core.wifiInputError("Cafe", QString(64, 'a')).isEmpty());
        QVERIFY(core.wifiInputError(QString(16, QChar(0xe9)), QString(63, 'a')).isEmpty());
        core.wifiPending = false;
        emit core.stateChanged();
        key->setProperty("text", "unsubmitted");
        QVERIFY(QMetaObject::invokeMethod(close, "clicked"));
        QVERIFY(key->property("text").toString().isEmpty());
    }

    void flipTile() {
        IpcClient core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "FlipTile");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto tile = engine.rootObjects().first();
        tile->setProperty("digits", "59");
        tile->setProperty("digits", "00");
        QCOMPARE(tile->property("previous").toString(), QString("59"));
        QTRY_VERIFY(tile->property("angle").toReal() < 180);
        QTRY_COMPARE(tile->property("angle").toReal(), 180.0);
        QCOMPARE(tile->property("current").toString(), QString("00"));
    }

    void notificationDismissal() {
        ControlsCore core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "NotificationsView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        view->setSize({320, 400});
        auto feed = view->findChild<QQuickItem *>("notificationFeed");
        QVERIFY(feed);
        const auto notice = [](int id) {
            return QVariantMap{{"id", id}, {"body", ""}, {"logo_path", ""}, {"image_path", ""}};
        };
        for (QString effect : {"slide", "fade", "scale", "off"}) {
            core.config["notification_dismiss_animation"] = effect;
            emit core.presentationConfigChanged();
            core.notices = {notice(7), notice(8)};
            emit core.notificationsChanged();
            QCOMPARE(feed->property("count").toInt(), 2);
            core.dismissed = 0;
            QVERIFY(QMetaObject::invokeMethod(feed, "dismiss", Q_ARG(QVariant, QVariant(7))));
            QCOMPARE(core.dismissed, 7);
            emit core.notificationsChanged();
            QTRY_COMPARE(feed->property("count").toInt(), 1);
            core.notices.removeFirst();
            emit core.notificationsChanged();
        }
    }

    void wifiBusyHover() {
        ControlsCore core;
        core.wifiPending = true;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "ControlCenterView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);
        QQuickWindow window;
        window.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
        window.resize(354, 450);
        view->setParentItem(window.contentItem());
        view->setSize(window.size());
        view->setProperty("expandedPanel", "wifi");
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QVariant hover;
        for (auto name : {"wifiSettings", "wifiRefresh", "wifiClose"}) {
            auto button = view->findChild<QQuickItem *>(name);
            QVERIFY(button && button->isEnabled());
            QTest::mouseMove(&window, QPoint(2, 2));
            QTest::qWait(300); // StyledRect animates color for 220 ms.
            const auto rest = button->property("color");
            QTest::mouseMove(&window, button->mapToScene(button->boundingRect().center()).toPoint());
            QTRY_VERIFY(button->property("color") != rest);
            if (!hover.isValid()) {
                QTest::qWait(300);
                hover = button->property("color");
            }
            QTRY_COMPARE(button->property("color"), hover);
        }
        view->setParentItem(nullptr);
    }

    void brightnessControls() {
        ControlsCore core;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "ControlCenterView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto card = engine.rootObjects().first()->findChild<QQuickItem *>("brightnessCard");
        QVERIFY(card && !card->isVisible());
        core.displaySupported = true;
        emit core.stateChanged();
        QVERIFY(card->isVisible());
        auto icon = card->findChild<QQuickItem *>("brightnessIcon");
        QVERIFY(icon);
        for (int percent : {10, 33, 34, 51, 66, 67, 100}) {
            QVERIFY(icon->setProperty("percent", percent));
            QCOMPARE(icon->property("level").toInt(), percent <= 33 ? 0 : percent <= 66 ? 1 : 2);
        }
    }

    void quickControlsCustomization() {
        ControlsCore core;
        core.config = {{"quick_controls_order", QVariantList{"wifi", "bluetooth", "hotspot", "power_mode", "dnd", "theme"}},
                       {"quick_controls_hidden", QVariantList{}}};
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.loadFromModule("CelestiaUI", "ControlCenterView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);
        QQuickWindow window;
        window.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
        window.resize(354, 450);
        view->setParentItem(window.contentItem());
        view->setSize(window.size());
        view->setProperty("expandedPanel", "quick_edit");
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        auto editor = view->findChild<QQuickItem *>("quickControlEditor");
        QVERIFY(editor);
        QTRY_VERIFY(editor->height() > 270);
        const auto first = editor->mapToScene({24, 20}).toPoint();
        QSignalSpy saves(&core, &IpcClient::presentationConfigChanged);
        QTest::mousePress(&window, Qt::LeftButton, {}, first + QPoint(0, 225));
        QTest::mouseMove(&window, first);
        QCOMPARE(editor->property("dropIndex").toInt(), 0);
        QCOMPARE(saves.count(), 0);
        QTest::mouseRelease(&window, Qt::LeftButton, {}, first);
        QCOMPARE(saves.count(), 1);
        QCOMPARE(view->property("quickControlOrder").toList().first().toString(), QString("theme"));
        QTest::mousePress(&window, Qt::LeftButton, {}, first);
        QTest::mouseMove(&window, first - QPoint(0, 40));
        QTest::mouseRelease(&window, Qt::LeftButton, {}, first - QPoint(0, 40));
        QCOMPARE(saves.count(), 1);
        QTest::mouseClick(&window, Qt::LeftButton, {}, first + QPoint(215, 0));
        QCOMPARE(view->property("quickControlOrder").toList().at(1).toString(), QString("theme"));
        QVERIFY(QMetaObject::invokeMethod(view, "toggleQuickControl", Q_ARG(QVariant, QVariant("bluetooth"))));
        QCOMPARE(view->property("hiddenQuickControls").toList(), QVariantList{QString("bluetooth")});
        QVERIFY(QMetaObject::invokeMethod(view, "toggleQuickControl", Q_ARG(QVariant, QVariant("bluetooth"))));
        QVERIFY(view->property("hiddenQuickControls").toList().isEmpty());

        core.config["quick_controls_order"] = QVariantList{"wifi", "wifi", "invalid"};
        core.config["quick_controls_hidden"] = QVariantList{"wifi", "wifi", "invalid"};
        emit core.presentationConfigChanged();
        QCOMPARE(view->property("quickControlOrder").toList().size(), 8);
        QCOMPARE(view->property("hiddenQuickControls").toList(), QVariantList{QString("wifi")});
        core.config["quick_controls_hidden"] = view->property("quickControlOrder").toList();
        emit core.presentationConfigChanged();
        QVERIFY(view->property("visibleQuickControls").toList().isEmpty());
        QCOMPARE(editor->property("count").toInt(), 8);
        QVERIFY(QMetaObject::invokeMethod(view, "resetQuickControls"));
        QCOMPARE(view->property("quickControlOrder").toList(), QVariantList({"wifi", "bluetooth", "hotspot", "power_mode", "dnd", "theme", "night_light", "magnifier"}));
        QVERIFY(view->property("hiddenQuickControls").toList().isEmpty());
        view->setProperty("expandedPanel", "");
        QSignalSpy rendered(&window, &QQuickWindow::frameSwapped);
        window.update();
        QVERIFY(rendered.wait());
        auto wifi = view->findChild<QQuickItem *>("wifiTile");
        auto bt = view->findChild<QQuickItem *>("bluetoothTile");
        auto theme = view->findChild<QQuickItem *>("themeTile");
        QVERIFY(wifi && bt && theme);
        QTRY_VERIFY(bt->x() > wifi->x() && theme->y() > wifi->y());
        auto tiles = view->findChild<QQuickItem *>("quickTiles");
        QVERIFY(tiles);
        QTRY_VERIFY(tiles->height() >= 44 && tiles->property("contentHeight").toReal() > tiles->height());
        for (const auto &id : {"hotspotTile", "night_lightTile", "magnifierTile"}) {
            auto tile = view->findChild<QQuickItem *>(id);
            QVERIFY(tile);
            if (tile->y() > tiles->height() - tile->height())
                tiles->setProperty("contentY", tiles->property("contentHeight").toReal() - tiles->height());
            const auto point = tile->mapToScene({20, 18}).toPoint();
            QTest::mouseClick(&window, Qt::LeftButton, {}, point);
            QVERIFY(core.bluetoothUri.isEmpty());
            if (tile->objectName() == "hotspotTile") {
                QCOMPARE(core.hotspotClicks, 1);
                QTest::mousePress(&window, Qt::LeftButton, {}, point);
                QTRY_COMPARE(core.bluetoothUri, QString("ms-settings:network-mobilehotspot"));
                QTest::mouseRelease(&window, Qt::LeftButton, {}, point);
                QCOMPARE(core.hotspotClicks, 1);
                core.bluetoothUri.clear();
                QTest::mouseClick(&window, Qt::LeftButton, {}, point);
                QCOMPARE(core.hotspotClicks, 2);
            } else if (tile->objectName() == "night_lightTile") {
                QCOMPARE(core.nightLightClicks, 1);
                QCOMPARE(core.magnifierClicks, 0);
                QCOMPARE(tile->property("checked"), QVariant(false));
                for (bool active : {true, false}) {
                    core.nightLightState = active;
                    emit core.stateChanged();
                    QCOMPARE(tile->property("checked"), QVariant(active));
                }
            }
        }
        QCOMPARE(core.hotspotClicks, 2);
        QCOMPARE(core.nightLightClicks, 1);
        QCOMPARE(core.magnifierClicks, 1);
        QVERIFY(QMetaObject::invokeMethod(view, "moveQuickControl", Q_ARG(QVariant, QVariant("theme")), Q_ARG(QVariant, QVariant("wifi"))));
        QTRY_VERIFY(theme->x() < wifi->x() && theme->y() < bt->y());
        QVERIFY(QMetaObject::invokeMethod(view, "toggleQuickControl", Q_ARG(QVariant, QVariant("theme"))));
        QTRY_VERIFY(!theme->isVisible() && wifi->x() < bt->x());
        view->setParentItem(nullptr);
    }

    void taskbarPeekKeepsWindowOrderAndSelection() {
        PeekCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TaskbarPeekWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto peek = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(peek);
        engine.globalObject().setProperty("peek", engine.newQObject(peek));
        auto item = [](int hwnd, bool active = false, const QString &group = QStringLiteral("editor")) {
            return QVariantMap{{"hwnd", hwnd}, {"pid", 11}, {"process_created", "fixture-created"},
                {"exe_path", "C:/fixture/" + group + ".exe"}, {"exe_name", group}, {"group_key", group},
                {"title", QString::number(hwnd)}, {"active", active}};
        };
        auto show = [&](const QVariantList &items) {
            engine.globalObject().setProperty("rows", engine.toScriptValue(items));
            return !engine.evaluate("peek.showForGroup(JSON.stringify(rows), 260)").isError();
        };
        auto order = [&] { return engine.evaluate("peek.groupWindows.map(w => w.hwnd).join(',')").toString(); };
        const QVariantList editor{item(101, true), item(102), item(103)};
        QVERIFY(show(editor));
        QCOMPARE(peek->property("targetHwnd").toULongLong(), 101ULL);
        QVERIFY(engine.evaluate("peek.moveWindow(0, 2)").toBool());
        QCOMPARE(order(), QStringLiteral("102,103,101"));
        QCOMPARE(peek->property("selectedIndex").toInt(), 2);
        QCOMPARE(peek->property("targetHwnd").toULongLong(), 101ULL);
        for (const auto expression : {"peek.moveWindow(-1, 0)", "peek.moveWindow(0, 3)", "peek.moveWindow(1, 1)"})
            QVERIFY(!engine.evaluate(expression).toBool());
        QCOMPARE(order(), QStringLiteral("102,103,101"));
        QVERIFY(!engine.evaluate("peek.hideNow()").isError());
        QVERIFY(show(editor));
        QCOMPARE(order(), QStringLiteral("102,103,101"));
        QCOMPARE(peek->property("selectedIndex").toInt(), 2);
        QVERIFY(show({item(201, true, "browser"), item(202, false, "browser")}));
        QVERIFY(engine.evaluate("peek.moveWindow(1, 0)").toBool());
        QCOMPARE(order(), QStringLiteral("202,201"));
        QVERIFY(show(editor));
        QCOMPARE(order(), QStringLiteral("102,103,101"));
        QVERIFY(show({item(104), item(101, true), item(102)}));
        QCOMPARE(order(), QStringLiteral("102,101,104"));
        QCOMPARE(peek->property("targetHwnd").toULongLong(), 101ULL);
        QVERIFY(show({item(201, true, "browser"), item(202, false, "browser")}));
        QCOMPARE(order(), QStringLiteral("202,201"));
        auto reused = item(102);
        reused.insert("pid", 22);
        reused.insert("process_created", "new-process-created");
        QVERIFY(show({reused, item(104), item(101, true)}));
        QCOMPARE(order(), QStringLiteral("101,102,104"));
        core.windows = {reused, item(104), item(101, true), item(201, true, "browser"), item(202, false, "browser")};
        emit core.runningWindowsChanged();
        QCOMPARE(engine.evaluate("peek.windowOrder.length").toInt(), 3);
        QCOMPARE(engine.evaluate("peek.windowOrder.map(key => JSON.parse(key)[0]).join(',')").toString(), QStringLiteral("101,202,201"));
        QVERIFY(show({reused, item(104), item(101, true)}));
        QCOMPARE(order(), QStringLiteral("101,102,104"));
        core.windows.clear();
        emit core.runningWindowsChanged();
        QCOMPARE(engine.evaluate("peek.windowOrder.length").toInt(), 0);
        QVERIFY(core.activated.isEmpty() && core.closed.isEmpty());
        QVERIFY(!engine.evaluate("peek.hideNow()").isError());
    }

    void taskbarPeekDragsKeepClickAndCloseActionsSeparate() {
        PeekCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TaskbarPeekWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto peek = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(peek);
        engine.globalObject().setProperty("peek", engine.newQObject(peek));
        const QString show = QStringLiteral(R"(peek.showForGroup(JSON.stringify([
            {hwnd:101,pid:11,process_created:'fixture-created',exe_path:'C:/fixture/editor.exe',exe_name:'editor',group_key:'editor',title:'First',active:true},
            {hwnd:102,pid:11,process_created:'fixture-created',exe_path:'C:/fixture/editor.exe',exe_name:'editor',group_key:'editor',title:'Second'},
            {hwnd:103,pid:11,process_created:'fixture-created',exe_path:'C:/fixture/editor.exe',exe_name:'editor',group_key:'editor',title:'Third'}]),260))");
        QVERIFY(!engine.evaluate(show).isError());
        QVERIFY(QTest::qWaitForWindowExposed(peek));
        auto list = peek->findChild<QQuickItem *>("taskbarPeekWindowList");
        QVERIFY(list);
        auto point = [&](int index) { return list->mapToScene({65.0, qreal(12 + index * 28)}).toPoint(); };
        auto visualItem = [&](const QString &name) -> QQuickItem * {
            QList<QQuickItem *> pending{peek->contentItem()};
            while (!pending.isEmpty()) {
                auto candidate = pending.takeLast();
                if (candidate->objectName() == name) return candidate;
                pending.append(candidate->childItems());
            }
            return nullptr;
        };
        auto order = [&] { return engine.evaluate("peek.groupWindows.map(w => w.hwnd).join(',')").toString(); };
        auto drag = [&](const QPoint &from, const QPoint &to) {
            QTest::mousePress(peek, Qt::LeftButton, {}, from);
            QTest::mouseMove(peek, to);
            QTest::mouseRelease(peek, Qt::LeftButton, {}, to);
        };
        drag(point(0), point(2));
        QTRY_COMPARE(order(), QStringLiteral("102,103,101"));
        QVERIFY(core.activated.isEmpty());
        QVERIFY(peek->property("shown").toBool());
        drag(point(2), point(0));
        QTRY_COMPARE(order(), QStringLiteral("101,102,103"));
        QVERIFY(core.activated.isEmpty());
        QQuickItem *firstRow = nullptr;
        QTRY_VERIFY((firstRow = visualItem("taskbarPeekWindowRow_0")) != nullptr);
        firstRow->forceActiveFocus();
        QTest::keyClick(peek, Qt::Key_Down, Qt::AltModifier);
        QTRY_COMPARE(order(), QStringLiteral("102,101,103"));
        QTRY_VERIFY(peek->activeFocusItem() && peek->activeFocusItem()->objectName() == "taskbarPeekWindowRow_1");
        QTest::keyClick(peek, Qt::Key_Up, Qt::AltModifier);
        QTRY_COMPARE(order(), QStringLiteral("101,102,103"));
        QTRY_VERIFY(peek->activeFocusItem() && peek->activeFocusItem()->objectName() == "taskbarPeekWindowRow_0");
        QVERIFY(core.activated.isEmpty());
        drag(point(0), point(0) - QPoint(100, 0));
        QCOMPARE(order(), QStringLiteral("101,102,103"));
        QVERIFY(core.activated.isEmpty());
        QCOMPARE(list->property("pressedIndex").toInt(), -1);
        QCOMPARE(list->property("dropIndex").toInt(), -1);
        QVERIFY(!list->property("reordering").toBool());

        QTest::mousePress(peek, Qt::LeftButton, {}, point(0));
        QTest::mouseMove(peek, point(2));
        QVERIFY(list->property("reordering").toBool());
        auto mouse = peek->mouseGrabberItem();
        QVERIFY(mouse);
        mouse->ungrabMouse();
        QTest::mouseRelease(peek, Qt::LeftButton, {}, point(2));
        QCOMPARE(order(), QStringLiteral("101,102,103"));
        QVERIFY(core.activated.isEmpty());
        QVERIFY(!list->property("reordering").toBool());

        QTest::mousePress(peek, Qt::LeftButton, {}, point(1));
        QTest::mouseMove(peek, point(1) + QPoint(1, 1));
        QTest::mouseRelease(peek, Qt::LeftButton, {}, point(1) + QPoint(1, 1));
        QCOMPARE(core.activated, QList<qulonglong>{102});
        QVERIFY(!peek->property("shown").toBool());
        QVERIFY(!engine.evaluate(show).isError());
        QTRY_VERIFY(peek->isExposed());
        QQuickItem *close = nullptr;
        QTRY_VERIFY((close = visualItem("taskbarPeekWindowClose_1")) != nullptr);
        QTest::mouseClick(peek, Qt::LeftButton, {}, close->mapToScene(close->boundingRect().center()).toPoint());
        QCOMPARE(core.activated.size(), 1);
        QCOMPARE(core.closed.size(), 1);
        QCOMPARE(core.closed.first().toMap(), (QVariantMap{{"hwnd", 102ULL}, {"pid", 11U},
            {"exe_path", "C:/fixture/editor.exe"}, {"process_created", "fixture-created"}}));
        QVERIFY(!peek->property("shown").toBool());
    }

    void taskbarPeekDragAutoscrollsLongGroups() {
        PeekCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TaskbarPeekWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto peek = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(peek);
        engine.globalObject().setProperty("peek", engine.newQObject(peek));
        QVERIFY(!engine.evaluate(R"(peek.showForGroup(JSON.stringify(Array.from({length:8}, (_,i) =>
            ({hwnd:101+i,pid:11,process_created:'fixture-created',exe_path:'C:/fixture/editor.exe',exe_name:'editor',group_key:'editor',title:String(i)}))),260))").isError());
        QVERIFY(QTest::qWaitForWindowExposed(peek));
        auto list = peek->findChild<QQuickItem *>("taskbarPeekWindowList");
        QVERIFY(list);
        QTRY_VERIFY(list->property("contentHeight").toReal() > list->height());
        const auto top = list->mapToScene({65, 12}).toPoint();
        const auto bottom = list->mapToScene({65, list->height() - 3}).toPoint();
        QTest::mousePress(peek, Qt::LeftButton, {}, top);
        QTest::mouseMove(peek, bottom);
        QVERIFY(list->property("reordering").toBool());
        QTRY_VERIFY_WITH_TIMEOUT(list->property("contentY").toReal() > 40, 2000);
        QTRY_COMPARE_WITH_TIMEOUT(list->property("dropIndex").toInt(), 7, 3000);
        QTest::mouseRelease(peek, Qt::LeftButton, {}, bottom);
        QTRY_COMPARE(engine.evaluate("peek.groupWindows.map(w => w.hwnd).join(',')").toString(),
            QStringLiteral("102,103,104,105,106,107,108,101"));
        QVERIFY(core.activated.isEmpty());
        QVERIFY(!list->property("reordering").toBool());
        QVERIFY(!engine.evaluate("peek.hideNow()").isError());
    }

    void launcherRefreshAppsKeepsBusyAndErrorFeedback() {
        LauncherRefreshCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "BottomLauncherWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto launcher = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(launcher);
        engine.globalObject().setProperty("launcher", engine.newQObject(launcher));
        QVERIFY(!engine.evaluate("launcher.barTriggerHovered=true; launcher.openLauncher(false,true)").isError());
        QVERIFY(QTest::qWaitForWindowExposed(launcher));
        QTRY_COMPARE(launcher->property("reveal").toReal(), 1.0);
        auto button = launcher->findChild<QQuickItem *>("launcherRefreshApps");
        auto status = launcher->findChild<QQuickItem *>("launcherRefreshStatus");
        QVERIFY(button && status);
        QVERIFY(button->isVisible() && button->isEnabled());
        QCOMPARE(status->property("text").toString(), QStringLiteral("Also updates Launchpad Quick Pick"));
        core.searches.clear();
        auto point = button->mapToScene(button->boundingRect().center()).toPoint();
        QTest::mouseClick(launcher, Qt::LeftButton, {}, point);
        QCOMPARE(core.refreshes, 1);
        QCOMPARE(core.searches, QStringList{QString()});
        QVERIFY(!button->isEnabled());
        QCOMPARE(button->property("label").toString(), QStringLiteral("Refreshing…"));
        QCOMPARE(status->property("text").toString(), QStringLiteral("Updating installed apps…"));
        QTest::mouseClick(launcher, Qt::LeftButton, {}, point);
        QCOMPARE(core.refreshes, 1);
        core.refreshing = false;
        core.refreshError = QStringLiteral("Unable to refresh fixture apps");
        emit core.appIndexStatusChanged();
        QVERIFY(button->isEnabled());
        QCOMPARE(status->property("text").toString(), core.refreshError);
        core.refreshError.clear();
        emit core.appIndexStatusChanged();
        button->forceActiveFocus();
        QVERIFY(button->hasActiveFocus());
        QTest::keyClick(launcher, Qt::Key_Space);
        QCOMPARE(core.refreshes, 2);
        QCOMPARE(core.searches, (QStringList{QString(), QString()}));
        core.refreshing = false;
        core.online = false;
        emit core.appIndexStatusChanged();
        emit core.connectedChanged();
        QVERIFY(!button->isEnabled());
        QTest::mouseClick(launcher, Qt::LeftButton, {}, point);
        QCOMPARE(core.refreshes, 2);
        QVERIFY(!engine.evaluate("launcher.closeLauncher()").isError());
    }

    void launchpadDrag() {
        LaunchpadCore core;
        for (int i = 0; i < 3; ++i)
            core.apps.append(QVariantMap{{"id", 1787161573439LL + i}, {"title", QString::number(i)}});
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "LaunchpadWindow");
        QVERIFY(!engine.rootObjects().isEmpty());
        auto pad = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(pad);
        auto grid = pad->findChild<QQuickItem *>("launchpadGrid");
        QVERIFY(grid);
        for (const auto mode : {"standalone", "drawer"}) {
            core.config = {{"launchpad_mode", mode}};
            emit core.presentationConfigChanged();
            pad->setProperty("open", true);
            QTRY_VERIFY(pad->isExposed() && pad->property("reveal").toReal() == 1);
            const QPoint start = grid->mapToScene({40, 40}).toPoint();
            const QPoint end = start + QPoint(2 * grid->property("cellWidth").toInt(), 0);
            auto drag = [&] {
                QTest::mousePress(pad, Qt::LeftButton, {}, start);
                QTest::mouseMove(pad, end);
                QTest::mouseRelease(pad, Qt::LeftButton, {}, end);
            };
            drag();
            QCOMPARE(core.moved, QVariantList({1787161573439LL, 1787161573440LL, 1787161573441LL}));
            core.moved.clear();
            QVERIFY(QMetaObject::invokeMethod(pad, "cycleCurrentGroupSort"));
            drag();
            QVERIFY(core.moved.isEmpty());
            QCOMPARE(core.launches, 0);
            pad->setProperty("takeoverPinned", true);
            QVERIFY(QMetaObject::invokeMethod(pad, "openFolder"));
            QVERIFY(!pad->property("open").toBool());
            QVERIFY(!pad->property("interactionHeld").toBool());
        }
        QCOMPARE(core.folders, 2);
    }

    void launchpadSort() {
        LaunchpadCore core;
        core.config = {{"launchpad_sort", QVariantMap{{"Work", "za"}}}};
        core.apps = {QVariantMap{{"title", "Beta"}, {"group", "Work"}},
                     QVariantMap{{"title", "alpha"}, {"group", "Work"}}};
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "LaunchpadWindow");
        QVERIFY(!engine.rootObjects().isEmpty());
        auto pad = engine.rootObjects().first();
        auto first = [&] {
            return pad->property("filteredApps").toList().value(0).toMap().value("title").toString();
        };
        QCOMPARE(first(), "Beta");
        QVERIFY(QMetaObject::invokeMethod(pad, "cycleCurrentGroupSort"));
        QCOMPARE(first(), "alpha");
        QCOMPARE(core.config.value("launchpad_sort").toMap().value("All").toString(), "az");
        core.apps.append(QVariantMap{{"title", "Aardvark"}, {"group", "Work"}});
        emit core.launchpadAppsChanged();
        QCOMPARE(first(), "Aardvark");
        QVERIFY(QMetaObject::invokeMethod(pad, "cycleCurrentGroupSort"));
        QCOMPARE(first(), "Beta");
        QVERIFY(QMetaObject::invokeMethod(pad, "cycleCurrentGroupSort"));
        QCOMPARE(core.config.value("launchpad_sort").toMap(), QVariantMap({{"Work", "za"}}));
        QCOMPARE(first(), "Beta");
        QVERIFY(pad->setProperty("selectedGroup", "Work"));
        QVariant mode;
        QVERIFY(QMetaObject::invokeMethod(pad, "currentGroupSort", Q_RETURN_ARG(QVariant, mode)));
        QCOMPARE(mode.toString(), "za");
    }

    void drawersReopenAfterNativeCloseWithoutStartingShell() {
        IpcClient core;
        WinSurfaceHelper surface;
        QQmlEngine engine;
        engine.addImportPath(QStringLiteral("qrc:/qt/qml"));
        engine.rootContext()->setContextProperty(QStringLiteral("Core"), &core);
        engine.rootContext()->setContextProperty(QStringLiteral("WinSurface"), &surface);
        engine.addImageProvider(QStringLiteral("appicon"), new AppIconProvider);
        const QVariantMap screen = {{"name", ""}, {"width", 1920}, {"height", 1080},
            {"virtualX", 0}, {"virtualY", 0}};
        for (const auto &file : {"TopDrawerWindow", "LeftPopoutWindow", "BottomLauncherWindow", "LaunchpadWindow"}) {
            QQmlComponent component(&engine, QUrl(QStringLiteral("qrc:/qt/qml/CelestiaUI/qml/modules/%1.qml").arg(file)));
            QVERIFY2(component.isReady(), qPrintable(component.errorString()));
            std::unique_ptr<QObject> object(component.createWithInitialProperties({{"targetScreen", screen}}));
            QVERIFY2(object, qPrintable(component.errorString()));
            auto *window = qobject_cast<QWindow *>(object.get());
            QVERIFY(window);
            // Keep all native surfaces offscreen; no shell, pipe client, focus or appbar is started.
            window->setProperty("componentReady", false);
            const bool dashboard = QByteArray(file) == "TopDrawerWindow";
            const bool popout = QByteArray(file) == "LeftPopoutWindow";
            if (popout) QVERIFY(window->setProperty("section", "controls"));
            const char *state = dashboard || popout ? "expanded" : "open";
            for (int cycle = 0; cycle < 3; ++cycle) {
                QVERIFY2(window->setProperty(state, true), file);
                QTRY_VERIFY(window->isVisible());
                QTest::qWait(350);
                QVERIFY(!window->close());
                QVERIFY2(!window->property(state).toBool(), file);
                if (dashboard) {
                    const auto closing = [&] {
                        const auto height = window->property("visualHeight").toReal();
                        return height > window->property("collapsedHeight").toReal()
                            && height < window->property("expandedHeight").toReal();
                    };
                    QTRY_VERIFY(closing());
                    QVERIFY(window->property("surfaceOpen").toBool());
                }
                QTest::qWait(350);
            }
            if (popout) {
                QSignalSpy visibility(window, &QWindow::visibleChanged);
                const auto invoke = [&](const QString &section) {
                    return QMetaObject::invokeMethod(window, "openOrToggle", Q_ARG(QVariant, section),
                        Q_ARG(QVariant, 360), Q_ARG(QVariant, QVariant()));
                };
                const auto reveal = [&] { return window->property("reveal").toDouble(); };
                const auto partial = [&] { return reveal() > 0 && reveal() < 1; };
                QVERIFY(invoke("bar_menu"));
                QTRY_VERIFY(partial());
                QTRY_COMPARE(reveal(), 1.0);
                QCOMPARE(window->property("section").toString(), "bar_menu");
                visibility.clear();
                QVERIFY(invoke("clock"));
                QTRY_VERIFY(partial() && window->property("section").toString() == "bar_menu");
                QVERIFY(invoke("traffic"));
                QTRY_VERIFY(partial() && window->property("section").toString() == "traffic");
                QTRY_COMPARE(reveal(), 1.0);
                QVERIFY(visibility.isEmpty());
                QVERIFY(invoke("bar_menu"));
                QVERIFY(!window->close());
                QTRY_VERIFY(!window->isVisible());
                QCOMPARE(window->property("section").toString(), "traffic");
                QSignalSpy settings(window, SIGNAL(openSettingsWindowRequested(int)));
                QVERIFY(window->setProperty("section", "traffic"));
                QVERIFY(window->setProperty("expanded", true));
                QTRY_VERIFY(window->findChild<QQuickItem *>("trafficInternetUsage"));
                auto button = window->findChild<QQuickItem *>("trafficInternetUsage");
                QTRY_COMPARE(button->width(), 96.0);
                QVERIFY(button->x() > 0);
                QVERIFY(button->x() + button->width() < button->parentItem()->width());
                QVERIFY(QMetaObject::invokeMethod(button, "clicked"));
                QCOMPARE(settings.size(), 1);
                QCOMPARE(settings.first().first().toInt(), 12);
                QVERIFY(!window->property("expanded").toBool());
            }
        }
    }

    void desktopWidgetIsPositionedAndConfiguredBeforeFirstShow() {
        class ShowProbe : public QObject {
        public:
            QList<QPoint> positions;
            QList<bool> desktopStyles;
            bool eventFilter(QObject *object, QEvent *event) override {
                if (event->type() == QEvent::Show) {
                    auto *window = static_cast<QWindow *>(object);
                    positions.append(window->position());
                    desktopStyles.append(window->property("_celestiaDesktopWidget").toBool());
                }
                return false;
            }
        };

        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        auto *screen = QGuiApplication::primaryScreen();
        QVERIFY(screen);
        QQmlComponent component(&engine, QUrl(
            QStringLiteral("qrc:/qt/qml/CelestiaUI/qml/modules/DesktopWidgetWindow.qml")));
        QVERIFY2(component.isReady(), qPrintable(component.errorString()));
        const QPoint position(160, 245);
        for (const auto &[id, startFullscreen] : {std::pair{"builtin:system", false},
                                                   std::pair{"builtin:system", true},
                                                   std::pair{"builtin:clock", false}}) {
            core.fullscreen = startFullscreen;
            ShowProbe probe;
            std::unique_ptr<QObject> object(component.beginCreate(engine.rootContext()));
            QVERIFY2(object, qPrintable(component.errorString()));
            auto *window = qobject_cast<QQuickWindow *>(object.get());
            QVERIFY(window);
            window->installEventFilter(&probe);
            component.setInitialProperties(window, {
                {"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
                {"widgetId", id}, {"isEnabled", true},
                {"metaX", position.x()}, {"metaY", position.y()},
            });
            component.completeCreate();
            if (startFullscreen) {
                QCoreApplication::processEvents();
                QVERIFY(!window->isVisible());
                QVERIFY(probe.positions.isEmpty());
                core.fullscreen = false;
                emit core.fullscreenChanged();
            }
            QTRY_VERIFY(window->isVisible());
            QPoint expected = position;
            if (QLatin1StringView(id) == QLatin1StringView("builtin:clock")) {
                const QSize size = screen->size();
                const int left = std::max(64, std::clamp(core.barWidth(), 40, 72) + 24);
                const int top = std::max(24, core.borderThickness() + 20);
                expected = QPoint(
                    std::clamp(qRound(size.width() * core.smartClockXNorm() - window->width() / 2.0),
                               left, std::max(left, size.width() - window->width() - 28)),
                    std::clamp(qRound(size.height() * core.smartClockYNorm() - window->height() / 2.0),
                               top, std::max(top, size.height() - window->height() - 42)));
            }
            QCOMPARE(probe.positions, QList<QPoint>{screen->geometry().topLeft() + expected});
            QCOMPARE(probe.desktopStyles, QList<bool>{true});
        }
    }

    void settingsTabsLoadOnVisitAndRetainDraftPages() {
        ControlsCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "SettingsView");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = engine.rootObjects().first();
        auto tab0 = view->findChild<QObject *>("settingsTab0Loader");
        auto tab3 = view->findChild<QObject *>("settingsTab3Loader");
        auto tab4 = view->findChild<QObject *>("settingsTab4Loader");
        auto cheatSheet = view->findChild<QObject *>("settingsCheatSheetLoader");
        auto internetUsage = view->findChild<QObject *>("settingsInternetUsageLoader");
        QVERIFY(tab0);
        QVERIFY(tab3);
        QVERIFY(tab4);
        QVERIFY(cheatSheet);
        QVERIFY(internetUsage);
        QVERIFY(!internetUsage->property("item").value<QObject *>());
        QTRY_VERIFY(tab0->property("item").value<QObject *>());
        QVERIFY(!tab4->property("item").value<QObject *>());
        const auto firstTabPage = tab0->property("item").value<QObject *>();

        QVERIFY(view->setProperty("currentTab", 4));
        QTRY_VERIFY(tab4->property("item").value<QObject *>());
        const auto cryptoPage = tab4->property("item").value<QObject *>();
        auto coinInput = cryptoPage->findChild<QObject *>("settingsCoinInput");
        QVERIFY(coinInput);
        QVERIFY(coinInput->setProperty("text", "  solana  "));
        QVERIFY(view->setProperty("currentTab", 1));
        QVERIFY(!tab0->property("visible").toBool());
        QVERIFY(!tab4->property("visible").toBool());
        QCOMPARE(tab0->property("item").value<QObject *>(), firstTabPage);
        QCOMPARE(tab4->property("item").value<QObject *>(), cryptoPage);
        QVERIFY(view->setProperty("currentTab", 4));
        QCOMPARE(coinInput->property("text").toString(), "  solana  ");
        QVERIFY(QMetaObject::invokeMethod(coinInput, "accepted"));
        QCOMPARE(core.addedCoin, "solana");
        QCOMPARE(coinInput->property("text").toString(), "");

        QVERIFY(view->setProperty("manualLyricsPathDraft", "draft.lrc"));
        QVERIFY(view->setProperty("currentTab", 3));
        QVERIFY(tab3->property("item").value<QObject *>());
        QVERIFY(view->setProperty("currentTab", 4));
        QVERIFY(!tab3->property("item").value<QObject *>());
        QCOMPARE(view->property("manualLyricsPathDraft").toString(), "draft.lrc");

        for (int tab = 0; tab <= 11; ++tab) {
            QVERIFY(view->setProperty("currentTab", tab));
            QTRY_VERIFY(view->property("activeScrollTarget").value<QObject *>());
        }
        QVERIFY(cheatSheet->property("item").value<QObject *>());
        const auto cheatSheetItem = qobject_cast<QQuickItem *>(
            cheatSheet->property("item").value<QObject *>());
        QVERIFY(cheatSheetItem);
        const auto showsText = [cheatSheetItem](const QString &text) {
            QList<QQuickItem *> pending{cheatSheetItem};
            while (!pending.isEmpty()) {
                const auto item = pending.takeLast();
                if (item->property("text").toString() == text) return true;
                pending.append(item->childItems());
            }
            return false;
        };
        QVERIFY(showsText("Win+Ctrl+D"));
        QVERIFY(showsText("Create a new virtual desktop"));
        QVERIFY(showsText("Win+D"));
        QVERIFY(showsText("Show or hide the desktop"));
        QVERIFY(view->setProperty("currentTab", 12));
        QTRY_VERIFY(internetUsage->property("item").value<QObject *>());
        QCOMPARE(view->property("activeScrollTarget"), internetUsage->property("item"));
        QVERIFY(!cheatSheet->property("item").value<QObject *>());
        QVERIFY(view->setProperty("currentTab", 1));
        QTRY_VERIFY(!internetUsage->property("item").value<QObject *>());
    }

    void numericColumns() {
        IpcClient core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "SettingsView");
        QVERIFY(!engine.rootObjects().isEmpty());
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);
        QQuickWindow window;
        window.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint);
        window.setGeometry(80, 80, 650, 520);
        view->setParentItem(window.contentItem());
        view->setSize(window.size());
        view->setProperty("embeddedInWindow", true);
        window.show();
        QVERIFY2(QTest::qWaitForWindowExposed(&window), qPrintable(window.screen()->name()));
        int total = 0;
        for (int page : {0, 3, 5, 7}) {
            view->setProperty("currentTab", page);
            QVERIFY(!window.grabWindow().isNull());
            QMap<int, qreal> columns;
            for (auto row : view->findChildren<QQuickItem *>()) {
                if (!row->isVisible() || !row->property("widestValue").isValid()) continue;
                ++total;
                const auto cells = row->childItems();
                QVERIFY(cells.size() >= 4);
                auto value = cells.at(1);
                auto minus = cells.at(2);
                auto plus = cells.at(3);
                const int column = qRound(row->x());
                if (!columns.contains(column)) columns.insert(column, minus->x());
                QCOMPARE(minus->x(), columns[column]);
                QCOMPARE(plus->x() - minus->x(), minus->width() + row->property("spacing").toReal());
                QCOMPARE(value->y() + value->baselineOffset(), cells[0]->y() + cells[0]->baselineOffset());
                QVERIFY(qAbs(value->y() + value->height()/2 - minus->y() - minus->height()/2) <= 1);
                QVERIFY(row->setProperty("valueText", row->property("widestValue")));
                QVERIFY(!window.grabWindow().isNull());
                QCOMPARE(minus->x(), columns[column]);
                QVERIFY(value->width() >= value->implicitWidth());
                QVERIFY(plus->mapToItem(view, QPointF(plus->width(), 0)).x() <= view->width());
            }
            QCOMPARE(columns.size(), page == 7 ? 1 : 2);
            if (page == 3) {
                const auto rows = view->findChildren<QQuickItem *>();
                auto transition = std::find_if(rows.begin(), rows.end(), [](QQuickItem *row) {
                    return row->property("label").toString() == "Transition";
                });
                QVERIFY(transition != rows.end());
                auto grid = (*transition)->parentItem();
                QVERIFY((*transition)->setProperty("label", QString(65, 'W')));
                QTRY_COMPARE(grid->property("columns").toInt(), 1);
                QTRY_VERIFY((*transition)->childItems()[0]->property("lineCount").toInt() > 1);
                QVERIFY((*transition)->width() <= grid->parentItem()->width());
                QVERIFY((*transition)->setProperty("label", "Transition"));
                QTRY_COMPARE(grid->property("columns").toInt(), 2);
            }
        }
        QCOMPARE(total, 16);
        view->setParentItem(nullptr);
    }

    void settingsWindowResourceLifecycle() {
        ControlsCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "SettingsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window);
        QSignalSpy invalidated(window, &QQuickWindow::sceneGraphInvalidated);
        auto memory = [](const char *stage) {
            PROCESS_MEMORY_COUNTERS_EX counters{};
            counters.cb = sizeof(counters);
            DWORD handles = 0;
            QVERIFY(GetProcessMemoryInfo(GetCurrentProcess(), reinterpret_cast<PROCESS_MEMORY_COUNTERS *>(&counters), sizeof(counters)));
            QVERIFY(GetProcessHandleCount(GetCurrentProcess(), &handles));
            qInfo() << stage << "working/private MiB" << counters.WorkingSetSize / 1048576.0
                    << counters.PrivateUsage / 1048576.0 << "handles" << handles;
        };
        memory("before Settings");
        QCOMPARE(window->height(), 730);
        for (int cycle = 0; cycle < 3; ++cycle) {
            QVERIFY(QMetaObject::invokeMethod(window, "openWindow", Q_ARG(QVariant, 1)));
            QVERIFY(QTest::qWaitForWindowExposed(window));
            auto *footer = window->findChild<QQuickItem *>("settingsSidebarFooter");
            QVERIFY(footer);
            if (window->height() >= 620) {
                QVERIFY(footer->isVisible());
                QVERIFY(footer->mapToScene({0, footer->height()}).y() <= window->height() - 10);
            }
            for (int tab = 0; tab <= 12; ++tab) {
                QVERIFY(window->setProperty("activeTab", tab));
                QVERIFY(!window->grabWindow().isNull());
            }
            memory("all Settings tabs visited");
            QVERIFY(QMetaObject::invokeMethod(window, "closeWindow"));
            QVERIFY(!window->isVisible());
            QTest::qWait(1800);
            memory("Settings closed");
            QTRY_VERIFY(!window->isSceneGraphInitialized());
            QVERIFY(!window->isPersistentSceneGraph());
            QVERIFY(!window->isPersistentGraphics());
            QVERIFY(invalidated.count() >= cycle + 1);
        }
    }

    void x1MediaEditorStagesAndAppliesChanges() {
        ControlsCore core;
        core.config = {{"x1_media_source", ""}, {"x1_media_zoom", 1.0}, {"x1_media_x", 0.0}, {"x1_media_y", 0.0}};
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        QImage image(1024, 512, QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::red);
        const QString imagePath = temp.filePath("x1-test.png");
        QVERIFY(image.save(imagePath));
        const QString imageUrl = QUrl::fromLocalFile(imagePath).toString();

        WinSurfaceHelper surface;
        QCOMPARE(surface.x1MediaSize(imageUrl), QSize(512, 256));
        QVERIFY(surface.x1MediaSize("https://example.invalid/x1.gif").isEmpty());
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "X1MediaEditor");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto view = qobject_cast<QQuickItem *>(engine.rootObjects().first());
        QVERIFY(view);

        QQuickWindow window;
        window.setFlags(Qt::Tool | Qt::FramelessWindowHint);
        window.resize(640, 680);
        view->setParentItem(window.contentItem());
        view->setSize(window.size());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        QSignalSpy saves(&core, &IpcClient::presentationConfigChanged);

        QVERIFY(QMetaObject::invokeMethod(view, "beginEdit"));
        auto cropPreview = view->findChild<QQuickItem *>("cropPreview");
        auto barPreview = view->findChild<QQuickItem *>("x1BarPreview");
        QVERIFY(cropPreview && barPreview);
        QTRY_COMPARE(barPreview->width(), view->property("pillSize").toReal());
        QCOMPARE(barPreview->height(), barPreview->width());
        QVERIFY(view->setProperty("draftSource", imageUrl));
        QVERIFY(view->setProperty("draftZoom", 2.25));
        QVERIFY(view->setProperty("draftX", -0.5));
        QVERIFY(QMetaObject::invokeMethod(view, "cancelEdit"));
        QCOMPARE(saves.count(), 0);
        QCOMPARE(core.config.value("x1_media_source").toString(), QString());

        QVERIFY(QMetaObject::invokeMethod(view, "beginEdit"));
        QCOMPARE(view->property("draftZoom").toDouble(), 1.0);
        QVERIFY(view->property("draftSource").toString().isEmpty());
        QFile gif(temp.filePath("animated.gif"));
        QVERIFY(gif.open(QIODevice::WriteOnly));
        const auto frames = QByteArray::fromHex(
            "47494638396101000100800000ff00000000ff21ff0b4e45545343415045322e300301000000"
            "21f904000f0000002c0000000001000100000202440100"
            "21f904000f0000002c00000000010001000002024c01003b");
        QCOMPARE(gif.write(frames), frames.size());
        gif.close();
        QVERIFY(view->setProperty("draftSource", QUrl::fromLocalFile(gif.fileName()).toString()));
        QTRY_COMPARE(cropPreview->property("imageStatus").toInt(), 1);
        auto animation = cropPreview->property("loadedImage").value<QObject *>();
        QVERIFY(animation);
        QTRY_COMPARE(animation->property("frameCount").toInt(), 2);
        const auto firstFrame = animation->property("currentFrame");
        QTRY_VERIFY(animation->property("currentFrame") != firstFrame);
        QVERIFY(view->setProperty("draftSource", imageUrl));
        QVERIFY(view->setProperty("draftZoom", 2.25));
        QVERIFY(view->setProperty("draftX", -0.5));
        QVERIFY(view->setProperty("draftY", 0.75));
        QTRY_COMPARE(cropPreview->property("imageStatus").toInt(), 1);
        QTRY_VERIFY(cropPreview->property("imageOverflowX").toReal() > cropPreview->property("imageOverflowY").toReal());
        QVERIFY(QMetaObject::invokeMethod(view, "applyEdit"));
        QCOMPARE(saves.count(), 1);
        QCOMPARE(core.config.value("x1_media_source").toString(), imageUrl);
        QCOMPARE(core.config.value("x1_media_zoom").toDouble(), 2.25);
        QCOMPARE(core.config.value("x1_media_x").toDouble(), -0.5);
        QCOMPARE(core.config.value("x1_media_y").toDouble(), 0.75);

        auto fallback = cropPreview->findChild<QQuickItem *>("x1Fallback");
        QVERIFY(fallback);
        QVERIFY(QMetaObject::invokeMethod(view, "beginEdit"));
        QVERIFY(view->setProperty("draftSource", QUrl::fromLocalFile(temp.filePath("missing.png")).toString()));
        QTRY_COMPARE(cropPreview->property("imageStatus").toInt(), 3);
        QTRY_VERIFY(fallback->isVisible());
        QVERIFY(QMetaObject::invokeMethod(view, "applyEdit"));
        QCOMPARE(saves.count(), 1);
        QCOMPARE(core.config.value("x1_media_source").toString(), imageUrl);
        QVERIFY(QMetaObject::invokeMethod(view, "cancelEdit"));
        view->setParentItem(nullptr);
    }

    void frameLifecycle() {
        WinSurfaceHelper surface;
        QWindow frame, drawer, blocker;
        for (auto window : {&frame, &drawer, &blocker}) {
            window->setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint);
            window->setGeometry(30, 30, 120, 90);
            window->show();
        }
        surface.configureShellWindow(&frame, true, true);
        surface.registerShellLayer(&frame, {}, "frame");
        surface.registerShellLayer(&drawer, {}, "drawer");
        QTRY_VERIFY(frame.isExposed());
        auto hwnd = [](QWindow &w) { return reinterpret_cast<HWND>(w.winId()); };
        auto stacked = [&] {
            HWND above = GetWindow(hwnd(frame), GW_HWNDPREV);
            while (above && !IsWindowVisible(above)) above = GetWindow(above, GW_HWNDPREV);
            return above == hwnd(drawer);
        };
        QTRY_VERIFY(stacked());
        QVERIFY(SetWindowPos(hwnd(blocker), hwnd(drawer), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE));
        QTRY_VERIFY(stacked());
        for (int state : {SW_HIDE, SW_SHOWMINNOACTIVE}) {
            ShowWindow(hwnd(frame), state);
            QTRY_VERIFY(IsWindowVisible(hwnd(frame)) && !IsIconic(hwnd(frame)) && stacked());
            ShowWindow(hwnd(drawer), state);
            QTRY_VERIFY(IsWindowVisible(hwnd(drawer)) && !IsIconic(hwnd(drawer)) && stacked());
        }
        drawer.hide();
        surface.focusShellWindow(&drawer);
        QCoreApplication::processEvents();
        QVERIFY(!IsWindowVisible(hwnd(drawer)));
        drawer.show();
        ShowWindow(hwnd(drawer), SW_HIDE);
        drawer.hide();
        QCoreApplication::processEvents();
        QVERIFY(!IsWindowVisible(hwnd(drawer)));
        drawer.show();
        frame.hide();
        surface.enforceZOrder();
        QVERIFY(!IsWindowVisible(hwnd(frame)));
        frame.destroy();
        QCOMPARE(surface.registeredHwnds().size(), 1);
        QVERIFY(!frame.handle());
        QSignalSpy created(&surface, &WinSurfaceHelper::shellSurfaceCreated);
        frame.create();
        frame.destroy();
        frame.show();
        QTRY_COMPARE(created.count(), 1);
        QTRY_VERIFY(stacked());
        QVERIFY(surface.registeredHwnds().contains(QVariant::fromValue<qulonglong>(frame.winId())));
        constexpr LONG_PTR expected = WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED;
        QTRY_COMPARE(GetWindowLongPtrW(hwnd(frame), GWL_EXSTYLE) & expected, expected);
    }

    void previewDodgesNotificationAndDrawerStillOpens() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        QVERIFY(!engine.evaluate("r.topRightNotif.enqueueTestNotification()").isError());
        auto *notif = qobject_cast<QQuickWindow *>(root->property("topRightNotif").value<QObject *>());
        QVERIFY(notif);
        QTRY_VERIFY(notif->isVisible() && notif->property("revealProgress").toReal() == 1);
        // No foreign HWND: the preview obstacle alone exercises the real Main bindings.
        QVERIFY(!engine.evaluate(R"(
            r.taskbarPeek.x = r.topRightNotif.x;
            r.taskbarPeek.y = r.topRightNotif.y;
            r.taskbarPeek.shown = true;
        )").isError());
        QTRY_VERIFY(engine.evaluate(R"((function() {
            const a = r.previewRect[0], n = r.notificationRect[0];
            return a && n && (a.x + a.width <= n.x || n.x + n.width <= a.x ||
                a.y + a.height <= n.y || n.y + n.height <= a.y);
        })())").toBool());
        QVERIFY(!engine.evaluate("r.topDrawer.openOrToggleTab(1)").isError());
        QTRY_VERIFY(engine.evaluate("r.topDrawer.expanded && r.topDrawer.visible && r.topDrawer.visualHeight > r.topDrawer.collapsedHeight").toBool());
        QTest::qWait(250);
        QVERIFY(engine.evaluate("r.topDrawer.visible && r.topRightNotif.wantsVisible").toBool());
        QVERIFY(!engine.evaluate("r.topDrawer.expanded = false; r.taskbarPeek.hideNow(); r.topRightNotif.closeCurrentPopup()").isError());
    }

    void barIsPositionedAndConfiguredBeforeFirstShow() {
        class ShowProbe : public QObject {
        public:
            QList<QRect> geometries;
            QList<bool> noActivate;
            bool eventFilter(QObject *object, QEvent *event) override {
                if (event->type() == QEvent::Show) {
                    auto *window = static_cast<QWindow *>(object);
                    geometries.append(window->geometry());
                    noActivate.append(window->property("_celestiaNoActivate").toBool());
                }
                return false;
            }
        };

        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.addImageProvider("appicon", new AppIconProvider());
        QQmlComponent component(&engine, QUrl(
            QStringLiteral("qrc:/qt/qml/CelestiaUI/qml/modules/LeftBarWindow.qml")));
        QVERIFY2(component.isReady(), qPrintable(component.errorString()));
        for (const auto *edge : {"left", "right", "top", "bottom"}) {
            core.edge = edge;
            ShowProbe probe;
            std::unique_ptr<QObject> object(component.beginCreate(engine.rootContext()));
            QVERIFY2(object, qPrintable(component.errorString()));
            auto *bar = qobject_cast<QQuickWindow *>(object.get());
            QVERIFY(bar);
            bar->installEventFilter(&probe);
            component.setInitialProperties(bar, {
                {"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
            });
            component.completeCreate();
            QVERIFY(QTest::qWaitForWindowExposed(bar));
            const auto m = surface.monitorMetrics(bar, bar->property("screenName").toString(), false);
            QRect expected(m.value("x").toInt(), m.value("y").toInt(),
                           m.value("width").toInt(), m.value("height").toInt());
            const int thickness = bar->property("targetSize").toInt();
            if (core.edge == "left") expected.setWidth(thickness);
            else if (core.edge == "right") expected.setLeft(expected.right() - thickness + 1);
            else if (core.edge == "top") expected.setHeight(thickness);
            else expected.setTop(expected.bottom() - thickness + 1);
            QCOMPARE(probe.geometries, QList<QRect>{expected});
            QCOMPARE(probe.noActivate, QList<bool>{true});
            QCOMPARE(bar->geometry(), expected);
        }
    }

    void barAndFrameStayFlushWhenTaskbarModeChanges() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        const auto *root = engine.rootObjects().first();
        auto *bar = qobject_cast<QQuickWindow *>(root->property("leftBar").value<QObject *>());
        auto *frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        QVERIFY(bar && frame && QTest::qWaitForWindowExposed(bar));

        const int thickness = bar->property("targetSize").toInt();
        const auto findPower = [](const auto &find, QQuickItem *item) -> QQuickItem * {
            if (item->objectName() == "barPowerButton") return item;
            for (auto *child : item->childItems()) {
                if (auto *power = find(find, child)) return power;
            }
            return nullptr;
        };
        for (const auto &edge : {"left", "right", "top", "bottom"}) {
            core.edge = edge;
            for (const bool hidden : {false, true, false}) {
                core.taskbarHidden = hidden;
                emit core.layoutConfigChanged();
                const auto m = surface.monitorMetrics(frame, frame->property("screenName").toString(), hidden);
                const QRect bounds(m.value("x").toInt(), m.value("y").toInt(),
                                   m.value("width").toInt(), m.value("height").toInt());
                QRect expected = bounds;
                if (core.edge == "left") expected.setWidth(thickness);
                else if (core.edge == "right") expected.setLeft(bounds.right() - thickness + 1);
                else if (core.edge == "top") expected.setHeight(thickness);
                else expected.setTop(bounds.bottom() - thickness + 1);
                QTRY_COMPARE(frame->geometry(), bounds);
                QTRY_COMPARE(bar->geometry(), expected);
                QTRY_COMPARE(bar->contentItem()->size(), QSizeF(expected.size()));
                QTRY_COMPARE(frame->contentItem()->size(), QSizeF(bounds.size()));
                auto *power = findPower(findPower, bar->contentItem());
                QVERIFY(power);
                QTRY_VERIFY2(bar->contentItem()->contains(power->mapToScene({power->width() - 1, power->height() - 1})),
                    qPrintable(QString("edge=%1 hidden=%2 bar=%3x%4 power corner=%5,%6")
                        .arg(core.edge).arg(hidden).arg(bar->width()).arg(bar->height())
                        .arg(power->mapToScene({power->width(), power->height()}).x())
                        .arg(power->mapToScene({power->width(), power->height()}).y())));
                // A later native work-area notification must repair both windows without a new snapshot.
                bar->resize(31, 31);
                frame->resize(31, 31);
                MSG changed{};
                changed.message = WM_SETTINGCHANGE;
                changed.wParam = SPI_SETWORKAREA;
                surface.nativeEventFilter("windows_generic_MSG", &changed, nullptr);
                QTRY_COMPARE(frame->geometry(), bounds);
                QTRY_COMPARE(bar->geometry(), expected);
            }
        }
        QSignalSpy workAreaChanges(&surface, &WinSurfaceHelper::taskbarGeometryChanged);
        MSG changed{};
        changed.message = WM_SETTINGCHANGE;
        changed.wParam = SPI_SETWORKAREA;
        surface.nativeEventFilter("windows_generic_MSG", &changed, nullptr);
        surface.unregisterAllAppBars();
        surface.nativeEventFilter("windows_generic_MSG", &changed, nullptr);
        QCoreApplication::processEvents();
        QCOMPARE(workAreaChanges.count(), 0);
    }

    void runningAudioPickersKeepTheirScrollAndAddTheRightWhitelistEntry() {
        DrawerCore core;
        const auto app = [](int pid, bool active) -> QVariantMap {
            return {{"pid", pid}, {"exe_name", QString("audio-player-%1-with-a-long-name.exe").arg(pid)},
                    {"device_name", "A device with a long label"}, {"active", active}};
        };
        for (int i = 1; i <= 32; ++i) core.audioApps.append(app(i, true));
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
                                     {"expanded", true}, {"homeDetailsExpanded", true}});
        engine.loadFromModule("CelestiaUI", "TopDrawerWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        const auto click = [&](QQuickItem *item) {
            QTest::mouseClick(window, Qt::LeftButton, {}, item->mapToScene({item->width() / 2, item->height() / 2}).toPoint());
        };
        for (const QString picker : {QStringLiteral("lyrics"), QStringLiteral("visualizer")}) {
            auto *button = window->findChild<QQuickItem *>(picker + "AudioAppsButton");
            auto *list = window->findChild<QQuickItem *>(picker + "AudioAppsList");
            QVERIFY(button && list);
            click(button);
            QTRY_VERIFY(list->isVisible());
            QTRY_COMPARE(list->property("count").toInt(), core.audioApps.size());
            QTest::qWait(350);
            QVERIFY(QMetaObject::invokeMethod(list, "positionViewAtEnd"));
            QTRY_VERIFY(list->property("atYEnd").toBool());
            const qreal atEnd = list->property("contentY").toReal();
            QVERIFY(atEnd > 200);
            core.audioApps[0] = app(1, picker == "visualizer");
            emit core.runningAudioAppsChanged();
            QTest::qWait(50);
            QCOMPARE(list->property("contentY").toReal(), atEnd);
            core.audioApps.removeAt(1);
            core.audioApps.append(app(core.audioApps.last().toMap().value("pid").toInt() + 1, true));
            emit core.runningAudioAppsChanged();
            QTest::qWait(50);
            QVERIFY(list->property("contentY").toReal() >= atEnd - 30);
            QVERIFY(QMetaObject::invokeMethod(list, "positionViewAtEnd"));
            const auto visibleButton = [&](const char *name) -> QQuickItem * {
                auto *content = list->property("contentItem").value<QQuickItem *>();
                for (auto *row : content->childItems()) {
                    auto *target = row->findChild<QQuickItem *>(name);
                    if (target && target->isVisible() && list->contains(target->mapToItem(list, {5, 5}))
                        && list->contains(target->mapToItem(list, {target->width() - 1, target->height() - 1})))
                        return target;
                }
                return nullptr;
            };
            auto *add = visibleButton("audioAppAdd");
            auto *pid = visibleButton("audioPidAdd");
            QVERIFY(add && pid);
            auto *row = add->parentItem()->parentItem();
            QCOMPARE(pid->parentItem()->parentItem(), row);
            auto *nameText = row->findChild<QQuickItem *>("audioAppName");
            auto *pidText = row->findChild<QQuickItem *>("audioAppPid");
            QVERIFY(nameText && pidText);
            const qreal gap = pidText->x() - nameText->x() - nameText->width();
            QVERIFY(gap >= 0 && gap <= 8);
            const auto expectedName = nameText->property("text").toString();
            const auto expectedPid = pidText->property("text").toString().mid(4);
            click(add);
            click(pid);
            const auto &entries = picker == "lyrics" ? core.lyricsAdds : core.visualizerAdds;
            QCOMPARE(entries, (QStringList{expectedName, expectedName + ":" + expectedPid}));
        }
    }

    void pixelArtworkSurvivesStyleSwitch() {
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        const auto path = temp.filePath("cover.png");
        QImage cover(240, 240, QImage::Format_RGB32);
        cover.fill(Qt::red);
        QVERIFY(cover.save(path));
        DrawerCore core;
        core.mediaAvailable = true;
        core.mediaStyle = "pixel";
        core.coverUrl = QUrl::fromLocalFile(path).toString();
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
                                     {"expanded", true}});
        engine.loadFromModule("CelestiaUI", "TopDrawerWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        const auto artwork = [&] { return window->findChild<QQuickItem *>("pixelMediaArtwork"); };
        for (int pass = 0; pass < 2; ++pass) {
            QTRY_VERIFY(artwork() && artwork()->property("status").toInt() == 1);
            const auto painted = [&] {
                auto *item = artwork();
                const auto pixels = window->grabWindow();
                const auto point = (item->mapToScene({item->width() - 28, 35}) * pixels.devicePixelRatio()).toPoint();
                if (!pixels.rect().contains(point)) return false;
                const auto color = pixels.pixelColor(point);
                return color.red() > color.green() + 45;
            };
            QTRY_VERIFY(painted());
            if (pass == 0) {
                core.mediaStyle = "default";
                emit core.stateChanged();
                QTRY_VERIFY(!artwork());
                core.mediaStyle = "pixel";
                emit core.stateChanged();
            }
        }
    }

    void drawerResizeKeepsNativeBackingAndBackground() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
                                     {"expanded", true}});
        engine.loadFromModule("CelestiaUI", "TopDrawerWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        auto *body = window->findChild<QQuickItem *>("surfaceBackground");
        QVERIFY(body);

        const auto hwnd = reinterpret_cast<HWND>(window->winId());
        const auto nativeGeometry = [&] {
            RECT r{};
            GetWindowRect(hwnd, &r);
            return QRect(r.left, r.top, r.right - r.left, r.bottom - r.top);
        };
        for (const auto &edge : {"left", "top", "right", "bottom"}) {
            core.edge = edge;
            emit core.layoutConfigChanged();
            QTRY_COMPARE(body->height(), window->property("expandedHeight").toReal());
            QTest::qWait(50);
            const auto backing = nativeGeometry();
            const auto texture = body->property("textureBounds");
            QSignalSpy resizes(window, &QWindow::heightChanged);
            QSignalSpy moves(window, &QWindow::yChanged);
            for (const auto &[tab, style] : {std::pair{0, "pixel"}, {1, "pixel"},
                                            {2, "pixel"}, {0, "pixel"}, {0, "default"}}) {
                const auto from = body->height();
                core.mediaStyle = style;
                emit core.stateChanged();
                QVERIFY(window->setProperty("currentTab", tab));
                const auto to = window->property("expandedHeight").toReal();
                QVERIFY(from != to);
                QCOMPARE(nativeGeometry(), backing);
                QCOMPARE(body->property("textureBounds"), texture);

                bool sawIntermediate = false;
                QElapsedTimer time;
                time.start();
                while (time.elapsed() < 1000 && body->height() != to) {
                    QTest::qWait(10);
                    if (body->height() == to || body->height() == from) continue;
                    sawIntermediate = true;
                    QCOMPARE(nativeGeometry(), backing);
                    QCOMPARE(body->property("textureBounds"), texture);
                    const auto sample = (body->mapToScene({8, body->height() / 2}) * window->devicePixelRatio()).toPoint();
                    const auto image = window->grabWindow();
                    QVERIFY(image.rect().contains(sample));
                    QVERIFY(image.pixelColor(sample).alpha() > 150);
                    break;
                }
                QVERIFY(sawIntermediate);
                QTRY_COMPARE(body->height(), to);
                QCOMPARE(nativeGeometry(), backing);
                QCOMPARE(body->property("textureBounds"), texture);

                const auto center = body->mapToScene({body->width() / 2, body->height() / 2});
                const bool bottom = window->property("drawerEdge").toString() == QStringLiteral("bottom");
                const auto outside = QPoint(qRound(center.x()), bottom ? 0 : window->height() - 1);
                QTRY_VERIFY2(window->mask().contains(center.toPoint()) && !window->mask().contains(outside),
                             qPrintable(QStringLiteral("%1, tab %2, %3: center (%4, %5), outside (%6, %7), mask %8, %9 %10x%11")
                                 .arg(window->property("drawerEdge").toString()).arg(tab).arg(QString::fromLatin1(style))
                                 .arg(center.x()).arg(center.y()).arg(outside.x()).arg(outside.y())
                                 .arg(window->mask().boundingRect().x()).arg(window->mask().boundingRect().y())
                                 .arg(window->mask().boundingRect().width()).arg(window->mask().boundingRect().height())));
            }
            QCOMPARE(resizes.count(), 0);
            QCOMPARE(moves.count(), 0);
        }
    }

    void drawerHandleStaysFixedBehindTheExpandingFrame() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()},
            {"drawerHandleVisible", true}, {"drawerHandleInset", 8}, {"drawerCenter", 200}});
        engine.loadFromModule("CelestiaUI", "ScreenFrameWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *frame = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(frame);
        auto *handle = frame->findChild<QQuickItem *>(QStringLiteral("drawerHandle"));
        QVERIFY(handle);
        for (const auto &edge : {"left", "right", "top", "bottom"}) {
            core.edge = edge;
            emit core.layoutConfigChanged();
            frame->setProperty("drawerHandleCovered", false);
            const auto position = handle->position();
            QVERIFY(handle->isVisible());
            QCOMPARE(handle->z(), 1);
            for (int depth : {6, 20, 120, 400, 120, 20, 6}) {
                frame->setProperty("drawerWidth", depth);
                frame->setProperty("drawerHeight", depth);
                frame->setProperty("drawerHandleCovered", true);
                QCOMPARE(handle->position(), position);
                QVERIFY(handle->isVisible());
                QCOMPARE(handle->z(), -1);
            }
            frame->setProperty("drawerHandleCovered", false);
            QCOMPARE(handle->position(), position);
            QCOMPARE(handle->z(), 1);
        }
    }

    void lyricsMaskWaitsForPresentationBeforeTightening() {
        WinSurfaceHelper surface;
        QQuickWindow window;
        const QRectF large(0, 0, 542, 480), small(180, 420, 138, 32);
        surface.setSurfaceMask(&window, large, {});
        const auto covering = window.mask();
        surface.setSurfaceMask(&window, small, {});
        QCOMPARE(window.mask(), covering);
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        QCOMPARE(window.mask(), covering); // The first swap could have already been in flight.
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        QCOMPARE(window.mask(), QRegion(small.adjusted(-1, -1, 1, 1).toAlignedRect()));
        surface.setSurfaceMask(&window, large, {});
        surface.setSurfaceMask(&window, small, {});
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        surface.setSurfaceMask(&window, large, {}); // A stale collapse must not clip a reversal.
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        QCOMPARE(window.mask(), covering);
        surface.setSurfaceMask(&window, small, {});
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        surface.setSurfaceMask(&window, large, {});
        surface.setSurfaceMask(&window, small, {}); // An equal target is still a different presentation request.
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        QCOMPARE(window.mask(), covering);
        window.frameSwapped();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
        QCOMPARE(window.mask(), QRegion(small.adjusted(-1, -1, 1, 1).toAlignedRect()));
    }

    void lyricsKeepsBackingDuringLineChangesAndTabToggles() {
        LyricsCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window);
        QTRY_VERIFY(window->isVisible());
        engine.globalObject().setProperty("lyrics", engine.newQObject(window));
        QTest::qWait(350);
        const auto initialSize = window->size();
        const auto initialVisualWidth = window->property("winW").toInt();
        const auto handle = window->winId();
        QSignalSpy visibility(window, &QWindow::visibleChanged);
        core.line = QStringLiteral("Short");
        emit core.lyricsContentChanged();
        QTRY_VERIFY(window->property("winW").toInt() < initialVisualWidth);
        QCOMPARE(window->size(), initialSize);
        QCOMPARE(window->winId(), handle);
        QVERIFY(window->setProperty("expanded", true));
        QTRY_COMPARE(window->property("panelReveal").toReal(), 1.0);
        const auto expandedSize = window->size();
        QCOMPARE(expandedSize, initialSize);
        const auto expandedVisualHeight = window->property("winH").toInt();
        QVERIFY(window->setProperty("expanded", false));
        QCOMPARE(window->property("winH").toInt(), expandedVisualHeight);
        QTRY_COMPARE(window->property("panelReveal").toReal(), 0.0);
        QCOMPARE(window->size(), initialSize);
        QVERIFY(window->property("winH").toInt() < expandedVisualHeight);
        QCOMPARE(window->winId(), handle);
        QVERIFY(window->isVisible());
        QCOMPARE(visibility.count(), 0);
        for (const auto &position : {"top_left", "top_center", "top_right", "center_left",
                                     "center_right", "bottom_left", "bottom_center", "bottom_right"}) {
            core.config = {{"lyrics_position", position}};
            emit core.presentationConfigChanged();
            QTest::qWait(280);
            const auto contained = engine.evaluate(R"((function() {
                const b = lyrics.layoutBounds;
                return lyrics.surfaceX >= b.x && lyrics.surfaceY >= b.y &&
                    lyrics.surfaceX + lyrics.width <= b.x + b.width + 0.01 &&
                    lyrics.surfaceY + lyrics.height <= b.y + b.height + 0.01;
            })())");
            QVERIFY2(!contained.isError() && contained.toBool(), position);
            QTRY_VERIFY2(window->property("_celestiaSurfaceMask").value<QRegion>().boundingRect().width()
                         < window->width(), position);
            QVERIFY(window->setProperty("expanded", true));
            QTest::qWait(70);
            QVERIFY(window->setProperty("expanded", false));
            QTest::qWait(40);
            QVERIFY(window->setProperty("expanded", true));
            QTRY_COMPARE(window->property("panelReveal").toReal(), 1.0);
            QCOMPARE(window->size(), expandedSize);
            QVERIFY(window->setProperty("expanded", false));
            QTRY_COMPARE(window->property("panelReveal").toReal(), 0.0);
            QCOMPARE(window->size(), initialSize);
        }
        core.playing = false;
        emit core.mediaChanged();
        QTRY_VERIFY(!window->isVisible());
        QCOMPARE(window->width(), window->property("winW").toInt());
        QCOMPARE(window->height(), window->property("winH").toInt());
    }

    void longLyricsUseTheAvailableTextWidth() {
        LyricsCore core;
        core.line = QStringLiteral("A synthetic sentence with enough words to wrap onto another row. ").repeated(5);
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window);
        auto *view = window->findChild<QQuickItem *>("lyricsPillText");
        auto *text = window->findChild<QQuickItem *>("lyricsPillIncomingText");
        QVERIFY(view && text);
        QTRY_VERIFY(text->property("lineCount").toInt() > 1);
        QCOMPARE(text->width(), view->width());
        QVERIFY(text->property("contentWidth").toReal() > view->width() - 65);
        const QSize backing = window->size();
        QVERIFY(window->setProperty("expanded", true));
        QTRY_COMPARE(window->property("panelReveal").toReal(), 1.0);
        QCOMPARE(text->width(), view->width());
        QCOMPARE(window->size(), backing);
    }

    void lyricsTransitionDoesNotResizeOrRemaskEveryAnimationFrame() {
        LyricsCore core;
        core.config = {{"lyrics_position", "bottom_right"}};
        core.line = QStringLiteral("Short");
        for (int i = 0; i < 200; ++i)
            core.lines.append(QVariantMap{{"text", QStringLiteral("A complete lyric line %1").arg(i)},
                                         {"time_ms", i * 2000}, {"end_ms", (i + 1) * 2000}});
        core.activeIndex = 100;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        QTest::qWait(350);
        auto *pill = window->findChild<QQuickItem *>("lyricsPill");
        QVERIFY(pill);
        const qreal compactWidth = pill->width();
        const qreal panelWidth = window->property("panelWidth").toReal();
        QVERIFY(panelWidth > compactWidth);
        QSignalSpy widths(window, &QWindow::widthChanged), heights(window, &QWindow::heightChanged);
        QSignalSpy reveal(window, SIGNAL(panelRevealChanged()));
        QSignalSpy visibility(window, &QWindow::visibleChanged);
        const auto size = window->size();
        const auto bottom = [&] { return window->y() + window->height(); };
        const int pillBottom = bottom();
        QList<int> animationBottoms;
        const auto pillBottomOnScreen = [&] {
            return window->y() + qRound(pill->mapToItem(window->contentItem(), {0, pill->height()}).y());
        };
        const int initialPillBottom = pillBottomOnScreen();
        QList<int> pillBottoms;
        QSet<qreal> intermediateWidths;
        const auto sample = connect(window, &QQuickWindow::afterAnimating, this, [&] {
            animationBottoms.append(bottom());
            pillBottoms.append(pillBottomOnScreen());
            if (pill->width() > compactWidth && pill->width() < panelWidth)
                intermediateWidths.insert(pill->width());
        });
        auto generation = window->property("_celestiaSurfaceMaskGeneration").toULongLong();
        QVERIFY(window->setProperty("expanded", true));
        QTRY_COMPARE(window->property("panelReveal").toReal(), 1.0);
        QVERIFY(reveal.count() > 2);
        QVERIFY(intermediateWidths.size() > 2);
        QVERIFY(!animationBottoms.isEmpty());
        for (const int y : animationBottoms) QCOMPARE(y, pillBottom);
        QCOMPARE(window->size(), size);
        QCOMPARE(widths.count(), 0);
        QCOMPARE(heights.count(), 0);
        QVERIFY(window->property("_celestiaSurfaceMaskGeneration").toULongLong() > generation);
        QVERIFY(window->property("_celestiaSurfaceMaskGeneration").toULongLong() - generation <= 3);
        const QPoint panelPoint(qRound(window->property("visualX").toReal() - window->property("surfaceX").toReal()
                                       + window->property("panelWidth").toInt() / 2.0),
            qRound(window->property("visualY").toReal() - window->property("surfaceY").toReal()
                   + window->property("panelHeight").toInt() / 2.0));
        QVERIFY(window->mask().contains(panelPoint));
        // A stationary panel needs one envelope, not a SetWindowRgn for each scale frame.
        generation = window->property("_celestiaSurfaceMaskGeneration").toULongLong();
        reveal.clear();
        intermediateWidths.clear();
        const auto expandedSize = window->size();
        QVERIFY(window->setProperty("expanded", false));
        QCOMPARE(window->size(), expandedSize);
        QCOMPARE(window->property("panelReveal").toReal(), 1.0);
        QVERIFY(window->findChild<QQuickItem *>("fullLyricsList"));
        QTRY_COMPARE(window->property("panelReveal").toReal(), 0.0);
        QTRY_COMPARE(window->size(), size);
        disconnect(sample);
        QVERIFY(reveal.count() > 2);
        QVERIFY(intermediateWidths.size() > 2);
        for (const int y : pillBottoms) QCOMPARE(y, initialPillBottom);
        auto *loader = window->findChild<QQuickItem *>("lyricsPanelContent");
        QVERIFY(loader && !loader->property("item").value<QObject *>());
        QTRY_VERIFY(window->property("_celestiaSurfaceMaskGeneration").toULongLong() > generation);
        QVERIFY(window->property("_celestiaSurfaceMaskGeneration").toULongLong() - generation <= 3);
        const QPoint pillPoint(qRound(window->property("visualX").toReal() - window->property("surfaceX").toReal()
                                      + window->property("winW").toInt() / 2.0),
            qRound(window->property("visualY").toReal() - window->property("surfaceY").toReal()
                   + window->property("pillHeight").toInt() / 2.0));
        QVERIFY(window->mask().contains(pillPoint));
        // The render loop may skip swaps on a shared desktop. Drive mask presentation explicitly.
        const auto compactMaskPresented = [&] {
            const auto compactMask = window->property("_celestiaSurfaceMask").value<QRegion>();
            window->frameSwapped();
            QCoreApplication::sendPostedEvents(nullptr, QEvent::MetaCall);
            return compactMask.contains(pillPoint) && !compactMask.contains(panelPoint)
                && window->mask() == compactMask;
        };
        QTRY_VERIFY(compactMaskPresented());
        generation = window->property("_celestiaSurfaceMaskGeneration").toULongLong();
        QVERIFY(window->setProperty("expanded", true));
        QTRY_COMPARE(window->property("panelReveal").toReal(), 1.0);
        QTest::qWait(100);
        QVERIFY(window->property("_celestiaSurfaceMaskGeneration").toULongLong() - generation <= 3);
        QCOMPARE(widths.count(), 0);
        QCOMPARE(heights.count(), 0);
        QCOMPARE(visibility.count(), 0);
    }

    void lyricsGapsKeepBackingAtEveryPosition() {
        LyricsCore core;
        core.line = QStringLiteral("Short");
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        engine.globalObject().setProperty("lyrics", engine.newQObject(window));
        for (const auto *position : {"top_left", "top_center", "top_right", "center_left",
                                      "center_right", "bottom_left", "bottom_center", "bottom_right"}) {
            core.config = {{"lyrics_position", position}};
            emit core.presentationConfigChanged();
            QTest::qWait(350);
            const auto size = window->size();
            const auto origin = window->position();
            const auto handle = window->winId();
            QSignalSpy widths(window, &QWindow::widthChanged), heights(window, &QWindow::heightChanged);
            QSignalSpy visibility(window, &QWindow::visibleChanged);
            for (int cycle = 0; cycle < 3; ++cycle) {
                core.line.clear();
                emit core.lyricsProgressChanged();
                QVERIFY(window->isVisible());
                QCOMPARE(window->property("displayedLine").toString(), QString());
                QTest::qWait(350);
                QCOMPARE(window->size(), size);
                core.line = QStringLiteral("Short");
                emit core.lyricsProgressChanged();
                QVERIFY(QTest::qWaitForWindowExposed(window));
                QCOMPARE(window->position(), origin);
                QCOMPARE(window->size(), size);
                QCOMPARE(window->winId(), handle);
                const auto image = window->grabWindow();
                QVERIFY(!image.isNull());
                const QPoint pillCenter(qRound((window->property("visualX").toReal() - window->property("surfaceX").toReal()
                        + window->property("winW").toInt() / 2.0) * window->devicePixelRatio()),
                    qRound((window->property("visualY").toReal() - window->property("surfaceY").toReal()
                        + window->property("pillHeight").toInt() / 2.0) * window->devicePixelRatio()));
                QVERIFY(image.pixelColor(pillCenter).alpha() > 100);
                QCOMPARE(window->position(), origin);
                const auto aligned = engine.evaluate(R"((function() {
                    const p = lyrics.contentItem.children[0];
                    return Math.abs(lyrics.surfaceX + p.x - lyrics.visualX) < 1 &&
                        Math.abs(lyrics.surfaceY + p.y - lyrics.visualY) < 1;
                })())");
                QVERIFY2(!aligned.isError() && aligned.toBool(), position);
            }
            QCOMPARE(widths.count(), 0);
            QCOMPARE(heights.count(), 0);
            QCOMPARE(visibility.count(), 0);
        }
        core.line.clear();
        emit core.lyricsProgressChanged();
        QVERIFY(window->isVisible());
        core.playing = false;
        emit core.mediaChanged();
        QVERIFY(!window->isVisible());
        QCOMPARE(window->height(), window->property("winH").toInt());
    }

    void expandedLyricsSelectsBlankInterludes() {
        LyricsCore core;
        for (int i = 0; i < 30; ++i)
            core.lines.append(QVariantMap{{"time_ms", i * 2000}, {"end_ms", (i + 1) * 2000},
                {"text", i == 15 ? QString() : QStringLiteral("Lyric line %1").arg(i)}});
        core.activeIndex = 14;
        core.line = QStringLiteral("Lyric line 14");
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        const auto compactSize = window->size();
        QVERIFY(!window->findChild<QQuickItem *>("fullLyricsList"));
        QVERIFY(window->setProperty("expanded", true));
        auto list = window->findChild<QQuickItem *>("fullLyricsList");
        QVERIFY(list);
        QTRY_COMPARE(list->property("currentIndex").toInt(), 14);
        QTest::qWait(850);
        const auto start = list->property("contentY").toReal();
        QSignalSpy visibility(window, &QWindow::visibleChanged);
        bool verifyScroll = true;
        for (int index : {15, 16, 15, 14}) {
            core.activeIndex = index;
            core.line = core.lines[index].toMap().value("text").toString();
            emit core.lyricsProgressChanged();
            QTRY_COMPARE(list->property("currentIndex").toInt(), index);
            QCOMPARE(window->property("displayedLine").toString(), core.line);
            QVERIFY(window->isVisible() && window->property("expanded").toBool());
            if (verifyScroll) {
                verifyScroll = false;
                QSet<qreal> intermediate;
                for (int frame = 0; frame < 34; ++frame) {
                    QTest::qWait(25);
                    const auto position = list->property("contentY").toReal();
                    if (position > start + 0.5) intermediate.insert(position);
                }
                QVERIFY(intermediate.size() > 2);
            } else {
                QTest::qWait(850);
            }
            auto row = qobject_cast<QQuickItem *>(list->property("currentItem").value<QObject *>());
            QVERIFY(row && row->height() >= 28);
            if (index == 15) {
                QVERIFY(row->property("modelData").toMap().value("text").toString().isEmpty());
                QVERIFY2(list->property("contentY").toReal() > start,
                         qPrintable(QString("start=%1 y=%2 viewport=%3 content=%4")
                             .arg(start).arg(list->property("contentY").toReal())
                             .arg(list->height()).arg(list->property("contentHeight").toReal())));
            }
        }
        QCOMPARE(visibility.count(), 0);
        QCOMPARE(window->size(), compactSize);
        QPointer<QQuickItem> released(list);
        QVERIFY(window->setProperty("expanded", false));
        auto *loader = window->findChild<QQuickItem *>("lyricsPanelContent");
        QVERIFY(loader);
        QVERIFY(loader->property("item").value<QObject *>());
        QTRY_VERIFY(!loader->property("item").value<QObject *>());
        engine.collectGarbage();
        QTRY_VERIFY(released.isNull());
        QTRY_COMPARE(window->height(), compactSize.height());
        QVERIFY(window->isVisible());
        QVERIFY(window->setProperty("expanded", true));
        list = window->findChild<QQuickItem *>("fullLyricsList");
        QVERIFY(list);
        QTRY_COMPARE(list->property("currentIndex").toInt(), core.activeIndex);
    }

    void lyricsPausesAndResumesWithoutChangingTrackOrLine() {
        LyricsCore core;
        core.line = QStringLiteral("Same lyric line");
        core.activeIndex = 0;
        core.positionMs = 2400;
        core.lines = {QVariantMap{{"text", core.line}, {"time_ms", 0}, {"end_ms", 10000}}};
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && QTest::qWaitForWindowExposed(window));
        QVERIFY(window->setProperty("expanded", true));
        QTRY_VERIFY(window->property("playbackPositionMs").toReal() > core.positionMs);
        core.positionMs = 2500;
        core.playing = false;
        emit core.mediaChanged();
        QTest::qWait(550);
        QCOMPARE(window->property("playbackPositionMs").toReal(), qreal(core.positionMs));
        QCOMPARE(window->property("displayedLine").toString(), core.line);
        QVERIFY(window->isVisible());
        QVERIFY(window->setProperty("expanded", false));
        QTRY_VERIFY(!window->isVisible());
        QTRY_VERIFY(!window->findChild<QQuickItem *>("fullLyricsList"));
        core.playing = true;
        emit core.mediaChanged();
        QTRY_VERIFY(window->isVisible());
        QVERIFY(QTest::qWaitForWindowExposed(window));
        QCOMPARE(window->property("displayedLine").toString(), core.line);
        QVERIFY(!window->findChild<QQuickItem *>("fullLyricsList"));
        QVERIFY(window->setProperty("expanded", true));
        QTRY_VERIFY(window->property("playbackPositionMs").toReal() > core.positionMs);
    }

    void unicodeKaraokeShapesWholePlainLines() {
        IpcClient core;
        WinSurfaceHelper surface;
        QQmlEngine engine;
        engine.addImportPath(QStringLiteral("qrc:/qt/qml"));
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            import CelestiaUI
            TopLyricsWindow.KaraokeText {
                width: 120
                font.pixelSize: 18
                karaoke: true
            }
        )", QUrl());
        QVERIFY2(component.isReady(), qPrintable(component.errorString()));
        const auto first = QString::fromUtf8("e\xcc\x81 <b> A & B");
        const auto word = QString::fromUtf8("\xf0\x9f\x91\xa9\xe2\x80\x8d\xf0\x9f\x9a\x80 \xe3\x81\x8b\xe3\x82\x99 \xe2\x99\xaa");
        const auto text = first + QStringLiteral("  ") + word;
        const QVariantMap timing = {{"completed", first.size()}, {"leadStart", first.size() + 2},
            {"leadEnd", text.size()}, {"glow", 1.0}, {"timed", true}};
        std::unique_ptr<QObject> object(component.createWithInitialProperties({{"text", text}, {"timing", timing}}));
        QVERIFY2(object, qPrintable(component.errorString()));
        QList<QObject *> layers;
        for (auto *child : object->findChildren<QObject *>()) {
            if (child->metaObject()->indexOfProperty("selectedText") >= 0) layers.append(child);
        }
        QCOMPARE(layers.size(), 2);
        for (auto *layer : layers) {
            QCOMPARE(layer->property("text").toString(), text);
            QCOMPARE(layer->property("textFormat").toInt(), int(Qt::PlainText));
            QVERIFY(layer->property("readOnly").toBool());
            QVERIFY(!layer->property("activeFocusOnPress").toBool());
        }
        QTRY_COMPARE(layers[0]->property("selectedText").toString(), first);
        QTRY_COMPARE(layers[1]->property("selectedText").toString(), word);
        QVERIFY(object->property("implicitHeight").toReal() > 20);
        QCOMPARE(layers[0]->property("contentHeight"), layers[1]->property("contentHeight"));
        QPointer<QObject> glow(layers[1]);
        QVERIFY(object->setProperty("karaoke", false));
        QTRY_VERIFY(glow.isNull());
    }

    void lyricsDodgeNotificationWithoutStartingShell() {
        ControlsCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopLyricsWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(window && !window->isVisible());
        QVERIFY(window->setProperty("geometryReady", false));
        QVERIFY(window->setProperty("screenMetrics", QVariantMap{{"width", 1920}, {"height", 1080}}));
        engine.globalObject().setProperty("lyrics", engine.newQObject(window));
        for (const auto position : {"top_left", "top_center", "top_right", "center_left",
                                    "center_right", "bottom_left", "bottom_center", "bottom_right"}) {
            core.config = {{"lyrics_position", position}, {"lyrics_avoid_drawers", true}};
            emit core.presentationConfigChanged();
            for (bool expanded : {false, true}) {
                QVERIFY(window->setProperty("expanded", expanded));
                QVERIFY(!engine.evaluate(R"(lyrics.avoidRects = [{
                    x: lyrics.clampedRect.x, y: lyrics.clampedRect.y,
                    width: 356, height: 120
                }])").isError());
                const auto clear = engine.evaluate(R"((function() {
                    const p = lyrics.avoidedPosition, o = lyrics.avoidRects[0];
                    return !p.blocked && (p.x + lyrics.winW + 12 <= o.x || p.x >= o.x + o.width + 12 ||
                        p.y + lyrics.winH + 12 <= o.y || p.y >= o.y + o.height + 12);
                })())");
                QVERIFY2(!clear.isError() && clear.toBool(), position);
                QVERIFY(!engine.evaluate("lyrics.avoidRects = []").isError());
                QCOMPARE(window->property("dodgeX").toReal(),
                         engine.evaluate("lyrics.clampedRect.x - lyrics.targetRect.x").toNumber());
                QVERIFY(!window->isVisible());
            }
        }
    }

    void lyricsDodgeOsdAndTooltips() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto *lyrics = qobject_cast<QQuickWindow *>(root->property("topLyrics").value<QObject *>());
        QVERIFY(lyrics);
        for (const auto *edge : {"left", "right", "top", "bottom"}) {
            core.edge = edge;
            emit core.layoutConfigChanged();
            core.config["lyrics_position"] = QString(edge) + "_left";
            if (QString(edge) == "left") core.config["lyrics_position"] = "center_left";
            if (QString(edge) == "right") core.config["lyrics_position"] = "center_right";
            emit core.presentationConfigChanged();
            QVERIFY(!engine.evaluate(R"(
                r.topLyrics.visible = true;
                r.rightOsd.anchorCenterY = r.rightOsd.isHorizontalOsd
                    ? r.topLyrics.clampedRect.x + r.topLyrics.winW / 2
                    : r.topLyrics.clampedRect.y + r.topLyrics.winH / 2;
                r.rightOsd.showOsd('volume', 55, false, '55%');
            )").isError());
            const auto reservesOsd = engine.evaluate(R"(r.topLyrics.avoidRects.some(o => {
                const p = r.rightOsd.placement;
                return o.x === p.x && o.y === p.y && o.width === p.width && o.height === p.height;
            }))");
            QVERIFY2(reservesOsd.toBool(), edge);
            auto clear = [&] {
                return engine.evaluate(R"((function() {
                    const l = r.topLyrics, p = r.rightOsd.placement;
                    return l.visualX + l.winW + 11 <= p.x || p.x + p.width + 11 <= l.visualX ||
                        l.visualY + l.winH + 11 <= p.y || p.y + p.height + 11 <= l.visualY;
                })())").toBool();
            };
            QTRY_VERIFY2(clear(), edge);
            QVERIFY(!engine.evaluate("r.rightOsd.shown = false").isError());
            QTRY_VERIFY(!root->property("rightOsd").value<QObject *>()->property("visible").toBool());
            QVERIFY(!engine.evaluate("r.leftBar.showTrayTooltip('Test', 'Details', 280, 'red', false, false)").isError());
            QTRY_VERIFY(engine.evaluate("r.leftBar.tooltipRect.length > 0").toBool());
            QVERIFY(engine.evaluate(R"(r.topLyrics.avoidRects.some(o => {
                const t = r.leftBar.tooltipRect[0];
                return o.x === t.x && o.y === t.y && o.width === t.width && o.height === t.height;
            }))").toBool());
            QVERIFY(!engine.evaluate("r.leftBar.hideTrayTooltip()").isError());
        }
    }

    void notificationPicksUpLateArtworkWithoutRequeuing() {
        QTemporaryDir temp;
        QVERIFY(temp.isValid());
        QImage cover(48, 48, QImage::Format_RGB32);
        cover.fill(Qt::red);
        const auto path = temp.filePath("toast-cover.png");
        QVERIFY(cover.save(path));
        ControlsCore core;
        core.config = {{"notification_position", "bottom_right"}, {"notification_animation", "morph"}};
        core.mediaAvailable = true;
        core.player = "Player";
        core.song = "Track";
        core.coverUrl = QUrl::fromLocalFile(path).toString();
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        struct ChatIcon : QQuickImageProvider {
            ChatIcon() : QQuickImageProvider(Image) {}
            QImage requestImage(const QString &id, QSize *, const QSize &) override {
                if (!QUrl::fromPercentEncoding(id.toUtf8()).endsWith("Example.Chat!App")) return {};
                QImage image(32, 32, QImage::Format_RGB32);
                image.fill(Qt::blue);
                return image;
            }
        };
        engine.addImageProvider("appicon", new ChatIcon);
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopRightNotifWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *popup = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(popup && popup->setProperty("seeded", true));
        QVariantMap current{{"id", 5}, {"app", "Player"}, {"title", "Another track"}};
        QVariantMap queued{{"id", 6}, {"app", "Player"}, {"title", "Track"}};
        core.notices = {current, queued};
        emit core.notificationsChanged();
        QTRY_VERIFY(popup->isExposed());
        QTRY_COMPARE(popup->property("revealProgress").toReal(), 1.0);
        auto *art = popup->findChild<QQuickItem *>("notificationArtwork");
        QVERIFY(art && art->property("source").toUrl().isEmpty());
        const auto avatarPixel = [&] {
            const auto center = art->mapToScene(art->boundingRect().center());
            return popup->grabWindow().pixelColor((center * popup->devicePixelRatio()).toPoint());
        };
        queued["logo_path"] = path;
        core.notices = {current, queued};
        emit core.notificationsChanged();
        auto queue = popup->property("pendingQueue").value<QJSValue>();
        QCOMPARE(queue.property("length").toInt(), 1);
        QCOMPARE(queue.property(0).property("logo_path").toString(), path);
        core.song = "Another track";
        emit core.mediaChanged();
        QTRY_COMPARE(art->property("status").toInt(), 1);
        QTRY_COMPARE_WITH_TIMEOUT(avatarPixel(), QColor(Qt::red), 800);
        core.song = "Track";
        emit core.mediaChanged();
        QTRY_VERIFY(art->property("source").toUrl().isEmpty());
        current["logo_path"] = path;
        core.notices = {current, queued};
        emit core.notificationsChanged();
        QTRY_COMPARE(art->property("status").toInt(), 1);
        QCOMPARE(popup->property("currentNotif").toMap().value("id").toInt(), 5);
        QCOMPARE(popup->property("pendingQueue").value<QJSValue>().property("length").toInt(), 1);
        current.remove("logo_path");
        queued.remove("logo_path");
        core.notices = {current, queued};
        emit core.notificationsChanged();
        QCOMPARE(art->property("source").toUrl(), QUrl::fromLocalFile(path));
        QCOMPARE(popup->property("pendingQueue").value<QJSValue>().property(0).property("logo_path").toString(), path);
        current["title"] = "Message from someone else";
        current["app"] = "Chat";
        current["aumid"] = "Example.Chat!App";
        core.notices = {current};
        emit core.notificationsChanged();
        QCOMPARE(art->property("source").toUrl().scheme(), QStringLiteral("image"));
        QTRY_COMPARE(art->property("status").toInt(), 1);
        QTRY_COMPARE_WITH_TIMEOUT(avatarPixel(), QColor(Qt::blue), 800);
        current["logo_path"] = path;
        core.notices = {current};
        emit core.notificationsChanged();
        QTRY_COMPARE(art->property("source").toUrl(), QUrl::fromLocalFile(path));
        QTRY_COMPARE(art->property("status").toInt(), 1);
        const auto latePath = temp.filePath("delayed-avatar.png");
        QTest::ignoreMessage(QtWarningMsg, QRegularExpression(".*Cannot open: .*delayed-avatar[.]png"));
        current["logo_path"] = latePath;
        core.notices = {current};
        emit core.notificationsChanged();
        QTRY_COMPARE(art->property("source").toUrl().scheme(), QStringLiteral("image"));
        QVERIFY(cover.save(latePath));
        QTRY_COMPARE(art->property("source").toUrl(), QUrl::fromLocalFile(latePath));
        QTRY_COMPARE(art->property("status").toInt(), 1);
        QTRY_COMPARE_WITH_TIMEOUT(avatarPixel(), QColor(Qt::red), 800);
        QVERIFY(QMetaObject::invokeMethod(popup, "closeCurrentPopup"));
        QTRY_COMPARE(popup->property("currentNotif").toMap().value("id").toInt(), 6);
        QTRY_VERIFY(popup->isExposed() && popup->property("revealProgress").toReal() == 1.0);
        art = popup->findChild<QQuickItem *>("notificationArtwork");
        QVERIFY(art);
        QTRY_COMPARE(art->property("status").toInt(), 1);
        QTRY_COMPARE_WITH_TIMEOUT(avatarPixel(), QColor(Qt::red), 800);
        for (int i = 7; i <= 10; ++i) {
            QVERIFY(QMetaObject::invokeMethod(popup, "closeCurrentPopup"));
            QTRY_VERIFY(!popup->isVisible());
            current["id"] = i;
            current["logo_path"] = (i % 2) ? path : QString();
            current["image_path"] = (i == 8) ? path : QString();
            core.notices = {current};
            emit core.notificationsChanged();
            QTRY_VERIFY(popup->isExposed() && popup->property("revealProgress").toReal() == 1.0);
            art = popup->findChild<QQuickItem *>("notificationArtwork");
            QVERIFY(art);
            QTRY_COMPARE(art->property("status").toInt(), 1);
            QTRY_COMPARE_WITH_TIMEOUT(avatarPixel(), QColor((i % 2) ? Qt::red : Qt::blue), 800);
            if (i == 8) {
                auto *hero = popup->findChild<QQuickItem *>("notificationHero");
                QVERIFY(hero);
                const auto point = hero->mapToScene(hero->boundingRect().center());
                QTRY_COMPARE_WITH_TIMEOUT(popup->grabWindow().pixelColor((point * popup->devicePixelRatio()).toPoint()), QColor(Qt::red), 800);
            }
        }
    }

    void notificationCarriesItsOwnBackground() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.setInitialProperties({{"targetScreen", engine.evaluate("Qt.application.screens[0]").toVariant()}});
        engine.loadFromModule("CelestiaUI", "TopRightNotifWindow");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *popup = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        QVERIFY(popup && QMetaObject::invokeMethod(popup, "enqueueTestNotification"));
        QTRY_VERIFY(popup->isExposed() && popup->property("revealProgress").toReal() == 1.0);
        const QPoint sample(qRound(6 * popup->devicePixelRatio()), popup->height() * popup->devicePixelRatio() / 2);
        QTRY_VERIFY_WITH_TIMEOUT(popup->grabWindow().pixelColor(sample).alpha() > 200, 1000);
    }

    void notificationMatchesDrawerAtReducedOpacity() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        auto drawer = qobject_cast<QQuickWindow *>(root->property("topDrawer").value<QObject *>());
        auto popup = qobject_cast<QQuickWindow *>(root->property("topRightNotif").value<QObject *>());
        QVERIFY(frame && drawer && popup && QTest::qWaitForWindowExposed(frame));
        QVERIFY(!engine.evaluate("r.topDrawer.expanded=true").isError());
        QVERIFY(QMetaObject::invokeMethod(popup, "enqueueTestNotification"));
        QTRY_VERIFY(drawer->isExposed() && popup->isExposed() && popup->property("revealProgress").toReal() == 1);
        auto body = drawer->findChild<QQuickItem *>("surfaceBackground");
        QVERIFY(body);
        auto sample = [](QQuickWindow *w, QPointF local) {
            return w->grabWindow().pixelColor((local * w->devicePixelRatio()).toPoint());
        };
        auto compareFill = [&](const char *name, QColor pixel) {
            const QColor expected(core.surfaceColor.red(), core.surfaceColor.green(), core.surfaceColor.blue(),
                qRound(core.fillOpacity * 255));
            const bool matches = qAbs(pixel.alpha() - expected.alpha()) <= 3 &&
                (expected.alpha() == 0 || (qAbs(pixel.red() - expected.red()) <= 5 &&
                 qAbs(pixel.green() - expected.green()) <= 5 && qAbs(pixel.blue() - expected.blue()) <= 5));
            if (!matches) qWarning() << name << "actual" << pixel << "expected" << expected;
            return matches;
        };
        for (const auto color : {QColor("#e8e2dc"), QColor("#151821")}) {
            for (double opacity : {0.52, 0.25, 0.75, 1.0, 0.0}) {
                core.surfaceColor = color;
                core.fillOpacity = opacity;
                emit core.stateChanged();
                const QSignalBlocker quiet(&core);
                QTest::qWait(350);
                QVERIFY(compareFill("popup", sample(popup, {6, popup->height() / 2.0})));
                QVERIFY(compareFill("drawer", sample(drawer, body->mapToScene({6, body->height() / 2}))));
                // The fixture uses a plain left bar; avoid its rim and all button content.
                QVERIFY(compareFill("frame", sample(frame, {20, frame->height() / 2.0})));
            }
        }
    }

    void workspaceSlideFollowsBarOrientation() {
        WorkspaceCore core;
        core.fillOpacity = 0.35;
        struct SyntheticSurface : WinSurfaceHelper {
            HWND frame{};
            mutable bool excluded = false;
            mutable int secondaryGrabs = 0;
            bool failIncoming = false;
            bool failSecondary = false;
            mutable bool cleanCapture = true;
            QImage workspaceImage(QScreen *screen, const QRect &area) const override {
                DWORD affinity = WDA_NONE;
                const bool secondary = screen != QGuiApplication::primaryScreen();
                if (secondary && failSecondary) return {};
                if (secondary) ++secondaryGrabs;
                bool incoming = false;
                if (!secondary) {
                    for (auto *window : QGuiApplication::topLevelWindows()) {
                        const auto hwnd = reinterpret_cast<HWND>(window->winId());
                        if (hwnd == frame) {
                            const auto *layer = window->property("workspaceLayer").value<QQuickItem *>();
                            incoming = layer && layer->childItems().size() == 1;
                        }
                        if (window->isVisible() && window->screen() == screen
                            && registeredHwnds().contains(QVariant::fromValue<qulonglong>(window->winId())))
                            cleanCapture &= GetWindowDisplayAffinity(hwnd, &affinity)
                                && affinity == WDA_EXCLUDEFROMCAPTURE;
                    }
                    excluded = GetWindowDisplayAffinity(frame, &affinity) && affinity == WDA_EXCLUDEFROMCAPTURE;
                }
                if (incoming && failIncoming) return {};
                QImage image(area.size(), QImage::Format_RGB32);
                image.fill(secondary ? Qt::blue : (incoming ? Qt::cyan : Qt::magenta));
                return image;
            }
        } surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *root = engine.rootObjects().first();
        auto *frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        QVERIFY(frame && QTest::qWaitForWindowExposed(frame));
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto layer = [frame] { return frame->property("workspaceLayer").value<QQuickItem *>(); };
        auto primaryRestored = [&surface, frame] {
            for (auto *window : QGuiApplication::topLevelWindows()) {
                if (window->screen() != frame->screen()
                    || !surface.registeredHwnds().contains(QVariant::fromValue<qulonglong>(window->winId()))) continue;
                DWORD affinity = WDA_NONE;
                if (!GetWindowDisplayAffinity(reinterpret_cast<HWND>(window->winId()), &affinity)
                    || affinity != WDA_NONE) return false;
            }
            return true;
        };
        auto overlaysIdle = [] {
            for (auto *window : QGuiApplication::topLevelWindows()) {
                if (window->objectName() != "workspaceOverlay") continue;
                DWORD affinity = WDA_NONE;
                if (window->isVisible() || window->property("workspaceLayer").value<QQuickItem *>()
                    || !GetWindowDisplayAffinity(reinterpret_cast<HWND>(window->winId()), &affinity)
                    || affinity != WDA_NONE) return false;
            }
            return true;
        };
        surface.frame = reinterpret_cast<HWND>(frame->winId());
        qInfo() << "Workspace displays" << QGuiApplication::screens();
        for (const auto *edge : {"top", "bottom", "left", "right", "top", "bottom"}) {
            if (QString(edge) == "right") core.taskbarHidden = true;
            core.edge = edge;
            const bool horizontal = core.edge == "top" || core.edge == "bottom";
            emit core.layoutConfigChanged();
            QTest::qWait(80);
            core.switches.clear();
            core.cycles.clear();
            surface.secondaryGrabs = 0;
            QVERIFY(!engine.evaluate("r.leftBar.workspaceRequested(0, 1)").isError());
            if (horizontal && !core.taskbarHidden) {
                QCOMPARE(core.cycles, QList<int>{1});
                engine.evaluate("r.leftBar.workspaceRequested(3, 0)");
                QCOMPARE(core.switches, QList<int>{3});
                QVERIFY(!layer());
                continue;
            }
            QVERIFY(layer());
            QCOMPARE(layer()->mapRectToScene(layer()->boundingRect()), QRectF(QPointF(), frame->size()));
            QTRY_COMPARE(core.switches, QList<int>{2});
            QVERIFY(surface.cleanCapture);
            QVERIFY(primaryRestored());
            QList<QQuickWindow *> overlays;
            for (auto *window : QGuiApplication::topLevelWindows()) {
                if (window->objectName() != "workspaceOverlay" || !window->isVisible()) continue;
                auto *overlay = qobject_cast<QQuickWindow *>(window);
                QVERIFY(overlay && overlay->isExposed());
                QVERIFY(overlay->screen() != frame->screen());
                QVERIFY(overlay->flags().testFlag(Qt::WindowTransparentForInput));
                QVERIFY(overlay->flags().testFlag(Qt::WindowDoesNotAcceptFocus));
                QVERIFY(core.pinned.contains(QVariant::fromValue<qulonglong>(overlay->winId())));
                QCOMPARE(overlay->geometry().topLeft(), overlay->screen()->geometry().topLeft());
                if (core.taskbarHidden) QCOMPARE(overlay->size(), overlay->screen()->size());
                const auto before = overlay->grabWindow();
                QCOMPARE(before.pixelColor(before.width()/2, before.height()/2), QColor(Qt::blue));
                overlays << overlay;
            }
            QCOMPARE(overlays.size(), QGuiApplication::screens().size() - 1);
            const auto image = frame->grabWindow();
            QCOMPARE(image.pixelColor(image.width()/2, image.height()/2), QColor(Qt::magenta));
            const QPoint barPoint = (QPointF(core.edge == "left" ? 25 : core.edge == "right" ? frame->width() - 25 : frame->width()/2,
                core.edge == "top" ? 25 : core.edge == "bottom" ? frame->height() - 25 : frame->height()/2)
                * frame->devicePixelRatio()).toPoint();
            const QColor underBar = image.pixelColor(barPoint);
            QCOMPARE(underBar.alpha(), 255);
            const QColor expected(qRound(core.surfaceColor.red() * 0.35 + 255 * 0.65),
                qRound(core.surfaceColor.green() * 0.35), qRound(core.surfaceColor.blue() * 0.35 + 255 * 0.65));
            QVERIFY(qAbs(underBar.red() - expected.red()) <= 2 && qAbs(underBar.green() - expected.green()) <= 2
                && qAbs(underBar.blue() - expected.blue()) <= 2);
            core.current = 2;
            emit core.stateChanged();
            QTRY_VERIFY(layer() && layer()->property("progress").toReal() > 0.15);
            QVERIFY(surface.excluded);
            QVERIFY(surface.cleanCapture);
            QVERIFY(primaryRestored());
            DWORD affinity = WDA_NONE;
            QVERIFY(GetWindowDisplayAffinity(surface.frame, &affinity));
            QCOMPARE(affinity, DWORD(WDA_NONE));
            QCOMPARE(layer()->childItems().size(), 2);
            QVERIFY(horizontal ? layer()->x() < 0 && layer()->y() == 0 : layer()->y() < 0 && layer()->x() == 0);
            const auto *incoming = layer()->childItems().last();
            QCOMPARE(incoming->x(), horizontal ? layer()->width() : 0);
            QCOMPARE(incoming->y(), horizontal ? 0 : layer()->height());
            const auto pair = frame->grabWindow();
            auto sample = [&](double fraction) {
                const auto *clip = layer()->parentItem();
                return pair.pixelColor((clip->mapToScene({clip->width() * (horizontal ? fraction : 0.5),
                    clip->height() * (horizontal ? 0.5 : fraction)}) * frame->devicePixelRatio()).toPoint());
            };
            QCOMPARE(sample(0.05), QColor(Qt::magenta));
            QCOMPARE(sample(0.95), QColor(Qt::cyan));
            QCOMPARE(surface.secondaryGrabs, overlays.size());
            for (auto *overlay : overlays) {
                auto *other = overlay->property("workspaceLayer").value<QQuickItem *>();
                QVERIFY(other);
                QCOMPARE(other->property("progress"), layer()->property("progress"));
                QCOMPARE(other->childItems().size(), 1);
                const auto pixels = overlay->grabWindow();
                QCOMPARE(pixels.pixelColor(horizontal ? pixels.width()*0.05 : pixels.width()/2,
                    horizontal ? pixels.height()/2 : pixels.height()*0.05), QColor(Qt::blue));
                QCOMPARE(pixels.pixelColor(horizontal ? pixels.width()*0.95 : pixels.width()/2,
                    horizontal ? pixels.height()/2 : pixels.height()*0.95).alpha(), 0);
            }
            engine.evaluate("r.leftBar.workspaceRequested(1, 0)");
            QTRY_COMPARE(core.switches.size(), 2);
            QCOMPARE(core.switches.last(), 1);
            core.current = 1;
            emit core.stateChanged();
            QTRY_VERIFY(layer() && layer()->property("progress").toReal() > 0.15);
            QVERIFY(horizontal ? layer()->x() > 0 : layer()->y() > 0);
            QCOMPARE(layer()->childItems().size(), 2);
            QCOMPARE(layer()->childItems().last()->x(), horizontal ? -layer()->width() : 0);
            QCOMPARE(layer()->childItems().last()->y(), horizontal ? 0 : -layer()->height());
            QCOMPARE(surface.secondaryGrabs, 2 * overlays.size());
            for (auto *overlay : overlays) {
                auto *other = overlay->property("workspaceLayer").value<QQuickItem *>();
                QVERIFY(other && (horizontal ? other->x() > 0 : other->y() > 0));
                QCOMPARE(other->property("progress"), layer()->property("progress"));
                const auto pixels = overlay->grabWindow();
                QCOMPARE(pixels.pixelColor(horizontal ? pixels.width()*0.05 : pixels.width()/2,
                    horizontal ? pixels.height()/2 : pixels.height()*0.05).alpha(), 0);
            }
            QTRY_VERIFY(!layer());
            QVERIFY(overlaysIdle());
            engine.evaluate("r.leftBar.workspaceRequested(0, -1); r.leftBar.workspaceRequested(1, 0)");
            QVERIFY(!layer());
            QCOMPARE(core.switches.size(), 2);
        }
        engine.evaluate("r.leftBar.workspaceRequested(3, 0)");
        QTRY_VERIFY(!layer()); // no acknowledgement from Core
        QVERIFY(overlaysIdle());
        QCOMPARE(core.switches.size(), 3);
        surface.failIncoming = true;
        engine.evaluate("r.leftBar.workspaceRequested(2, 0)");
        QTRY_COMPARE(core.switches.size(), 4);
        core.current = 2;
        emit core.stateChanged();
        QTRY_VERIFY(layer() && layer()->x() < 0);
        QCOMPARE(layer()->childItems().size(), 1);
        QTRY_VERIFY(!layer());
        QVERIFY(overlaysIdle());
        QVERIFY(primaryRestored());
        DWORD affinity = WDA_NONE;
        QVERIFY(GetWindowDisplayAffinity(surface.frame, &affinity));
        QCOMPARE(affinity, DWORD(WDA_NONE));

        surface.failIncoming = false;
        surface.failSecondary = true;
        engine.evaluate("r.leftBar.workspaceRequested(1, 0)");
        QTRY_COMPARE(core.switches.size(), 5);
        core.current = 1;
        emit core.stateChanged();
        QTRY_VERIFY(layer() && layer()->childItems().size() == 2);
        QVERIFY(overlaysIdle());
        QTRY_VERIFY(!layer());

        surface.failSecondary = false;
        engine.evaluate("r.leftBar.workspaceRequested(2, 0)");
        QTRY_COMPARE(core.switches.size(), 6);
        core.fullscreen = true;
        emit core.fullscreenChanged();
        QTRY_VERIFY(!layer());
        QVERIFY(overlaysIdle());
        core.fullscreen = false;
        emit core.fullscreenChanged();
        QVERIFY(QTest::qWaitForWindowExposed(frame));
        auto *bar = qobject_cast<QWindow *>(root->property("leftBar").value<QObject *>());
        QVERIFY(bar);
        const auto barHwnd = reinterpret_cast<HWND>(bar->winId());
        QVERIFY(SetWindowDisplayAffinity(barHwnd, WDA_MONITOR));
        const auto restoreBar = qScopeGuard([barHwnd] { SetWindowDisplayAffinity(barHwnd, WDA_NONE); });
        engine.evaluate("r.leftBar.workspaceRequested(2, 0)");
        QVERIFY(!layer());
        QCOMPARE(core.switches.size(), 7);
        QVERIFY(GetWindowDisplayAffinity(surface.frame, &affinity));
        QCOMPARE(affinity, DWORD(WDA_NONE));
        QVERIFY(GetWindowDisplayAffinity(barHwnd, &affinity));
        QCOMPARE(affinity, DWORD(WDA_MONITOR));
    }

    void floatingPopupKeepsGapAndRoundedCorners() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *root = engine.rootObjects().first();
        auto *frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        auto *popup = qobject_cast<QQuickWindow *>(root->property("topRightNotif").value<QObject *>());
        engine.globalObject().setProperty("r", engine.newQObject(root));
        QVERIFY(frame && popup && QTest::qWaitForWindowExposed(frame));
        QVERIFY(QMetaObject::invokeMethod(popup, "enqueueTestNotification"));
        QTRY_COMPARE(frame->property("notifOpacity").toReal(), 1.0);
        core.config["notification_style"] = "floating";
        for (const auto *position : {"top_left", "top_center", "top_right", "center_left",
                                    "center_right", "bottom_left", "bottom_center", "bottom_right"}) {
            core.config["notification_position"] = position;
            emit core.presentationConfigChanged();
            QTest::qWait(300);
            QVERIFY(popup->isExposed());
            QCOMPARE(frame->property("notifWidth").toReal(), 0);
            QCOMPARE(frame->property("notifOpacity").toReal(), 0);
            QCOMPARE(popup->property("surfaceRadii").value<QVector4D>(), QVector4D(20,20,20,20));
            QVERIFY(engine.evaluate(R"((() => {
                const p = r.topRightNotif, m = p.screenMetrics, s = p.surfaceInsets
                return r.notificationRect.length === 1 && p.visualX >= s.left + 12 && p.visualY >= s.top + 12
                    && p.visualX + p.visualWidth <= m.width - s.right - 12
                    && p.visualY + p.visualHeight <= m.height - s.bottom - 12
            })())").toBool());
        }
        core.config["notification_style"] = "attached";
        emit core.presentationConfigChanged();
        QTRY_COMPARE(frame->property("notifOpacity").toReal(), 1.0);
    }

    void notificationBackdropTracksNativePopup() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto *root = engine.rootObjects().first();
        auto *frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        auto *popup = qobject_cast<QQuickWindow *>(root->property("topRightNotif").value<QObject *>());
        engine.globalObject().setProperty("r", engine.newQObject(root));
        QVERIFY(frame && popup && QTest::qWaitForWindowExposed(frame));
        QVERIFY(!engine.evaluate("r.topLyrics.visible = true; r.topLyrics.expanded = true").isError());
        auto cardAlpha = [&] {
            return popup->grabWindow().pixelColor(qRound(6 * popup->devicePixelRatio()),
                qRound(popup->height() * popup->devicePixelRatio() / 2)).alpha();
        };
        for (const auto *style : {"fade", "morph", "slide", "scale", "bounce"}) {
            core.config["notification_animation"] = style;
            emit core.presentationConfigChanged();
            int cycle = 0;
            for (const auto *position : {"top_left", "top_center", "top_right", "center_left",
                                        "center_right", "bottom_left", "bottom_center", "bottom_right"}) {
                core.config["notification_position"] = position;
                core.config["lyrics_position"] = position;
                emit core.presentationConfigChanged();
                // Ignore queued disconnected-IPC error toasts while exercising QML surfaces directly.
                const QSignalBlocker quiet(&core);
                QVERIFY(!engine.evaluate("r.topDrawer.expanded = true; r.rightOsd.showOsd('volume', 55, false, '55%')").isError());
                QVERIFY(QMetaObject::invokeMethod(popup, "enqueueTestNotification"));
                QTRY_VERIFY(popup->isExposed() && popup->property("revealProgress").toReal() == 1.0);
                QTest::qWait(300);
                RECT frameRect{}, popupRect{};
                QVERIFY(GetWindowRect(reinterpret_cast<HWND>(frame->winId()), &frameRect));
                QVERIFY(GetWindowRect(reinterpret_cast<HWND>(popup->winId()), &popupRect));
                const auto scale = frame->devicePixelRatio();
                QCOMPARE(popupRect.left, frameRect.left + qRound(popup->property("windowLocalX").toReal() * scale));
                QCOMPARE(popupRect.top, frameRect.top + qRound(popup->property("windowLocalY").toReal() * scale));
                const QPoint sample(qRound((popup->property("visualX").toReal() + popup->property("visualWidth").toReal() / 2) * scale),
                    qRound((popup->property("visualY").toReal() + popup->property("visualHeight").toReal() / 2) * scale));
                QTRY_VERIFY(cardAlpha() > 200);
                QTRY_VERIFY(frame->grabWindow().pixelColor(sample).alpha() < 10);
                QCOMPARE(frame->property("notifOpacity").toReal(), 1.0);
                if (cycle == 0) {
                    for (int state : {SW_HIDE, SW_MINIMIZE}) {
                        ShowWindow(reinterpret_cast<HWND>(frame->winId()), state);
                        QTRY_VERIFY(frame->isExposed() && !IsIconic(reinterpret_cast<HWND>(frame->winId())));
                        QTRY_VERIFY(cardAlpha() > 200);
                    }
                    frame->destroy();
                    frame->create();
                    frame->show();
                    QTRY_VERIFY(frame->isExposed());
                    QTRY_VERIFY(cardAlpha() > 200);
                }
                QVERIFY(!engine.evaluate("r.topDrawer.expanded = false; r.rightOsd.shown = false").isError());
                QVERIFY(popup->setProperty("pendingQueue", QVariantList{}));
                QVERIFY(QMetaObject::invokeMethod(popup, "closeCurrentPopup"));
                QTRY_VERIFY(!popup->isVisible());
                QTRY_VERIFY(frame->grabWindow().pixelColor(sample).alpha() < 10);
                QTest::qWait(280);
                ++cycle;
            }
        }
    }

    void foreignWindowCannotSplitPopupFromBackdrop() {
        WinSurfaceHelper surface;
        QWindow frame, popup;
        for (auto *window : {&frame, &popup}) {
            window->setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowStaysOnTopHint);
            window->setGeometry(40, 40, 120, 90);
            surface.configureShellWindow(window, true, false);
            window->show();
            QVERIFY(QTest::qWaitForWindowExposed(window));
        }
        surface.registerShellLayer(&frame, {}, "frame");
        for (const auto *role : {"notif_popup", "popout", "drawer", "launcher", "launchpad"}) {
            surface.registerShellLayer(&popup, {}, role);
            QTest::qWait(100);
            QProcess foreign;
            foreign.start(QCoreApplication::applicationFilePath(),
                {"--foreign-cover", QString::number(popup.winId())});
            QVERIFY(foreign.waitForReadyRead());
            const auto cover = reinterpret_cast<HWND>(foreign.readLine().trimmed().toULongLong());
            QVERIFY(IsWindow(cover));
            auto intact = [&] {
                HWND above = GetWindow(reinterpret_cast<HWND>(frame.winId()), GW_HWNDPREV);
                while (above && !IsWindowVisible(above)) above = GetWindow(above, GW_HWNDPREV);
                return above == reinterpret_cast<HWND>(popup.winId());
            };
            QTRY_VERIFY2_WITH_TIMEOUT(intact(), role, 2000);
            foreign.kill();
            QVERIFY(foreign.waitForFinished());
        }
    }

    void drawerLifecycle() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QVERIFY(!engine.rootObjects().isEmpty());
        auto root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto window = [root](const char *name) {
            return qobject_cast<QQuickWindow *>(root->property(name).value<QObject *>());
        };
        auto frame = window("screenFrame");
        QVERIFY(frame && QTest::qWaitForWindowExposed(frame));
        auto obstacles = [&engine] { return engine.evaluate("r.drawerRects(false).length").toInt(); };
        struct Panel { const char *name, *open, *close, *width; };
        const Panel panels[] = {
            {"topDrawer", "r.topDrawer.openOrToggleTab(1)", "r.topDrawer.expanded=false", "drawerWidth"},
            {"leftPopout", "r.leftPopout.openSectionFromHover('controls',270)", "r.leftPopout.close()", "leftPopoutWidth"},
            {"bottomLauncher", "r.bottomLauncher.openLauncher(false,true)", "r.bottomLauncher.closeLauncher()", "launcherWidth"},
            {"launchpadWin", "r.launchpadWin.openPad(false,true)", "r.launchpadWin.closePad()", "launchpadWidth"},
        };
        for (const auto &panel : panels) {
            auto w = window(panel.name);
            QVERIFY2(w, panel.name);
            auto width = [&] { return frame->property(panel.width).toReal(); };
            QVERIFY(!engine.evaluate(panel.open).isError());
            QTRY_VERIFY2(width() > 100 && obstacles() == 1, panel.name);
            QVERIFY(!engine.evaluate(panel.close).isError());
            QVERIFY(w->isVisible() && width() > 0);
            QVERIFY(!engine.evaluate(panel.open).isError());
            QTRY_VERIFY(width() >= w->width() - 1 && w->isExposed());
            const QPoint sample = (w->geometry().center() - frame->position()) * frame->devicePixelRatio();
            auto alpha = [&] { return frame->grabWindow().pixelColor(sample).alpha(); };
            QTRY_VERIFY(alpha() < 10);
            auto background = w->findChild<QQuickItem *>("surfaceBackground");
            QVERIFY(background);
            auto localAlpha = [&] {
                const auto p = background->mapToScene({6, background->height() / 2}) * w->devicePixelRatio();
                return w->grabWindow().pixelColor(p.toPoint()).alpha();
            };
            QTRY_VERIFY(localAlpha() > 100);
            QCOMPARE(obstacles(), 1);
            const auto handle = reinterpret_cast<HWND>(w->winId());
            ShowWindow(handle, SW_HIDE);
            QTRY_VERIFY(IsWindowVisible(handle) && w->isExposed());
            QVERIFY(core.setProperty("fullscreenActive", true));
            QCOMPARE(obstacles(), 0);
            QCOMPARE(width(), 0);
            QVERIFY(!w->isVisible());
            w->destroy();
            w->create();
            QVERIFY(core.setProperty("fullscreenActive", false));
            QTRY_VERIFY(w->isExposed() && frame->isExposed() && obstacles() == 1);
            QTRY_VERIFY(alpha() < 10 && localAlpha() > 100);
            QVERIFY(!w->close());
            QVERIFY(!engine.evaluate(panel.open).isError());
            QTRY_VERIFY2_WITH_TIMEOUT(w->isExposed() && width() > 100, panel.name, 2000);
            QVERIFY(!w->close());
            QTRY_VERIFY(!w->property("surfaceOpen").toBool());
            QVERIFY(!w->isVisible());
            QCOMPARE(width(), 0);
            QCOMPARE(obstacles(), 0);
            QTRY_VERIFY(alpha() < 10);
            QVERIFY(!engine.evaluate(panel.open).isError());
            QVERIFY(!engine.evaluate(panel.close).isError());
            QTRY_VERIFY(!w->isVisible() && width() == 0 && obstacles() == 0);
            QVERIFY(!engine.evaluate(panel.open).isError());
            QTRY_VERIFY(w->isExposed() && width() > 100);
            QTRY_VERIFY(alpha() < 10 && localAlpha() > 100);
            QVERIFY(!engine.evaluate(panel.close).isError());
            QTRY_VERIFY(!w->isVisible());
        }

        auto osd = window("rightOsd");
        auto notif = window("topRightNotif");
        auto bar = window("leftBar");
        QVERIFY(osd && notif && bar);
        emit core.osdTriggered("volume", 55, false, "55%");
        QTRY_VERIFY(frame->property("osdWidth").toReal() > 0);
        QVERIFY(!engine.evaluate("r.leftPopout.openOrToggle('controls',270)").isError());
        emit core.osdTriggered("volume", 56, false, "56%");
        QVERIFY(osd->property("shown").toBool());
        auto osdClear = [&] {
            return engine.evaluate(R"((function() {
                const p = r.rightOsd.placement;
                return r.popupObstacles.concat(r.drawerRects(true)).every(o =>
                    p.x + p.width <= o.x || o.x + o.width <= p.x ||
                    p.y + p.height <= o.y || o.y + o.height <= p.y);
            })())").toBool();
        };
        QTRY_VERIFY(osdClear());
        QVERIFY(!engine.evaluate("r.leftPopout.close()").isError());
        for (const auto section : {"bar_menu", "tray", "traffic", "notifs", "power", "clock", "weather", "crypto", "disk", "wallpaper", "widgets"}) {
            QVERIFY(!engine.evaluate(QString("r.leftPopout.openSectionFromHover('%1',270)").arg(section)).isError());
            emit core.osdTriggered("brightness", 73, false, "73%");
            QTRY_VERIFY(osd->isExposed() && osdClear());
            QTRY_VERIFY(osd->property("reveal").toReal() == 1.0);
            QCOMPARE(frame->property("osdX").toReal(), osd->property("visualX").toReal());
            QCOMPARE(frame->property("osdY").toReal(), osd->property("visualY").toReal());
            const auto rect = osd->property("placement").toMap();
            const QPoint sample = QPointF(rect.value("x").toReal() + rect.value("width").toReal() / 2,
                rect.value("y").toReal() + rect.value("height").toReal() / 2).toPoint() * frame->devicePixelRatio();
            QTRY_VERIFY(frame->grabWindow().pixelColor(sample).alpha() < 10);
            auto body = osd->findChild<QQuickItem *>("surfaceBackground");
            QVERIFY(body);
            QTRY_VERIFY(osd->grabWindow().pixelColor((body->mapToScene({6, body->height() / 2})
                * osd->devicePixelRatio()).toPoint()).alpha() > 100);
        }
        QVERIFY(!engine.evaluate("r.leftPopout.close()").isError());
        for (int i = 0; i < 3; ++i) {
            QVERIFY(!engine.evaluate("r.rightOsd.showOsd('volume',45,false,'45%')").isError());
            QTRY_VERIFY(frame->property("osdWidth").toReal() > 0 && osd->isExposed());
            osd->hide();
            QCOMPARE(frame->property("osdWidth").toReal(), 0);
            QCOMPARE(frame->property("osdHeight").toReal(), 0);
            osd->show();
            osd->close();
            QTRY_VERIFY(!osd->property("surfaceOpen").toBool());
            QVERIFY(!engine.evaluate("r.topRightNotif.enqueueTestNotification()").isError());
            QTRY_VERIFY(notif->isExposed() && notif->property("expanded").toBool()
                        && frame->property("notifOpacity").toReal() == 1.0);
            // Disconnected fixture actions also queue error toasts; isolate this native-close check.
            QVERIFY(notif->setProperty("pendingQueue", QVariantList{}));
            QVERIFY(!notif->close());
            QTRY_VERIFY(!notif->isVisible());
            QCOMPARE(frame->property("notifWidth").toReal(), 0);
            QCOMPARE(frame->property("notifHeight").toReal(), 0);
            QCOMPARE(frame->property("notifOpacity").toReal(), 0);
        }
        if (core.lowMemoryRenderLoop()) QTRY_VERIFY_WITH_TIMEOUT(!osd->isSceneGraphInitialized() && !notif->isSceneGraphInitialized(), 4000);

        auto tooltip = bar->findChild<QQuickWindow *>("barTooltipWindow");
        QVERIFY(tooltip && !tooltip->isVisible());
        auto tooltipBaseRect = [&engine]() {
            const auto doc = QJsonDocument::fromJson(
                engine.evaluate("JSON.stringify(r.leftBar.tooltipBaseRect)").toString().toUtf8());
            return doc.object().toVariantMap();
        };
        auto tooltipGap = [&]() {
            const auto rect = tooltipBaseRect();
            // Fixture screen origin is (0,0); bar QWindow x/y are screen-local here.
            const qreal bx = bar->x(), by = bar->y();
            const QString edge = core.edge;
            if (edge == QLatin1String("top"))
                return rect.value("y").toReal() - (by + bar->height());
            if (edge == QLatin1String("bottom"))
                return by - (rect.value("y").toReal() + rect.value("height").toReal());
            if (edge == QLatin1String("right"))
                return bx - (rect.value("x").toReal() + rect.value("width").toReal());
            return rect.value("x").toReal() - (bx + bar->width());
        };
        for (const auto edge : {"left", "right", "top", "bottom"}) {
            QVERIFY(core.setProperty("barPosition", edge));
            QTRY_VERIFY(bar->property("barEdge").toString() == QString::fromLatin1(edge));
            for (int cycle = 0; cycle < 2; ++cycle) {
                QVERIFY(bar->setProperty("tooltipText", "Tooltip fixture"));
                QVERIFY(bar->setProperty("tooltipShown", true));
                QTRY_VERIFY(tooltip->isExposed());
                QVERIFY(!tooltip->grabWindow().isNull());
                // Every bar orientation keeps the same 6px visual gap to the bar edge.
                QCOMPARE(qRound(tooltipGap()), 6);
                QVERIFY(bar->setProperty("tooltipShown", false));
                QTRY_VERIFY(!tooltip->isVisible());
                if (core.lowMemoryRenderLoop()) QTRY_VERIFY_WITH_TIMEOUT(!tooltip->isSceneGraphInitialized(), 4000);
                else QTest::qWait(300);
            }
        }
        QVERIFY(core.setProperty("barPosition", "left"));
        // Tooltip and notification dodge each other without overlapping on the primary screen.
        QVERIFY(bar->setProperty("tooltipText", "Tooltip fixture"));
        QVERIFY(bar->setProperty("tooltipShown", true));
        QTRY_VERIFY(tooltip->isExposed() && tooltipBaseRect().value("width").toReal() > 0);
        QVERIFY(!engine.evaluate("r.topRightNotif.enqueueTestNotification()").isError());
        QTRY_VERIFY(notif->isExposed() && notif->property("expanded").toBool());
        const auto notifRect = [&]() {
            return QRectF(notif->property("visualX").toReal(), notif->property("visualY").toReal(),
                          notif->property("visualWidth").toReal(), notif->property("visualHeight").toReal());
        };
        const auto tipBase = tooltipBaseRect();
        QTRY_VERIFY2(!notifRect().intersects(QRectF(tipBase.value("x").toReal(),
                tipBase.value("y").toReal(),
                tipBase.value("width").toReal(),
                tipBase.value("height").toReal())),
            "notification must dodge the active tooltip");
        QVERIFY(!notif->close());
        QTRY_VERIFY(!notif->isVisible());
        QVERIFY(bar->setProperty("tooltipShown", false));
        QTRY_VERIFY(!tooltip->isVisible());
        if (core.lowMemoryRenderLoop()) QTRY_VERIFY_WITH_TIMEOUT(!tooltip->isSceneGraphInitialized(), 4000);

        auto popout = window("leftPopout");
        QVERIFY(popout);
        auto insetRight = [popout](const char *name) {
            auto item = popout->findChild<QQuickItem *>(name);
            return item && item->width() > 0 &&
                qAbs(item->mapToScene({item->width(), 0}).x() - (popout->width() - 14)) <= 1;
        };
        QVERIFY(!engine.evaluate("r.leftPopout.openSectionFromHover('bar_menu', 270)").isError());
        QTRY_COMPARE(popout->property("reveal").toReal(), 1.0);
        QTRY_VERIFY(insetRight("taskManagerButton") && insetRight("popoutClose"));
        QVERIFY(!engine.evaluate("r.leftPopout.openSectionFromHover('power', 270)").isError());
        QTRY_VERIFY(insetRight("lockButton") && insetRight("exitShellButton") && insetRight("popoutClose"));
        QVERIFY(!engine.evaluate("r.leftPopout.openSectionFromHover('clock', 270)").isError());
        QQuickItem *grid = nullptr;
        QTRY_VERIFY((grid = popout->findChild<QQuickItem *>("calendarGrid")) != nullptr);
        QCOMPARE(popout->property("section").toString(), QStringLiteral("clock"));
        auto uniformDays = [grid] {
            const qreal dayWidth = (grid->width() - 6 * grid->property("columnSpacing").toReal()) / 7;
            int days = 0;
            for (auto cell : grid->childItems()) {
                if (!cell->property("isSelected").isValid()) continue;
                if (qAbs(cell->width() - dayWidth) > 1) return false;
                ++days;
            }
            return dayWidth > 0 && days >= 28;
        };
        QTRY_VERIFY(uniformDays());
        QWindow sibling;
        sibling.setFlags(Qt::Tool | Qt::FramelessWindowHint);
        sibling.setGeometry(-30000, -30000, 32, 32);
        sibling.show();
        for (int i = 0; i < 5; ++i) {
            QVERIFY(!engine.evaluate("r.leftPopout.openSectionFromHover('clock', 270)").isError());
            QTRY_VERIFY(popout->isActive() && !popout->property("justOpened").toBool());
            SetActiveWindow(reinterpret_cast<HWND>(sibling.winId()));
            QTRY_VERIFY(!popout->isActive() && !popout->isVisible() && obstacles() == 0);
            QCOMPARE(frame->property("leftPopoutWidth").toReal(), 0);
        }
        sibling.hide();

        auto peek = window("taskbarPeek");
        QVERIFY(peek);
        sibling.setIcon(QIcon(QPixmap::fromImage(QImage::fromHICON(LoadIcon(nullptr, IDI_APPLICATION)))));
        const QString showPeek = QStringLiteral(R"(r.taskbarPeek.showForGroup('[{"hwnd":%1,"title":"fixture"}]', 260))").arg(sibling.winId());
        for (int i = 0; i < 5; ++i) {
            QVERIFY(!engine.evaluate(showPeek).isError());
            QTRY_VERIFY(peek->isVisible() && peek->property("thumbReady").toBool());
            QVERIFY(core.setProperty("fullscreenActive", true));
            QVERIFY(!peek->property("shown").toBool());
            QVERIFY(!peek->property("thumbReady").toBool());
            QVERIFY(!engine.evaluate(showPeek).isError());
            QVERIFY(core.setProperty("fullscreenActive", false));
            QVERIFY(!peek->isVisible());
        }
    }

    void allDrawerBackgroundsSurviveWithoutFrame() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        QVERIFY(frame && QTest::qWaitForWindowExposed(frame));
        struct Panel { const char *name, *open, *close; };
        QVERIFY(!engine.evaluate("r.leftPopout.taskMenu = {windows: [{title:'Fixture'}], processes: [{title:'Fixture', canEnd:true}], recent: []}").isError());
        QList<Panel> panels{
            {"topDrawer", "r.topDrawer.openOrToggleTab(1)", "r.topDrawer.expanded=false"},
            {"bottomLauncher", "r.bottomLauncher.barTriggerHovered=true; r.bottomLauncher.openLauncher(false,true)", "r.bottomLauncher.closeLauncher()"},
            {"launchpadWin", "r.launchpadWin.barTriggerHovered=true; r.launchpadWin.openPad(false,true)", "r.launchpadWin.closePad()"},
            {"rightOsd", "r.rightOsd.showOsd('volume',55,false,'55%')", "r.rightOsd.shown=false"},
        };
        const QStringList sections{"clock", "controls", "notifs", "tray", "power", "widgets", "weather",
            "crypto", "disk", "traffic", "wallpaper", "bar_menu", "desktop_menu", "task_menu"};
        int cycle = 0;
        for (const auto edge : {"left", "right", "top", "bottom"}) {
            QVERIFY(core.setProperty("barPosition", edge));
            core.fillOpacity = QList<double>{0.35, 0.5, 0.94, 1.0}[cycle++];
            emit core.stateChanged();
            for (int i = 0; i < panels.size() + sections.size(); ++i) {
                const auto panel = i < panels.size() ? panels[i]
                    : Panel{"leftPopout", "", "r.leftPopout.close()"};
                const auto open = i < panels.size() ? QString::fromLatin1(panel.open)
                    : QString("r.leftPopout.barTriggerHovered=true; r.leftPopout.openSectionFromHover('%1',270)")
                        .arg(sections[i - panels.size()]);
                auto window = qobject_cast<QQuickWindow *>(root->property(panel.name).value<QObject *>());
                QVERIFY(window);
                // Keep disconnected fixture actions from enqueuing IPC-error notifications.
                QSignalBlocker quiet(&core);
                QVERIFY2(!engine.evaluate(open).isError(), qPrintable(open));
                QTRY_VERIFY(window->isExposed());
                if (i < panels.size()) {
                    QTest::qWait(70);
                    QVERIFY(!engine.evaluate(panel.close).isError());
                    QTest::qWait(40);
                    QVERIFY2(!engine.evaluate(open).isError(), qPrintable(open));
                }
                QTest::qWait(300);
                auto body = window->findChild<QQuickItem *>("surfaceBackground");
                QVERIFY2(body && body->width() > 12 && body->height() > 12, panel.name);
                auto alpha = [&] {
                    const auto image = window->grabWindow();
                    const auto p = (body->mapToScene({6, body->height() / 2}) * window->devicePixelRatio()).toPoint();
                    return image.rect().contains(p) ? image.pixelColor(p).alpha() : -1;
                };
                const int expected = qRound(core.fillOpacity * 255);
                QTRY_VERIFY2(qAbs(alpha() - expected) <= 3, panel.name);
                const auto radii = body->property("cornerRadii").value<QVector4D>();
                // Avoid the outer antialiasing texel when checking squared attachment corners.
                const QPointF corners[] = {{3, 3}, {body->width() - 3, 3},
                    {body->width() - 3, body->height() - 3}, {3, body->height() - 3}};
                const auto image = window->grabWindow();
                for (int corner = 0; corner < 4; ++corner) {
                    const auto pixel = (body->mapToScene(corners[corner]) * window->devicePixelRatio()).toPoint();
                    QVERIFY(image.rect().contains(pixel));
                    const auto detail = QString("%1 edge=%2 corner=%3 alpha=%4 expected=%5 radii=%6,%7,%8,%9 body=%10x%11 pixel=%12,%13")
                        .arg(panel.name).arg(edge).arg(corner).arg(image.pixelColor(pixel).alpha()).arg(expected)
                        .arg(radii.x()).arg(radii.y()).arg(radii.z()).arg(radii.w())
                        .arg(body->width()).arg(body->height()).arg(pixel.x()).arg(pixel.y()).toUtf8();
                    if (radii[corner] > 8) QVERIFY2(image.pixelColor(pixel).alpha() < 10, detail.constData());
                    else if (radii[corner] == 0) QVERIFY2(image.pixelColor(pixel).alpha() >= expected - 3, detail.constData());
                }
                const auto local = body->mapToScene({6, body->height() / 2});
                const auto sample = ((QPointF(window->position() - frame->position()) + local)
                    * frame->devicePixelRatio()).toPoint();
                QTRY_VERIFY2(frame->grabWindow().pixelColor(sample).alpha() < 10, panel.name);
                frame->hide();
                QVERIFY(!frame->isVisible());
                QTRY_VERIFY2(qAbs(alpha() - expected) <= 3, panel.name);
                frame->show();
                QVERIFY(QTest::qWaitForWindowExposed(frame));
                if (i < panels.size()) {
                    window->destroy();
                    window->create();
                    window->show();
                    QVERIFY(QTest::qWaitForWindowExposed(window));
                    QTRY_VERIFY2(qAbs(alpha() - expected) <= 3, panel.name);
                }
                QVERIFY(!engine.evaluate(panel.close).isError());
                QTRY_VERIFY(!window->property("surfaceOpen").toBool());
            }
        }
        qInfo() << "72 background cases: 4 edges, 4 alpha levels, 5 hosts and 14 popout sections; corners, frame hidden, reversed animations and recreated HWNDs";
    }

    void overlappingLocalBackgroundsKeepSingleOpacity() {
        DrawerCore core;
        core.fillOpacity = 0.5;
        core.config = {{"launchpad_mode", "drawer"}, {"launcher_position", "dashboard"}};
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto window = [root](const char *name) {
            return qobject_cast<QQuickWindow *>(root->property(name).value<QObject *>());
        };
        auto frame = window("screenFrame");
        QVERIFY(frame && QTest::qWaitForWindowExposed(frame));
        QSignalBlocker quiet(&core);
        const QString open[] = {"r.topDrawer.expanded=true", "r.bottomLauncher.barTriggerHovered=true; r.bottomLauncher.openLauncher(false,true)",
            "r.launchpadWin.barTriggerHovered=true; r.launchpadWin.openPad(false,true)"};
        const char *names[] = {"topDrawer", "bottomLauncher", "launchpadWin"};
        for (int count : {2, 3}) {
            for (int i = 0; i < count; ++i) {
                QVERIFY(!engine.evaluate(open[i]).isError());
                QTRY_VERIFY(window(names[i])->isExposed());
            }
            QTest::qWait(350);
            const auto point = frame->property("drawerBodyRect").toMap();
            const QPointF global(frame->x() + point.value("x").toReal() + 6,
                frame->y() + point.value("y").toReal() + 30);
            double combined = 0;
            for (int i = 0; i < count; ++i) {
                auto w = window(names[i]);
                const auto image = w->grabWindow();
                const auto pixel = ((global - QPointF(w->position())) * w->devicePixelRatio()).toPoint();
                QVERIFY(image.rect().contains(pixel));
                const double alpha = image.pixelColor(pixel).alphaF();
                combined = alpha + combined * (1 - alpha);
            }
            QVERIFY2(qAbs(combined - 0.5) < 0.02, qPrintable(QString::number(combined)));
            const auto frameImage = frame->grabWindow();
            const auto pixel = ((global - QPointF(frame->position())) * frame->devicePixelRatio()).toPoint();
            QVERIFY(frameImage.pixelColor(pixel).alpha() < 10);
        }
    }

    void osdAvoidsDrawersOnEveryEdge() {
        DrawerCore core;
        WinSurfaceHelper surface;
        QQmlApplicationEngine engine;
        engine.addImageProvider("appicon", new AppIconProvider());
        engine.rootContext()->setContextProperty("Core", &core);
        engine.rootContext()->setContextProperty("WinSurface", &surface);
        engine.loadFromModule("CelestiaUI", "Main");
        QCOMPARE(engine.rootObjects().size(), 1);
        auto root = engine.rootObjects().first();
        engine.globalObject().setProperty("r", engine.newQObject(root));
        auto frame = qobject_cast<QQuickWindow *>(root->property("screenFrame").value<QObject *>());
        auto osd = qobject_cast<QQuickWindow *>(root->property("rightOsd").value<QObject *>());
        QVERIFY(frame && osd);
        for (const auto edge : {"left", "right", "top", "bottom"}) {
            QVERIFY(core.setProperty("barPosition", edge));
            for (const auto section : {"bar_menu", "tray", "traffic", "notifs", "power", "controls"}) {
                QVERIFY(!engine.evaluate(QString("r.leftPopout.openSectionFromHover('%1',270)").arg(section)).isError());
                emit core.osdTriggered("mic", 64, false, "64%");
                QTRY_VERIFY(osd->isExposed() && osd->property("reveal").toReal() == 1.0);
                QTRY_VERIFY(engine.evaluate(R"((function() {
                    const p = r.rightOsd.placement;
                    return r.popupObstacles.concat(r.drawerRects(true)).every(o =>
                        p.x + p.width <= o.x || o.x + o.width <= p.x ||
                        p.y + p.height <= o.y || o.y + o.height <= p.y);
                })())").toBool());
                const auto rect = osd->property("placement").toMap();
                const QPoint sample = QPointF(rect.value("x").toReal() + rect.value("width").toReal() / 2,
                    rect.value("y").toReal() + rect.value("height").toReal() / 2).toPoint() * frame->devicePixelRatio();
                QTRY_VERIFY(frame->grabWindow().pixelColor(sample).alpha() < 10);
                auto body = osd->findChild<QQuickItem *>("surfaceBackground");
                QVERIFY(body);
                QTRY_VERIFY(osd->grabWindow().pixelColor((body->mapToScene({6, body->height() / 2})
                    * osd->devicePixelRatio()).toPoint()).alpha() > 100);
            }
        }
    }

    void nativeSurfaceChurn() {
        WinSurfaceHelper registry;
        QSignalSpy recreated(&registry, &WinSurfaceHelper::shellSurfaceCreated);
        auto counts = [] {
            HANDLE process = GetCurrentProcess();
            DWORD handles = 0;
            GetProcessHandleCount(process, &handles);
            return QList<DWORD>{GetGuiResources(process, GR_USEROBJECTS), GetGuiResources(process, GR_GDIOBJECTS), handles};
        };
        QList<DWORD> before;
        int thumbnails = 0;
        const int cycles = std::max(64, qEnvironmentVariableIntValue("CX1_SURFACE_CYCLES"));
        for (int cycle = 0; cycle <= cycles; ++cycle) {
            QCoreApplication::processEvents();
            QVERIFY(registry.registeredHwnds().isEmpty());
            if (cycle == 1) before = counts(); // Exclude one warmup cycle.
            QWindow probe;
            probe.setFlags(Qt::Tool | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus);
            registry.configureShellWindow(&probe, true, false);
            registry.registerShellLayer(&probe, "surface-probe-a", "frame");
            const HWND hwnd = reinterpret_cast<HWND>(probe.winId());
            QVERIFY(IsWindow(hwnd));
            QVERIFY(!probe.isVisible());
            QVERIFY(!probe.isActive());
            registry.registerShellLayer(&probe, "surface-probe-b", "frame");
            QCOMPARE(registry.registeredHwnds().size(), 1);
            registry.registerShellLayer(&probe, "surface-probe-b", "popout");
            QCOMPARE(registry.registeredHwnds().size(), 1);
            const bool noActivate = cycle % 2 == 0;
            registry.configureShellWindow(&probe, noActivate, false);
            QCOMPARE(bool(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & WS_EX_NOACTIVATE), noActivate);

            probe.destroy();
            registry.unregisterAppBar(&probe);
            registry.clearWindowThumbnail(&probe);
            QVERIFY(!probe.handle());
            QVERIFY(registry.registeredHwnds().isEmpty());
            probe.create();
            QTRY_COMPARE(recreated.count(), cycle + 1);
            const HWND restored = reinterpret_cast<HWND>(probe.winId());
            QCOMPARE(bool(GetWindowLongPtrW(restored, GWL_EXSTYLE) & WS_EX_NOACTIVATE), noActivate);
            QVERIFY(!IsWindowVisible(restored) && !probe.isActive());
            QCOMPARE(registry.registeredHwnds(), QVariantList{QVariant::fromValue<qulonglong>(probe.winId())});

            probe.destroy();
            probe.create();
            QWindow replacement;
            registry.registerShellLayer(&replacement, "surface-probe-b", "popout");
            QCoreApplication::processEvents();
            QCOMPARE(recreated.count(), cycle + 1);
            QVERIFY(!probe.property("_celestiaPopout").toBool());
            QCOMPARE(registry.registeredHwnds(), QVariantList{QVariant::fromValue<qulonglong>(replacement.winId())});

            QWindow widget;
            registry.configureDesktopWidget(&widget, false);
            MSG activate{reinterpret_cast<HWND>(widget.winId()), WM_MOUSEACTIVATE};
            qintptr result = 0;
            auto blocked = [&] { return registry.nativeEventFilter("windows_generic_MSG", &activate, &result); };
            QVERIFY(blocked());
            QCOMPARE(result, MA_NOACTIVATE);
            widget.destroy();
            QVERIFY(!blocked());
            widget.create();
            activate.hwnd = reinterpret_cast<HWND>(widget.winId());
            QTRY_VERIFY(blocked());
            if (cycle && registry.showWindowThumbnail(&replacement, widget.winId(), 0, 0, 32, 32))
                ++thumbnails;
            registry.setDesktopWidgetsEditMode(true);
            QVERIFY(!blocked());
            registry.setDesktopWidgetsEditMode(false);
            QVERIFY(blocked());
            widget.destroy();
            registry.unregisterDesktopWidget(&widget);
            QVERIFY(!widget.handle());
        }
        QCoreApplication::processEvents();
        QVERIFY(registry.registeredHwnds().isEmpty());
        const auto after = counts();
        qInfo() << cycles << "cycles, DWM registrations" << thumbnails << "USER/GDI/handles" << before << "->" << after;
        if (thumbnails) QCOMPARE(thumbnails, cycles);
        QVERIFY(before.first() && before.last() && after.first() && after.last());
        for (int i = 0; i < before.size(); ++i) QVERIFY(after[i] <= before[i] + 2);
    }
};

int main(int argc, char **argv) {
    if (argc == 3 && QByteArray(argv[1]) == "--foreign-cover") {
        const auto popup = reinterpret_cast<HWND>(QByteArray(argv[2]).toULongLong());
        HWND cover = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            L"STATIC", L"Backdrop regression fixture", WS_POPUP, 40, 40, 120, 90,
            nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        if (!cover || !SetWindowPos(cover, popup, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW)) return 1;
        const auto line = QByteArray::number(reinterpret_cast<quintptr>(cover)) + '\n';
        DWORD written = 0;
        if (!WriteFile(GetStdHandle(STD_OUTPUT_HANDLE), line.constData(), DWORD(line.size()), &written, nullptr)) return 1;
        MSG message;
        while (GetMessageW(&message, nullptr, 0, 0) > 0) DispatchMessageW(&message);
        return 0;
    }
    QGuiApplication app(argc, argv);
    app.setAttribute(Qt::AA_Use96Dpi, true);
    SurfaceTest test;
    return QTest::qExec(&test, argc, argv);
}
#include "surface_test.moc"
