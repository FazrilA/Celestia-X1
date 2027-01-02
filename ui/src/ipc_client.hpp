#pragma once

#include <QObject>
#include <QColor>
#include <QString>
#include <QVariantList>
#include <QVariantMap>
#include <QThread>
#include <QTimer>
#include <QMutex>
#include <atomic>
#include <deque>

#include <windows.h>

class IpcClient : public QObject {
    Q_OBJECT

    Q_PROPERTY(bool connected READ connected NOTIFY connectedChanged)
    Q_PROPERTY(QString version READ version NOTIFY stateChanged)
    Q_PROPERTY(int corePid READ corePid NOTIFY stateChanged)
    Q_PROPERTY(bool watchdogActive READ watchdogActive NOTIFY stateChanged)
    Q_PROPERTY(bool taskbarHidden READ taskbarHidden NOTIFY stateChanged)
    Q_PROPERTY(bool fullscreenActive READ fullscreenActive NOTIFY stateChanged)
    Q_PROPERTY(bool maximizedActive READ maximizedActive NOTIFY stateChanged)
    Q_PROPERTY(bool autostartEnabled READ autostartEnabled NOTIFY stateChanged)
    Q_PROPERTY(bool gamingLowUsage READ gamingLowUsage NOTIFY stateChanged)
    Q_PROPERTY(bool lowMemoryRenderLoop READ lowMemoryRenderLoop NOTIFY stateChanged)
    Q_PROPERTY(bool gamingModeActive READ gamingModeActive NOTIFY stateChanged)
    Q_PROPERTY(bool everythingAvailable READ everythingAvailable NOTIFY stateChanged)
    Q_PROPERTY(QString virtualDesktopBackend READ virtualDesktopBackend NOTIFY stateChanged)
    Q_PROPERTY(QString shellMode READ shellMode NOTIFY stateChanged)
    Q_PROPERTY(QString timeHm READ timeHm NOTIFY clockChanged)
    Q_PROPERTY(QString timeSec READ timeSec NOTIFY clockChanged)
    Q_PROPERTY(QString timeAmPm READ timeAmPm NOTIFY clockChanged)
    Q_PROPERTY(bool timeFormat12h READ timeFormat12h NOTIFY stateChanged)
    Q_PROPERTY(QString dateShort READ dateShort NOTIFY clockChanged)
    Q_PROPERTY(QString dateFull READ dateFull NOTIFY clockChanged)
    Q_PROPERTY(QString activeWindowTitle READ activeWindowTitle NOTIFY stateChanged)
    Q_PROPERTY(QString configWarning READ configWarning NOTIFY stateChanged)
    Q_PROPERTY(int barWidth READ barWidth NOTIFY stateChanged)
    Q_PROPERTY(QString barPosition READ barPosition NOTIFY stateChanged)
    Q_PROPERTY(QString drawerEdge READ drawerEdge NOTIFY stateChanged)
    Q_PROPERTY(double barFontScale READ barFontScale NOTIFY stateChanged)
    Q_PROPERTY(double barIconScale READ barIconScale NOTIFY stateChanged)
    Q_PROPERTY(QString barClockStyle READ barClockStyle NOTIFY stateChanged)
    Q_PROPERTY(QString barWidgetStyle READ barWidgetStyle NOTIFY stateChanged)
    Q_PROPERTY(bool reserveWorkArea READ reserveWorkArea NOTIFY stateChanged)
    Q_PROPERTY(bool borderEnabled READ borderEnabled NOTIFY stateChanged)
    Q_PROPERTY(int borderThickness READ borderThickness NOTIFY stateChanged)
    Q_PROPERTY(int innerRadius READ innerRadius NOTIFY stateChanged)
    Q_PROPERTY(QString frameStyle READ frameStyle NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap presentationConfig READ presentationConfig NOTIFY presentationConfigChanged)
    Q_PROPERTY(bool topDrawerEnabled READ topDrawerEnabled NOTIFY stateChanged)
    Q_PROPERTY(bool topHoverEnabled READ topHoverEnabled NOTIFY stateChanged)
    Q_PROPERTY(bool topHoverDisableMaximized READ topHoverDisableMaximized NOTIFY stateChanged)
    Q_PROPERTY(int hoverDelayMs READ hoverDelayMs NOTIFY stateChanged)
    Q_PROPERTY(QString drawerMediaStyle READ drawerMediaStyle NOTIFY stateChanged)
    Q_PROPERTY(bool barHoverPopout READ barHoverPopout NOTIFY stateChanged)
    Q_PROPERTY(double surfaceOpacity READ surfaceOpacity NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap palette READ palette NOTIFY stateChanged)
    Q_PROPERTY(QString paletteSource READ paletteSource NOTIFY stateChanged)
    Q_PROPERTY(bool darkMode READ darkMode NOTIFY stateChanged)
    Q_PROPERTY(QColor colorBackground READ colorBackground NOTIFY stateChanged)
    Q_PROPERTY(QColor colorSurface READ colorSurface NOTIFY stateChanged)
    Q_PROPERTY(QColor colorSurfaceContainer READ colorSurfaceContainer NOTIFY stateChanged)
    Q_PROPERTY(QColor colorSurfaceContainerHigh READ colorSurfaceContainerHigh NOTIFY stateChanged)
    Q_PROPERTY(QColor colorPrimary READ colorPrimary NOTIFY stateChanged)
    Q_PROPERTY(QColor colorOnPrimary READ colorOnPrimary NOTIFY stateChanged)
    Q_PROPERTY(QColor colorSecondary READ colorSecondary NOTIFY stateChanged)
    Q_PROPERTY(QColor colorOnSurface READ colorOnSurface NOTIFY stateChanged)
    Q_PROPERTY(QColor colorOnSurfaceVariant READ colorOnSurfaceVariant NOTIFY stateChanged)
    Q_PROPERTY(QColor colorOutline READ colorOutline NOTIFY stateChanged)
    Q_PROPERTY(QColor colorError READ colorError NOTIFY stateChanged)
    Q_PROPERTY(QVariantList desktops READ desktops NOTIFY stateChanged)
    Q_PROPERTY(int volumePercent READ volumePercent NOTIFY stateChanged)
    Q_PROPERTY(bool muted READ muted NOTIFY stateChanged)
    Q_PROPERTY(int batteryPercent READ batteryPercent NOTIFY stateChanged)
    Q_PROPERTY(bool batteryCharging READ batteryCharging NOTIFY stateChanged)
    Q_PROPERTY(bool hasBattery READ hasBattery NOTIFY stateChanged)
    Q_PROPERTY(bool networkConnected READ networkConnected NOTIFY stateChanged)
    Q_PROPERTY(QString networkLabel READ networkLabel NOTIFY stateChanged)
    Q_PROPERTY(QString networkType READ networkType NOTIFY stateChanged)
    Q_PROPERTY(bool hasMedia READ hasMedia NOTIFY mediaDetailsChanged)
    Q_PROPERTY(QString mediaTitle READ mediaTitle NOTIFY mediaDetailsChanged)
    Q_PROPERTY(QString mediaArtist READ mediaArtist NOTIFY mediaDetailsChanged)
    Q_PROPERTY(QString mediaApp READ mediaApp NOTIFY mediaDetailsChanged)
    Q_PROPERTY(bool mediaPlaying READ mediaPlaying NOTIFY mediaDetailsChanged)
    Q_PROPERTY(QString mediaThumbnailUrl READ mediaThumbnailUrl NOTIFY mediaDetailsChanged)
    Q_PROPERTY(qint64 mediaPositionMs READ mediaPositionMs NOTIFY mediaChanged)
    Q_PROPERTY(qint64 mediaDurationMs READ mediaDurationMs NOTIFY mediaDetailsChanged)
    Q_PROPERTY(int cpuPercent READ cpuPercent NOTIFY metricsChanged)
    Q_PROPERTY(double ramUsedGb READ ramUsedGb NOTIFY metricsChanged)
    Q_PROPERTY(double ramTotalGb READ ramTotalGb NOTIFY metricsChanged)
    Q_PROPERTY(int ramPercent READ ramPercent NOTIFY metricsChanged)
    Q_PROPERTY(double netDownKbps READ netDownKbps NOTIFY metricsChanged)
    Q_PROPERTY(double netUpKbps READ netUpKbps NOTIFY metricsChanged)
    Q_PROPERTY(QVariantList cpuHistory READ cpuHistory NOTIFY metricsChanged)
    Q_PROPERTY(QVariantList ramHistory READ ramHistory NOTIFY metricsChanged)
    Q_PROPERTY(int brightnessPercent READ brightnessPercent NOTIFY stateChanged)
    Q_PROPERTY(bool brightnessSupported READ brightnessSupported NOTIFY stateChanged)
    Q_PROPERTY(bool dndEnabled READ dndEnabled NOTIFY stateChanged)
    Q_PROPERTY(QVariantList audioSessions READ audioSessions NOTIFY stateChanged)
    Q_PROPERTY(bool wifiEnabled READ wifiEnabled NOTIFY stateChanged)
    Q_PROPERTY(QString wifiConnectedSsid READ wifiConnectedSsid NOTIFY stateChanged)
    Q_PROPERTY(QVariantList wifiNetworks READ wifiNetworks NOTIFY stateChanged)
    Q_PROPERTY(QString wifiStatus READ wifiStatus NOTIFY stateChanged)
    Q_PROPERTY(bool wifiBusy READ wifiBusy NOTIFY stateChanged)
    Q_PROPERTY(bool bluetoothEnabled READ bluetoothEnabled NOTIFY stateChanged)
    Q_PROPERTY(bool bluetoothSupported READ bluetoothSupported NOTIFY stateChanged)
    Q_PROPERTY(QString bluetoothConnectedName READ bluetoothConnectedName NOTIFY stateChanged)
    Q_PROPERTY(QVariantList bluetoothDevices READ bluetoothDevices NOTIFY bluetoothDevicesChanged)
    Q_PROPERTY(bool bluetoothBusy READ bluetoothBusy NOTIFY stateChanged)
    Q_PROPERTY(QString bluetoothMessage READ bluetoothMessage NOTIFY stateChanged)
    Q_PROPERTY(bool hotspotEnabled READ hotspotEnabled NOTIFY stateChanged)
    Q_PROPERTY(bool hotspotSupported READ hotspotSupported NOTIFY stateChanged)
    Q_PROPERTY(QVariant nightLightEnabled READ nightLightEnabled NOTIFY stateChanged)
    Q_PROPERTY(QString powerProfile READ powerProfile NOTIFY stateChanged)
    Q_PROPERTY(QString activePowerPlanName READ activePowerPlanName NOTIFY stateChanged)
    Q_PROPERTY(QVariantList powerPlans READ powerPlans NOTIFY stateChanged)
    Q_PROPERTY(int micVolumePercent READ micVolumePercent NOTIFY stateChanged)
    Q_PROPERTY(bool micMuted READ micMuted NOTIFY stateChanged)
    Q_PROPERTY(bool hasMic READ hasMic NOTIFY stateChanged)
    Q_PROPERTY(QVariantList outputDevices READ outputDevices NOTIFY stateChanged)
    Q_PROPERTY(QVariantList inputDevices READ inputDevices NOTIFY stateChanged)
    Q_PROPERTY(QVariantList notifications READ notifications NOTIFY notificationsChanged)
    Q_PROPERTY(bool notificationsAccessAllowed READ notificationsAccessAllowed NOTIFY stateChanged)
    Q_PROPERTY(QVariantList launchpadApps READ launchpadApps NOTIFY launchpadAppsChanged)
    Q_PROPERTY(QVariantMap visualizerConfig READ visualizerConfig NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap hotkeysConfig READ hotkeysConfig NOTIFY stateChanged)
    Q_PROPERTY(QVariantList hotkeyStatuses READ hotkeyStatuses NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap wallpaperConfig READ wallpaperConfig NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap wallpapers READ wallpapers NOTIFY stateChanged)
    Q_PROPERTY(QVariantList calendarEvents READ calendarEvents NOTIFY stateChanged)
    Q_PROPERTY(QVariantList runningAudioApps READ runningAudioApps NOTIFY runningAudioAppsChanged)
    Q_PROPERTY(QStringList visualizerWhitelist READ visualizerWhitelist NOTIFY stateChanged)
    Q_PROPERTY(QStringList lyricsWhitelist READ lyricsWhitelist NOTIFY stateChanged)
    Q_PROPERTY(bool widgetsEditMode READ widgetsEditMode NOTIFY stateChanged)
    Q_PROPERTY(QString widgetsDir READ widgetsDir NOTIFY stateChanged)
    Q_PROPERTY(QVariantList desktopWidgets READ desktopWidgets NOTIFY desktopWidgetsChanged)
    Q_PROPERTY(QVariantMap widgetDataMap READ widgetDataMap NOTIFY widgetDataMapChanged)
    Q_PROPERTY(QString clockStyle READ clockStyle NOTIFY stateChanged)
    Q_PROPERTY(QString mediaWidgetStyle READ mediaWidgetStyle NOTIFY stateChanged)
    Q_PROPERTY(QString systemWidgetStyle READ systemWidgetStyle NOTIFY stateChanged)
    Q_PROPERTY(QString widgetSurfaceMode READ widgetSurfaceMode NOTIFY stateChanged)
    Q_PROPERTY(bool clockAutoPlace READ clockAutoPlace NOTIFY stateChanged)
    Q_PROPERTY(bool clockSmoothAutoPlace READ clockSmoothAutoPlace NOTIFY stateChanged)
    Q_PROPERTY(int clockAutoPlaceDurationMs READ clockAutoPlaceDurationMs NOTIFY stateChanged)
    Q_PROPERTY(QString clockAutoPlaceEasing READ clockAutoPlaceEasing NOTIFY stateChanged)
    Q_PROPERTY(int clockAutoPlaceSensitivityPx READ clockAutoPlaceSensitivityPx NOTIFY stateChanged)
    Q_PROPERTY(double smartClockXNorm READ smartClockXNorm NOTIFY stateChanged)
    Q_PROPERTY(double smartClockYNorm READ smartClockYNorm NOTIFY stateChanged)
    Q_PROPERTY(bool smartClockOnLight READ smartClockOnLight NOTIFY stateChanged)
    Q_PROPERTY(bool lyricsHasLyrics READ lyricsHasLyrics NOTIFY lyricsContentChanged)
    Q_PROPERTY(QString lyricsCurrentLine READ lyricsCurrentLine NOTIFY lyricsProgressChanged)
    Q_PROPERTY(QString lyricsNextLine READ lyricsNextLine NOTIFY lyricsProgressChanged)
    Q_PROPERTY(int lyricsActiveIndex READ lyricsActiveIndex NOTIFY lyricsProgressChanged)
    Q_PROPERTY(double lyricsLineProgress READ lyricsLineProgress NOTIFY lyricsProgressChanged)
    Q_PROPERTY(qint64 lyricsLineStartMs READ lyricsLineStartMs NOTIFY lyricsProgressChanged)
    Q_PROPERTY(qint64 lyricsLineEndMs READ lyricsLineEndMs NOTIFY lyricsProgressChanged)
    Q_PROPERTY(QString lyricsSourceId READ lyricsSourceId NOTIFY lyricsContentChanged)
    Q_PROPERTY(QString lyricsSource READ lyricsSource NOTIFY lyricsContentChanged)
    Q_PROPERTY(QString lyricsOrigin READ lyricsOrigin NOTIFY lyricsContentChanged)
    Q_PROPERTY(bool lyricsHasManualFile READ lyricsHasManualFile NOTIFY lyricsContentChanged)
    Q_PROPERTY(QString lyricsManualDir READ lyricsManualDir NOTIFY lyricsContentChanged)
    Q_PROPERTY(int lyricsCacheCount READ lyricsCacheCount NOTIFY lyricsContentChanged)
    Q_PROPERTY(QString lyricsStatusNote READ lyricsStatusNote NOTIFY lyricsContentChanged)
    Q_PROPERTY(QVariantList lyricsAvailableSources READ lyricsAvailableSources NOTIFY lyricsContentChanged)
    Q_PROPERTY(QVariantList lyricsLines READ lyricsLines NOTIFY lyricsContentChanged)
    Q_PROPERTY(QVariantMap lyricsConfig READ lyricsConfig NOTIFY stateChanged)
    Q_PROPERTY(QStringList pinnedTrayApps READ pinnedTrayApps NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap widgetVisibility READ widgetVisibility NOTIFY stateChanged)
    Q_PROPERTY(QVariantList barLayout READ barLayout NOTIFY barLayoutChanged)
    Q_PROPERTY(QStringList configuredCryptoCoins READ configuredCryptoCoins NOTIFY stateChanged)
    Q_PROPERTY(QVariantList runningWindows READ runningWindows NOTIFY runningWindowsChanged)
    Q_PROPERTY(QVariantList trayApps READ trayApps NOTIFY trayAppsChanged)
    Q_PROPERTY(QVariantMap weather READ weather NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap crypto READ crypto NOTIFY cryptoChanged)
    Q_PROPERTY(QVariantList disks READ disks NOTIFY stateChanged)
    Q_PROPERTY(QString primaryDiskDrive READ primaryDiskDrive NOTIFY stateChanged)
    Q_PROPERTY(QVariantMap traffic READ traffic NOTIFY trafficChanged)
    Q_PROPERTY(QVariantMap internetUsage READ internetUsage NOTIFY internetUsageChanged)
    Q_PROPERTY(QVariantList launcherResults READ launcherResults NOTIFY launcherResultsChanged)
    Q_PROPERTY(bool appIndexRefreshing READ appIndexRefreshing NOTIFY appIndexStatusChanged)
    Q_PROPERTY(QString appIndexError READ appIndexError NOTIFY appIndexStatusChanged)
    Q_PROPERTY(QVariantList spectrumBars READ spectrumBars NOTIFY spectrumChanged)
    Q_PROPERTY(QString lastToast READ lastToast NOTIFY toastReceived)

public:
    explicit IpcClient(QObject *parent = nullptr);
    ~IpcClient() override;

