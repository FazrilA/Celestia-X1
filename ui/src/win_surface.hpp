#pragma once

#include <QAbstractNativeEventFilter>
#include <QObject>
#include <QPointer>
#include <QQuickItem>
#include <QTimer>
#include <QtQml/qqmlregistration.h>
#include <QWindow>
#include <QHash>
#include <QSet>
#include <QString>
#include <QVariantList>
#include <QVariantMap>
#include <windows.h>

class WinSurfaceHelper : public QObject, public QAbstractNativeEventFilter {
    Q_OBJECT

public:
    explicit WinSurfaceHelper(QObject *parent = nullptr);
    ~WinSurfaceHelper() override;

    /// Apply Win32 toolwindow/no-activate flags (and optional full click-through for frame overlay).
    Q_INVOKABLE void configureShellWindow(QWindow *window, bool noActivate = true, bool clickThrough = false);

    /// Configure a normal desktop app window (e.g. SettingsWindow) with clean alpha-transparent rounded corners + Celestia icon.
    Q_INVOKABLE void configureAppWindow(QWindow *window);

    /// Give keyboard focus to an interactive shell popup (e.g., App Launcher on Alt+Space).
    Q_INVOKABLE void focusShellWindow(QWindow *window);

    /// Register a window's role ("frame", "bar", "drawer", "launcher", "osd") for strict z-order.
    Q_INVOKABLE void registerShellLayer(QWindow *window, const QString &screenName, const QString &role);

    /// Enforce strict z-order on every monitor: TopDrawer > LeftBar > ScreenFrame.
    Q_INVOKABLE void enforceZOrder();

    /// Return raw HWND values of all registered shell windows.
    Q_INVOKABLE QVariantList registeredHwnds() const;

    Q_INVOKABLE QQuickItem *prepareWorkspaceSlide(QQuickItem *layer, bool incoming);

    /// Return whether a global desktop point is inside a shell window.
    Q_INVOKABLE bool pointInsideWindow(QWindow *window, int x, int y) const;

    /// Query exact logical bounds & visible taskbar height for a specific monitor (`\\.\DISPLAY1`, etc.).
    Q_INVOKABLE QVariantMap monitorMetrics(QWindow *window, const QString &screenName, bool taskbarHidden);

    /// Position a Qt window flush to exact physical coordinates on `screenName` (zero edge gaps).
    Q_INVOKABLE void placeFlushOnScreen(
        QWindow *window,
        const QString &screenName,
        int localLeft,
        int localTop,
        int logicalWidth,
        int logicalHeight
    );

    /// Reserve work area on ANY edge ("left" | "right" | "top" | "bottom") via SHAppBarMessage.
    Q_INVOKABLE void registerAppBar(QWindow *window, const QString &screenName, const QString &edge, int logicalSize, bool taskbarHidden);

    /// Release AppBar work-area reservation safely.
    Q_INVOKABLE void unregisterAppBar(QWindow *window);

    /// Release all registered AppBars on shutdown.
    void unregisterAllAppBars();

    /// Configure a Desktop Widget window pinned to HWND_BOTTOM (behind apps, above wallpaper)
    /// or temporarily lifted during Edit Mode so it can be dragged freely.
    Q_INVOKABLE void configureDesktopWidget(QWindow *window, bool editMode = false);

    /// Configure a full-screen click-through HWND_BOTTOM wallpaper transition overlay (never fights HWND_TOPMOST!).
    Q_INVOKABLE void configureWallpaperOverlay(QWindow *window);

    /// Remove a destroyed Desktop Widget from tracking.
    Q_INVOKABLE void unregisterDesktopWidget(QWindow *window);

    /// Switch all Desktop Widgets between desktop-pinned (HWND_BOTTOM) and Edit Mode.
    Q_INVOKABLE void setDesktopWidgetsEditMode(bool editMode);

    /// Push all Desktop Widgets strictly to HWND_BOTTOM (below normal apps, above Wallpaper Engine).
    Q_INVOKABLE void sinkDesktopWidgets();

    /// Configure Top Lyrics Pill z-order mode: "always_on_top" | "normal" (raise on expand) | "desktop" (HWND_BOTTOM).
    Q_INVOKABLE void setLyricsLayerMode(QWindow *window, const QString &mode, bool expanded);

    /// Toggle native hit-testing for the Top Lyrics Pill.
    Q_INVOKABLE void setLyricsClickThrough(QWindow *window, bool enabled);

    /// Exclude retained backing space without clipping the animated lyrics content.
    Q_INVOKABLE void setSurfaceMask(QWindow *window, const QRectF &primary, const QRectF &secondary);