    void start();
    void stop();

    bool connected() const { return m_connected; }
    QString version() const { return m_version; }
    int corePid() const { return m_corePid; }
    bool watchdogActive() const { return m_watchdogActive; }
    bool taskbarHidden() const { return m_taskbarHidden; }
    bool fullscreenActive() const { return m_fullscreenActive; }
    bool maximizedActive() const { return m_maximizedActive; }
    bool autostartEnabled() const { return m_autostartEnabled; }
    bool gamingLowUsage() const { return m_gamingLowUsage; }
    bool lowMemoryRenderLoop() const { return m_lowMemoryRenderLoop; }
    bool gamingModeActive() const { return m_gamingModeActive; }
    bool everythingAvailable() const { return m_everythingAvailable; }
    QString virtualDesktopBackend() const { return m_vdBackend; }
    QString shellMode() const { return m_shellMode; }
    QString timeHm() const { return m_timeHm; }
    QString timeSec() const { return m_timeSec; }
    QString timeAmPm() const { return m_timeAmPm; }
    bool timeFormat12h() const { return m_timeFormat12h; }
    QString dateShort() const { return m_dateShort; }
    QString dateFull() const { return m_dateFull; }
    QString activeWindowTitle() const { return m_activeWindowTitle; }
    QString configWarning() const { return m_configWarning; }
    int barWidth() const { return m_barWidth; }
    QString barPosition() const { return m_barPosition; }
    QString drawerEdge() const { return m_drawerEdge; }
    double barFontScale() const { return m_barFontScale; }
    double barIconScale() const { return m_barIconScale; }
    QString barClockStyle() const { return m_barClockStyle; }
    QString barWidgetStyle() const { return m_barWidgetStyle; }
    bool reserveWorkArea() const { return m_reserveWorkArea; }
    bool borderEnabled() const { return m_borderEnabled; }
    int borderThickness() const { return m_borderThickness; }
    int innerRadius() const { return m_innerRadius; }
    QString frameStyle() const { return m_frameStyle; }
    QVariantMap presentationConfig() const { return m_presentationConfig; }
    bool topDrawerEnabled() const { return m_topDrawerEnabled; }
    bool topHoverEnabled() const { return m_topHoverEnabled; }
    bool topHoverDisableMaximized() const { return m_topHoverDisableMaximized; }
    int hoverDelayMs() const { return m_hoverDelayMs; }
    QString drawerMediaStyle() const { return m_drawerMediaStyle; }
    bool barHoverPopout() const { return m_barHoverPopout; }
    double surfaceOpacity() const { return m_surfaceOpacity; }
    QVariantMap palette() const { return m_palette; }
    QString paletteSource() const { return m_paletteSource; }
    bool darkMode() const { return m_darkMode; }
    QColor colorBackground() const { return m_colorBackground; }
    QColor colorSurface() const { return m_colorSurface; }
    QColor colorSurfaceContainer() const { return m_colorSurfaceContainer; }
    QColor colorSurfaceContainerHigh() const { return m_colorSurfaceContainerHigh; }
    QColor colorPrimary() const { return m_colorPrimary; }
    QColor colorOnPrimary() const { return m_colorOnPrimary; }
    QColor colorSecondary() const { return m_colorSecondary; }
    QColor colorOnSurface() const { return m_colorOnSurface; }
    QColor colorOnSurfaceVariant() const { return m_colorOnSurfaceVariant; }
    QColor colorOutline() const { return m_colorOutline; }
    QColor colorError() const { return m_colorError; }
    QVariantList desktops() const { return m_desktops; }
    int volumePercent() const { return m_volumePercent; }
    bool muted() const { return m_muted; }
    int batteryPercent() const { return m_batteryPercent; }
    bool batteryCharging() const { return m_batteryCharging; }
    bool hasBattery() const { return m_hasBattery; }
    bool networkConnected() const { return m_networkConnected; }
    QString networkLabel() const { return m_networkLabel; }
    QString networkType() const { return m_networkType; }
    bool hasMedia() const { return m_hasMedia; }
    QString mediaTitle() const { return m_mediaTitle; }
    QString mediaArtist() const { return m_mediaArtist; }
    QString mediaApp() const { return m_mediaApp; }
    bool mediaPlaying() const { return m_mediaPlaying; }
    QString mediaThumbnailUrl() const { return m_mediaThumbnailUrl; }
    qint64 mediaPositionMs() const { return m_mediaPositionMs; }
    qint64 mediaDurationMs() const { return m_mediaDurationMs; }
    int cpuPercent() const { return m_cpuPercent; }
    double ramUsedGb() const { return m_ramUsedGb; }
    double ramTotalGb() const { return m_ramTotalGb; }
    int ramPercent() const { return m_ramPercent; }
    double netDownKbps() const { return m_netDownKbps; }
    double netUpKbps() const { return m_netUpKbps; }
    QVariantList cpuHistory() const { return m_cpuHistory; }
    QVariantList ramHistory() const { return m_ramHistory; }
    int brightnessPercent() const { return m_brightnessPercent; }
    bool brightnessSupported() const { return m_brightnessSupported; }
    bool dndEnabled() const { return m_dndEnabled; }
    QVariantList audioSessions() const { return m_audioSessions; }
    bool wifiEnabled() const { return m_wifiEnabled; }
    QString wifiConnectedSsid() const { return m_wifiConnectedSsid; }
    QVariantList wifiNetworks() const { return m_wifiNetworks; }
    QString wifiStatus() const { return m_wifiFeedback.isEmpty() ? m_wifiStatus : m_wifiFeedback; }
    bool wifiBusy() const { return m_wifiBusy || m_wifiJoining; }
    bool bluetoothEnabled() const { return m_bluetoothEnabled; }
    bool bluetoothSupported() const { return m_bluetoothSupported; }
    QString bluetoothConnectedName() const { return m_bluetoothConnectedName; }
    QVariantList bluetoothDevices() const { return m_bluetoothDevices; }
    bool bluetoothBusy() const { return m_bluetoothBusy; }
    QString bluetoothMessage() const { return m_bluetoothMessage; }
    bool hotspotEnabled() const { return m_hotspotEnabled; }
    bool hotspotSupported() const { return m_hotspotSupported; }
    QVariant nightLightEnabled() const { return m_nightLightEnabled; }
    QString powerProfile() const { return m_powerProfile; }
    QString activePowerPlanName() const { return m_activePowerPlanName; }
    QVariantList powerPlans() const { return m_powerPlans; }
    int micVolumePercent() const { return m_micVolumePercent; }
    bool micMuted() const { return m_micMuted; }
    bool hasMic() const { return m_hasMic; }
    QVariantList outputDevices() const { return m_outputDevices; }
    QVariantList inputDevices() const { return m_inputDevices; }
    QVariantList notifications() const { return m_notifications; }
    bool notificationsAccessAllowed() const { return m_notificationsAccessAllowed; }
    QVariantList launchpadApps() const { return m_launchpadApps; }
    QVariantMap visualizerConfig() const { return m_visualizerConfig; }
    QVariantMap hotkeysConfig() const { return m_hotkeysConfig; }
    QVariantList hotkeyStatuses() const { return m_hotkeyStatuses; }
    QVariantMap wallpaperConfig() const { return m_wallpaperConfig; }
    QVariantMap wallpapers() const { return m_wallpapers; }
    QVariantList calendarEvents() const { return m_calendarEvents; }
    QVariantList runningAudioApps() const { return m_runningAudioApps; }
    QStringList visualizerWhitelist() const { return m_visualizerWhitelist; }
    QStringList lyricsWhitelist() const { return m_lyricsWhitelist; }
    bool widgetsEditMode() const { return m_widgetsEditMode; }
    QString widgetsDir() const { return m_widgetsDir; }
    QVariantList desktopWidgets() const { return m_desktopWidgets; }
    QVariantMap widgetDataMap() const { return m_widgetDataMap; }
    QString clockStyle() const { return m_clockStyle; }
    QString mediaWidgetStyle() const { return m_mediaWidgetStyle; }
    QString systemWidgetStyle() const { return m_systemWidgetStyle; }
    QString widgetSurfaceMode() const { return m_widgetSurfaceMode; }
    bool clockAutoPlace() const { return m_clockAutoPlace; }
    bool clockSmoothAutoPlace() const { return m_clockSmoothAutoPlace; }
    int clockAutoPlaceDurationMs() const { return m_clockAutoPlaceDurationMs; }
    QString clockAutoPlaceEasing() const { return m_clockAutoPlaceEasing; }
    int clockAutoPlaceSensitivityPx() const { return m_clockAutoPlaceSensitivityPx; }
    double smartClockXNorm() const { return m_smartClockXNorm; }
    double smartClockYNorm() const { return m_smartClockYNorm; }
    bool smartClockOnLight() const { return m_smartClockOnLight; }
    bool lyricsHasLyrics() const { return m_lyricsHasLyrics; }
    QString lyricsCurrentLine() const { return m_lyricsCurrentLine; }
    QString lyricsNextLine() const { return m_lyricsNextLine; }
    int lyricsActiveIndex() const { return m_lyricsActiveIndex; }
    double lyricsLineProgress() const { return m_lyricsLineProgress; }
    qint64 lyricsLineStartMs() const { return m_lyricsLineStartMs; }
    qint64 lyricsLineEndMs() const { return m_lyricsLineEndMs; }
    QString lyricsSourceId() const { return m_lyricsSourceId; }
    QString lyricsSource() const { return m_lyricsSource; }
    QString lyricsOrigin() const { return m_lyricsOrigin; }
    bool lyricsHasManualFile() const { return m_lyricsHasManualFile; }
    QString lyricsManualDir() const { return m_lyricsManualDir; }
    int lyricsCacheCount() const { return m_lyricsCacheCount; }
    QString lyricsStatusNote() const { return m_lyricsStatusNote; }
    QVariantList lyricsAvailableSources() const { return m_lyricsAvailableSources; }
    QVariantList lyricsLines() const { return m_lyricsLines; }
    QVariantMap lyricsConfig() const { return m_lyricsConfig; }
    QStringList pinnedTrayApps() const { return m_pinnedTrayApps; }
    QVariantMap widgetVisibility() const { return m_widgetVisibility; }
    QVariantList barLayout() const { return m_barLayout; }
    QStringList configuredCryptoCoins() const { return m_configuredCryptoCoins; }
    QVariantList runningWindows() const { return m_runningWindows; }
    QVariantList trayApps() const { return m_trayApps; }
    QVariantMap weather() const { return m_weather; }
    QVariantMap crypto() const { return m_crypto; }
    QVariantList disks() const { return m_disks; }
    QString primaryDiskDrive() const { return m_primaryDiskDrive; }
    QVariantMap traffic() const { return m_traffic; }
    QVariantMap internetUsage() const { return m_internetUsage; }
    QVariantList launcherResults() const { return m_launcherResults; }
    bool appIndexRefreshing() const { return m_appIndexRefreshing; }
    QString appIndexError() const { return m_appIndexError; }
    QVariantList spectrumBars() const { return m_spectrumBars; }
    QString lastToast() const { return m_lastToast; }

    Q_INVOKABLE void pinShellWindows(const QVariantList &hwnds);
    Q_INVOKABLE void setShellMode(const QString &mode);
    Q_INVOKABLE void setAutostart(bool enabled);
    Q_INVOKABLE void setGamingLowUsage(bool enabled);
    Q_INVOKABLE void setLowMemoryRenderLoop(bool enabled);
    Q_INVOKABLE void setTopDrawerHoverConfig(bool hoverEnabled, bool disableWhenMaximized);
    Q_INVOKABLE void setFrameStyle(const QString &style);
    Q_INVOKABLE void updatePresentationConfig(const QVariantMap &patch);
    Q_INVOKABLE void setDrawerMediaStyle(const QString &style);
    Q_INVOKABLE void setBarHoverPopout(bool enabled);
    Q_INVOKABLE void setTimeFormat12h(bool use12h);
    Q_INVOKABLE void updateBarAppearance(
        const QString &position,
        const QString &drawerEdge,
        int width,
        double fontScale,
        double iconScale,
        const QString &clockStyle,
        const QString &widgetStyle
    );
    Q_INVOKABLE void setDarkMode(bool dark);
    Q_INVOKABLE void setSurfaceOpacity(double opacity);
    Q_INVOKABLE void switchDesktop(int index);
    Q_INVOKABLE void moveRunningAppToDesktop(const QString &groupKey, int index);
    Q_INVOKABLE void cycleDesktop(int delta);
    Q_INVOKABLE void renameDesktop(int index, const QString &name);
    Q_INVOKABLE void deleteDesktop(int index);
    Q_INVOKABLE void setVolume(int percent);
    Q_INVOKABLE void adjustVolume(int delta);
    Q_INVOKABLE void toggleMute();
    Q_INVOKABLE void setAppVolume(int pid, int percent);
    Q_INVOKABLE void toggleAppMute(int pid);
    Q_INVOKABLE void setBrightness(int percent);
    Q_INVOKABLE void toggleDnd();
    Q_INVOKABLE void toggleWifi();
    Q_INVOKABLE void refreshWifi();
    Q_INVOKABLE void connectWifi(const QString &ssid, bool manual = false, bool open = false);
    Q_INVOKABLE QString wifiInputError(const QString &ssid, const QString &password) const;
    Q_INVOKABLE virtual void joinPersonalWifi(const QString &ssid, bool hidden, const QString &password);
    Q_INVOKABLE void disconnectWifi();
    Q_INVOKABLE void toggleBluetooth();
    Q_INVOKABLE void refreshBluetooth();
    Q_INVOKABLE void scanBluetooth();
    Q_INVOKABLE void pairBluetooth(const QString &address);
    Q_INVOKABLE void connectBluetooth(const QString &address, const QVariant &connect = QVariant());
    Q_INVOKABLE void toggleHotspot();
    Q_INVOKABLE void toggleNightLight();
    Q_INVOKABLE void activateMagnifier();
    Q_INVOKABLE void cyclePowerProfile();
    Q_INVOKABLE void setPowerPlan(const QString &guid);
    Q_INVOKABLE void setMicVolume(int percent);
    Q_INVOKABLE void toggleMicMute();
    Q_INVOKABLE void setDefaultAudioDevice(const QString &deviceId, bool isInput);
    Q_INVOKABLE void addCalendarEvent(const QString &date, const QString &title, const QString &timeHm);
    Q_INVOKABLE void deleteCalendarEvent(qint64 id);
    Q_INVOKABLE void addVisualizerWhitelist(const QString &app);
    Q_INVOKABLE void removeVisualizerWhitelist(const QString &app);
    Q_INVOKABLE void addLyricsWhitelist(const QString &app);
    Q_INVOKABLE void removeLyricsWhitelist(const QString &app);
    Q_INVOKABLE void setWidgetsEditMode(bool enabled);
    Q_INVOKABLE void setWidgetEnabled(const QString &id, bool enabled);
    Q_INVOKABLE void moveWidget(const QString &id, int x, int y);
    Q_INVOKABLE void resizeWidget(const QString &id, double scale);
    Q_INVOKABLE void resetWidgetPositions();
    Q_INVOKABLE void reloadWidgets();
    Q_INVOKABLE void openWidgetsDir();
    Q_INVOKABLE void setClockStyle(const QString &style);
    Q_INVOKABLE void setWidgetStyle(const QString &target, const QString &style);
    Q_INVOKABLE void setClockAutoPlace(bool enabled);
    Q_INVOKABLE void updateClockAnimConfig(bool smooth, int durationMs, const QString &easing, int sensitivityPx);
    Q_INVOKABLE void moveRunningApp(const QString &groupKey, const QString &targetKey);
    Q_INVOKABLE void activateWindow(qulonglong hwnd);
    Q_INVOKABLE void closeWindow(qulonglong hwnd);
    Q_INVOKABLE void closeWindowChecked(qulonglong hwnd, uint pid, const QString &exePath, const QString &processCreated);
    Q_INVOKABLE void activateTrayApp(qulonglong hwnd, int pid);
    Q_INVOKABLE void trayIconAction(const QString &id, const QString &button);
    Q_INVOKABLE void togglePinTrayApp(const QString &appKey);
    Q_INVOKABLE void movePinnedTrayApp(const QString &appKey, int delta);
    Q_INVOKABLE void refreshTrayIcons();
    Q_INVOKABLE void refreshWeather();
    Q_INVOKABLE void setWeatherLocation(const QString &location);
    Q_INVOKABLE void cycleCryptoCoin(int delta);
    Q_INVOKABLE void selectCryptoCoin(int index);
    Q_INVOKABLE void toggleCryptoCurrency();
    Q_INVOKABLE void requestCryptoChart(const QString &coinId, int days);
    Q_INVOKABLE void refreshCrypto();
    Q_INVOKABLE void addCryptoCoin(const QString &coin);
    Q_INVOKABLE void removeCryptoCoin(const QString &coinId);
    Q_INVOKABLE void setWidgetVisibility(const QString &key, bool visible);
    Q_INVOKABLE void setBarWidgetSection(const QString &id, const QString &section);
    Q_INVOKABLE void moveBarWidget(const QString &id, int delta);
    Q_INVOKABLE void reorderBarWidget(const QString &id, const QString &target);
    Q_INVOKABLE void resetBarLayout();
    Q_INVOKABLE void openDrivePath(const QString &letter);
    Q_INVOKABLE void setPrimaryDiskDrive(const QString &letter);
    Q_INVOKABLE void resetTrafficSession();
    Q_INVOKABLE void watchInternetUsage(int days);
    Q_INVOKABLE bool startUsageHelper();
    Q_INVOKABLE int clearUsageHistory();
    Q_INVOKABLE void selectLyricsSource(const QString &sourceId);
    Q_INVOKABLE void refreshLyrics();
    Q_INVOKABLE void clearLyricsCache();
    Q_INVOKABLE void openManualLyricsDir();
    Q_INVOKABLE void importManualLyrics(const QString &filePath);
    Q_INVOKABLE void deleteManualLyrics();
    Q_INVOKABLE void updateLyricsConfig(const QVariantMap &cfg);
    Q_INVOKABLE QStringList systemFontFamilies() const;
    Q_INVOKABLE void clearNotifications();
    Q_INVOKABLE void dismissNotification(qulonglong id);
    Q_INVOKABLE void activateNotification(qulonglong id);
    Q_INVOKABLE void replyNotification(qulonglong id, const QString &inputId, const QString &text, const QString &arguments);
    Q_INVOKABLE void actionNotification(qulonglong id, const QString &arguments, const QString &activationType);
    Q_INVOKABLE void refreshNotifications();
    Q_INVOKABLE void testNotification();
    Q_INVOKABLE void testReminderSound();
    Q_INVOKABLE void launchLaunchpadApp(const QString &path);
    Q_INVOKABLE void addLaunchpadApp(const QString &title, const QString &path, const QString &icon, const QString &group);
    Q_INVOKABLE void updateLaunchpadApp(qulonglong id, const QString &title, const QString &path, const QString &icon, const QString &group);
    Q_INVOKABLE void importYasbLaunchpad();
    Q_INVOKABLE void moveLaunchpadApp(const QVariantList &ids);
    Q_INVOKABLE void removeLaunchpadApp(qulonglong id);
    Q_INVOKABLE void openLaunchpadDir();
    Q_INVOKABLE void updateVisualizerConfig(const QVariantMap &cfg);
    Q_INVOKABLE void updateHotkeysConfig(const QVariantMap &cfg);
    Q_INVOKABLE void setWallpaperFolder(const QString &folder);
    Q_INVOKABLE void selectWallpaper(const QString &path);
    Q_INVOKABLE void cycleWallpaper(int delta);
    Q_INVOKABLE void randomWallpaper();
    Q_INVOKABLE void updateWallpaperConfig(const QVariantMap &cfg);
    Q_INVOKABLE void refreshWallpapers();
    Q_INVOKABLE void openSystemSettings(const QString &uri);
    Q_INVOKABLE void searchApps(const QString &query);
    Q_INVOKABLE void refreshApps();
    Q_INVOKABLE void launchApp(const QString &path);
    Q_INVOKABLE void launchAppAdmin(const QString &path);
    Q_INVOKABLE void openFileLocation(const QString &path);
    Q_INVOKABLE void copyFilePath(const QString &path);
    Q_INVOKABLE void copyFile(const QString &path);
    Q_INVOKABLE void mediaAction(const QString &action);
    Q_INVOKABLE void mediaSeek(qint64 positionMs);
    Q_INVOKABLE void setDashboardOpen(bool open);
    Q_INVOKABLE void setDashboardTab(int tab);
    Q_INVOKABLE void setPopoutState(bool open, const QString &section);
    Q_INVOKABLE void refreshWallpaperTheme();
    Q_INVOKABLE void reloadConfig();
    Q_INVOKABLE void powerAction(const QString &action);
    Q_INVOKABLE void triggerRescue();
    Q_INVOKABLE void restartShell();
    Q_INVOKABLE void quitShell();

signals:
    void runningAudioAppsChanged();
    void connectedChanged();
    void internetUsageChanged();
    void usageClearFinished(int requestId, bool success);
    void stateChanged();
    void presentationConfigChanged();
    void bluetoothDevicesChanged();
    void launchpadAppsChanged();
    void notificationsChanged();
    void runningWindowsChanged();
    void trayAppsChanged();
    void cryptoChanged();
    void mediaDetailsChanged();
    void mediaChanged();
    void lyricsProgressChanged();
    void lyricsContentChanged();
    void layoutConfigChanged();
    void toggleLauncherRequested();
    void shortcutTriggered(const QString &action);
    void launcherResultsChanged();
    void appIndexStatusChanged();
    void desktopWidgetsChanged();
    void widgetDataMapChanged();
    void barLayoutChanged();
    void clockChanged();
    void metricsChanged();
    void trafficChanged();
    void perfChanged();
    void osdTriggered(const QString &kind, int value, bool muted, const QString &label);
    void spectrumChanged();
    void toastReceived(const QString &level, const QString &message);
    void testNotificationRequested();
    void shutdownRequested();

private:
    friend class IpcClientTest;
    IpcClient(const QString &pipeName, QObject *parent);
    void readerLoop();
    void reportSendError();
    // Success means accepted by this connection's queue, not acknowledged by Core.
    bool sendJsonLine(const QByteArray &jsonLine);
    void sendAppCommand(const QJsonObject &command);
    enum class MediaChange { None, Position, Details };
    MediaChange updateMedia(const QVariantMap &media);
    void applySnapshot(const QVariantMap &stateMap);
    void applyMediaLyricsUpdate(const QVariantMap &mediaMap, const QVariantMap &lyricsMap);
    void applyPerfUpdate(const QVariantMap &perfMap, const QVariantMap &trafficMap);
    void updateLocalClock();