    /// Convert a local file path to a `file:///` URL string for QML Loader.
    Q_INVOKABLE QString toFileUrl(const QString &localPath) const;
    Q_INVOKABLE QSize x1MediaSize(const QString &source) const;

    /// Open a native Win32 File Picker dialog (`GetOpenFileNameW`) for shortcuts, icons, or `.lrc` files.
    Q_INVOKABLE QString pickFileDialog(const QString &title, const QString &filterName, const QString &filterPattern) const;

    /// Open a native Win32 Folder Picker dialog (`SHBrowseForFolderW`) for wallpaper folders.
    Q_INVOKABLE QString pickFolderDialog(const QString &title) const;

    /// Render a live GPU-accelerated DWM window thumbnail inside `destWindow` at logical rect.
    Q_INVOKABLE bool showWindowThumbnail(
        QWindow *destWindow,
        qulonglong srcHwndVal,
        int logicalX,
        int logicalY,
        int logicalW,
        int logicalH
    );

    /// Clear any active DWM live window thumbnail attached to `destWindow`.
    Q_INVOKABLE void clearWindowThumbnail(QWindow *destWindow);

    Q_INVOKABLE QVariantMap taskbarMenu(QWindow *bar, QVariantList windows);
    Q_INVOKABLE QString taskbarRecentTarget(QWindow *popout, int index);

    /// Returns true while a native Win32 context menu (`#32768`) or small app tray popup menu is open.
    Q_INVOKABLE bool isNativeMenuOrPopupOpen(uint pid) const;
    Q_INVOKABLE void cancelNativeMenu() const;
    Q_INVOKABLE bool cursorInWindow(QWindow *window) const;

    /// Release a hidden QQuickWindow's scene graph and graphics resources.
    Q_INVOKABLE void releaseWindowResources(QWindow *window);

    /// Controls whether idle hidden drawers release their D3D11 swapchains on hide.
    Q_INVOKABLE void setLowMemoryRenderLoop(bool enabled);

    /// Request a render update on a QQuickWindow (used when ScreenFrame clears a closed drawer).
    Q_INVOKABLE void requestWindowUpdate(QWindow *window);

    /// Watch for outside mouse clicks via lightweight on-demand polling (zero global WH_MOUSE_LL hook!).
    Q_INVOKABLE void setOutsideClickWatch(bool active);

    bool nativeEventFilter(const QByteArray &eventType, void *message, qintptr *result) override;

signals:
    void shellSurfaceCreated(QWindow *window);
    void outsideMousePressed(int x, int y);
    void taskbarGeometryChanged();

private:
    virtual QImage workspaceImage(QScreen *screen, const QRect &area) const;
    bool eventFilter(QObject *object, QEvent *event) override;
    void queueLayerCheck();
    void queueTaskbarGeometryChange();
    void arrangeLayers(bool repairOnly);
    static void CALLBACK layerReordered(HWINEVENTHOOK hook, DWORD event, HWND window,
        LONG object, LONG child, DWORD thread, DWORD time);
    HWINEVENTHOOK m_layerReorderHook{nullptr};
    HWINEVENTHOOK m_taskbarVisibilityHook{nullptr};
    HWINEVENTHOOK m_taskbarLocationHook{nullptr};
    bool m_taskbarGeometryQueued{false};
    bool m_shuttingDown{false};
    bool m_arrangingLayers{false};
    bool m_layerCheckQueued{false};
    bool m_lowMemoryRenderLoop{false};
    QTimer m_outsideClickTimer;
    bool m_prevMouseDown{false};

    struct ScreenLayers {
        QPointer<QWindow> frame, bar, tooltip, lyrics, peek, popout, drawer, launcher, launchpad, osd, notifPopup;
    };

    QHash<quintptr, QString> m_registeredAppBarWidths;
    QHash<QString, ScreenLayers> m_layersByScreen;
    QVariantMap m_recentOwner;
    QStringList m_recentPaths;
    QHash<quintptr, void *> m_thumbnails;
    QSet<quintptr> m_desktopWidgets;
    bool m_widgetsEditMode{false};
    QString m_lyricsLayerMode{QStringLiteral("always_on_top")};
    bool m_lyricsExpanded{false};
    HICON m_appIconBig{nullptr};
    HICON m_appIconSmall{nullptr};
};

// Keep forced termination tied to a pointer gesture in the registered popout.
// Custom widgets share the QML engine, so no invokable process-kill API is exposed.
class TaskbarEndButton : public QQuickItem {
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QVariantMap target MEMBER m_target)
public:
    TaskbarEndButton();
signals:
    void finished(bool success);
protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseUngrabEvent() override { m_pressed.clear(); }
private:
    QVariantMap m_target;
    QVariantMap m_pressed;
};