    std::atomic<bool> m_running{false};
    QThread *m_workerThread{nullptr};
    QTimer m_clockTimer;

    QMutex m_pipeMutex;
    const QString m_pipeName;
    HANDLE m_pipe{INVALID_HANDLE_VALUE};
    HANDLE m_stopEvent{nullptr};
    HANDLE m_outboundEvent{nullptr};
    std::deque<QByteArray> m_outbound;
    qsizetype m_outboundBytes{0};
    std::atomic<bool> m_sendErrorPending{false};

    bool m_connected{false};
    QString m_version{QStringLiteral("0.1.0")};
    int m_corePid{0};
    bool m_watchdogActive{false};
    bool m_taskbarHidden{false};
    bool m_fullscreenActive{false};
    bool m_maximizedActive{false};
    bool m_autostartEnabled{false};
    bool m_gamingLowUsage{true};
    bool m_lowMemoryRenderLoop{false};
    bool m_gamingModeActive{false};
    bool m_everythingAvailable{false};
    QString m_vdBackend{QStringLiteral("Win11 Native COM")};
    QString m_shellMode{QStringLiteral("safe_companion")};
    QString m_timeHm{QStringLiteral("--:--")};
    QString m_timeSec{QStringLiteral("00")};
    QString m_timeAmPm;
    bool m_timeFormat12h{false};
    QString m_dateShort{QStringLiteral("Celestia-X1")};
    QString m_dateFull{QStringLiteral("Celestia-X1")};
    QString m_activeWindowTitle{QStringLiteral("Desktop")};
    QString m_configWarning;
    int m_barWidth{52};
    QString m_barPosition{QStringLiteral("left")};
    QString m_drawerEdge{QStringLiteral("auto")};
    double m_barFontScale{1.0};
    double m_barIconScale{1.0};
    QString m_barClockStyle{QStringLiteral("stacked")};
    QString m_barWidgetStyle{QStringLiteral("filled")};
    bool m_reserveWorkArea{false};
    bool m_borderEnabled{true};
    int m_borderThickness{8};
    int m_innerRadius{20};
    QString m_frameStyle{QStringLiteral("full")};
    QVariantMap m_presentationConfig;
    bool m_topDrawerEnabled{true};
    bool m_topHoverEnabled{true};
    bool m_topHoverDisableMaximized{true};
    int m_hoverDelayMs{180};
    QString m_drawerMediaStyle{QStringLiteral("default")};
    bool m_barHoverPopout{false};
    double m_surfaceOpacity{0.94};
    QVariantMap m_palette;
    QString m_paletteSource{QStringLiteral("Default")};
    bool m_darkMode{true};
    QColor m_colorBackground{QStringLiteral("#111318")};
    QColor m_colorSurface{QStringLiteral("#151821")};
    QColor m_colorSurfaceContainer{QStringLiteral("#202430")};
    QColor m_colorSurfaceContainerHigh{QStringLiteral("#2C3242")};
    QColor m_colorPrimary{QStringLiteral("#4C72B8")};
    QColor m_colorOnPrimary{QStringLiteral("#FFFFFF")};
    QColor m_colorSecondary{QStringLiteral("#BEC6DC")};
    QColor m_colorOnSurface{QStringLiteral("#FFFFFF")};
    QColor m_colorOnSurfaceVariant{QStringLiteral("#DCE2EE")};
    QColor m_colorOutline{QStringLiteral("#4B5368")};
    QColor m_colorError{QStringLiteral("#FF8A85")};
    QVariantList m_desktops;
    int m_volumePercent{50};
    bool m_muted{false};
    int m_batteryPercent{100};
    bool m_batteryCharging{true};
    bool m_hasBattery{false};
    bool m_networkConnected{true};
    QString m_networkLabel{QStringLiteral("Online")};
    QString m_networkType{QStringLiteral("ethernet")};
    bool m_hasMedia{false};
    QString m_mediaTitle;
    QString m_mediaArtist;
    QString m_mediaApp;
    bool m_mediaPlaying{false};
    QString m_mediaThumbnailPath;
    QString m_mediaThumbnailUrl;
    qint64 m_mediaPositionMs{0};
    qint64 m_mediaDurationMs{0};
    int m_cpuPercent{0};
    double m_ramUsedGb{0.0};
    double m_ramTotalGb{0.0};
    int m_ramPercent{0};
    double m_netDownKbps{0.0};
    double m_netUpKbps{0.0};
    QVariantList m_cpuHistory;
    QVariantList m_ramHistory;
    int m_brightnessPercent{75};
    bool m_brightnessSupported{false};
    bool m_dndEnabled{false};
    QVariantList m_audioSessions;
    bool m_wifiEnabled{true};
    QString m_wifiConnectedSsid;
    QVariantList m_wifiNetworks;
    QString m_wifiStatus;
    QString m_wifiFeedback;
    bool m_wifiJoining{false};
    bool m_wifiBusy{false};
    bool m_bluetoothEnabled{false};
    bool m_bluetoothSupported{false};
    QString m_bluetoothConnectedName;
    QVariantList m_bluetoothDevices;
    bool m_bluetoothBusy{false};
    QString m_bluetoothMessage;
    bool m_hotspotEnabled{false};
    bool m_hotspotSupported{false};
    QVariant m_nightLightEnabled;
    QString m_powerProfile{QStringLiteral("balanced")};
    QString m_activePowerPlanName{QStringLiteral("Balanced")};
    QVariantList m_powerPlans;
    int m_micVolumePercent{80};
    bool m_micMuted{false};
    bool m_hasMic{false};
    QVariantList m_outputDevices;
    QVariantList m_inputDevices;
    QVariantList m_notifications;
    bool m_notificationsAccessAllowed{true};
    QVariantList m_launchpadApps;
    QVariantMap m_visualizerConfig;
    QVariantMap m_hotkeysConfig;
    QVariantList m_hotkeyStatuses;
    QVariantMap m_wallpaperConfig;
    QVariantMap m_wallpapers;
    QVariantList m_calendarEvents;
    QVariantList m_runningAudioApps;
    QStringList m_visualizerWhitelist;
    QStringList m_lyricsWhitelist;
    bool m_widgetsEditMode{false};
    QString m_widgetsDir;
    QVariantList m_desktopWidgets;
    QVariantMap m_widgetDataMap;
    QString m_clockStyle{QStringLiteral("cookie")};
    QString m_mediaWidgetStyle{QStringLiteral("poster")};
    QString m_systemWidgetStyle{QStringLiteral("bars")};
    QString m_widgetSurfaceMode{QStringLiteral("glass")};
    bool m_clockAutoPlace{true};
    bool m_clockSmoothAutoPlace{true};
    int m_clockAutoPlaceDurationMs{480};
    QString m_clockAutoPlaceEasing{QStringLiteral("out_cubic")};
    int m_clockAutoPlaceSensitivityPx{24};
    double m_smartClockXNorm{0.72};
    double m_smartClockYNorm{0.12};
    bool m_smartClockOnLight{false};
    bool m_lyricsHasLyrics{false};
    QString m_lyricsCurrentLine;
    QString m_lyricsNextLine;
    int m_lyricsActiveIndex{-1};
    double m_lyricsLineProgress{0.0};
    qint64 m_lyricsLineStartMs{0};
    qint64 m_lyricsLineEndMs{0};
    QString m_lyricsSourceId;
    QString m_lyricsTrackKey;
    QString m_lyricsSource;
    QString m_lyricsOrigin;
    bool m_lyricsHasManualFile{false};
    QString m_lyricsManualDir;
    int m_lyricsCacheCount{0};
    QString m_lyricsStatusNote;
    QVariantList m_lyricsAvailableSources;
    QVariantList m_lyricsLines;
    QVariantMap m_lyricsConfig;
    QStringList m_pinnedTrayApps;
    QVariantMap m_widgetVisibility;
    QVariantList m_barLayout;
    QStringList m_configuredCryptoCoins;
    QVariantList m_runningWindows;
    QVariantList m_trayApps;
    QVariantMap m_weather;
    QVariantMap m_crypto;
    QVariantList m_disks;
    QString m_primaryDiskDrive{QStringLiteral("C")};
    QVariantMap m_traffic;
    QVariantMap m_internetUsage;
    int m_usageClearRequestId{0};
    QVariantList m_launcherResults;
    QString m_latestLauncherQuery;
    bool m_appIndexRefreshing{false};
    QString m_appIndexError;
    QVariantList m_spectrumBars;
    QString m_lastToast;
};
