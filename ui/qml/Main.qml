import QtQuick
import QtQml
import QtQml.Models
import CelestiaUI
import "components/SurfaceLayout.js" as SurfaceLayout

// Primary Monitor Root: unified ScreenFrame + LeftBar + LeftPopout + TopDrawer + BottomLauncher + Right OSD.
QtObject {
    id: root

    readonly property var primaryScreen: Qt.application.screens.length > 0 ? Qt.application.screens[0] : null

    readonly property var surfaceInsets: SurfaceLayout.insets(Core.barPosition || "left", Core.barWidth || 52,
        Core.frameStyle || "full", Core.borderEnabled, Core.borderThickness, Core.drawerEdge || "auto")

    function panelRect(edge, center, w, h) {
        return SurfaceLayout.edgeRect(edge, center, w, h, screenFrame.width, screenFrame.height, surfaceInsets)
    }

    // Actual notification footprint: notifications dodge tooltips using the tooltip's base rect,
    // so tooltips avoiding this resolved rect cannot form a feedback loop.
    readonly property var notificationRect: (topRightNotif && topRightNotif.visible && topRightNotif.visualWidth > 0)
        ? [{ x: topRightNotif.visualX, y: topRightNotif.visualY,
             width: topRightNotif.visualWidth, height: topRightNotif.visualHeight }] : []
    readonly property var previewRect: taskbarPeek && taskbarPeek.visible
        ? [{ x: taskbarPeek.visualX, y: taskbarPeek.visualY,
             width: taskbarPeek.width, height: taskbarPeek.height }] : []
    // Reserve the whole capsule through reveal/close so lyrics dodge only once, not every frame.
    readonly property var osdRect: rightOsd && rightOsd.visible && rightOsd.surfaceOpen
        ? [rightOsd.placement] : []
    // Monitor-local base rect of the active bar tooltip (used only for dodge calculations).
    readonly property var tooltipObstacle: {
        const t = leftBar ? leftBar.tooltipBaseRect : null
        if (!t || t.width <= 0 || t.height <= 0) return []
        const pad = 8
        return [{ x: t.x - pad, y: t.y - pad, width: t.width + 2 * pad, height: t.height + 2 * pad }]
    }

    // Skip per-frame obstacle array churn during drawer animations unless a floating popup is visible.
    readonly property var popupObstacles: (topRightNotif && (topRightNotif.wantsVisible || topRightNotif.revealProgress > 0))
        || (rightOsd && rightOsd.visible) || (topLyrics && topLyrics.visible)
        ? drawerRects(false).concat(previewRect) : []

    function drawerRects(target) {
        let out = []
        if (topDrawer && topDrawer.visible && (target ? topDrawer.expanded : topDrawer.surfaceOpen))
            out.push(panelRect(topDrawer.drawerEdge, topDrawer.shaderCenter,
                               target ? topDrawer.expandedWidth : topDrawer.visualWidth,
                               target ? topDrawer.expandedHeight : topDrawer.visualHeight))
        if (leftPopout && leftPopout.visible && (target ? leftPopout.expanded : leftPopout.surfaceOpen))
            out.push(panelRect(Core.barPosition || "left", target ? leftPopout.clampedCenter : leftPopout.visualCenter,
                               target ? leftPopout.targetWidth : leftPopout.visualWidth,
                               target ? leftPopout.targetHeight : leftPopout.visualHeight))
        if (bottomLauncher && bottomLauncher.visible && (target ? bottomLauncher.open : bottomLauncher.visualHeight > 1))
            out.push(target ? bottomLauncher.panelRect : {x: bottomLauncher.visualX, y: bottomLauncher.visualY,
                     width: bottomLauncher.visualWidth, height: bottomLauncher.visualHeight})
        if (launchpadWin && launchpadWin.visible && (!target || launchpadWin.open))
            out.push(target ? launchpadWin.panelRect : {x: launchpadWin.visualX, y: launchpadWin.visualY,
                     width: launchpadWin.visualWidth, height: launchpadWin.visualHeight})
        return out.filter(r => r.width > 0.5 && r.height > 0.5)
    }

    function backgroundOccluders(role) {
        if (!screenFrame) return []
        // Match WinSurface's front-to-back native band, not the most recently opened window.
        const cards = [
            ["notif", topRightNotif, {x: topRightNotif?.visualX, y: topRightNotif?.visualY,
                width: topRightNotif?.visualWidth, height: topRightNotif?.visualHeight}, topRightNotif?.surfaceRadii, topRightNotif?.surfaceOpacity],
            ["launchpad", launchpadWin, {x: launchpadWin?.visualX, y: launchpadWin?.visualY,
                width: launchpadWin?.visualWidth, height: launchpadWin?.visualHeight}, launchpadWin?.surfaceRadii, launchpadWin?.drawerMode ? 1 : 0],
            ["launcher", bottomLauncher, {x: bottomLauncher?.visualX, y: bottomLauncher?.visualY,
                width: bottomLauncher?.visualWidth, height: bottomLauncher?.visualHeight}, bottomLauncher?.surfaceRadii, 1],
            ["drawer", topDrawer, screenFrame.drawerBodyRect, screenFrame.drawerBodyRadii, topDrawer?.surfaceOpen ? 1 : 0],
            ["popout", leftPopout, screenFrame.popoutBodyRect, screenFrame.popoutBodyRadii, 1],
            ["osd", rightOsd, {x: rightOsd?.visualX, y: rightOsd?.visualY,
                width: rightOsd?.visualWidth, height: rightOsd?.visualHeight}, rightOsd?.surfaceRadii, 1]
        ]
        let out = []
        for (const card of cards) {
            if (card[0] === role) break
            const rect = card[2]
            if (card[1]?.visible && card[4] > 0 && rect.width > 0.5 && rect.height > 0.5)
                out.push({x: rect.x, y: rect.y, width: rect.width, height: rect.height,
                    radii: card[3], opacity: card[4]})
        }
        return out
    }

    property var screenFrame: ScreenFrameWindow {
        targetScreen: root.primaryScreen
        drawerCenter: topDrawer.shaderCenter
        drawerWidth: topDrawer.visible ? topDrawer.visualWidth : 0
        drawerHeight: topDrawer.visible ? topDrawer.visualHeight : 0
        drawerCornerRadius: topDrawer.expanded ? 22 : 8
        drawerHandleVisible: topDrawer.hoverAllowed
        drawerHandleInset: topDrawer.edgeInset
        drawerHandleCovered: topDrawer.surfaceOpen
        drawerBodyVisible: topDrawer.visible && topDrawer.surfaceOpen
        launcherWidth: bottomLauncher.visible ? bottomLauncher.visualWidth : 0
        launcherHeight: bottomLauncher.visible ? bottomLauncher.visualHeight : 0
        launcherCornerRadius: 22
        launcherX: bottomLauncher.visualX
        launcherY: bottomLauncher.visualY
        launcherEdge: bottomLauncher.surfaceEdge
        launchpadX: launchpadWin.visualX
        launchpadY: launchpadWin.visualY
        launchpadWidth: launchpadWin.visible && launchpadWin.drawerMode ? launchpadWin.visualWidth : 0
        launchpadHeight: launchpadWin.visible && launchpadWin.drawerMode ? launchpadWin.visualHeight : 0
        launchpadCornerRadius: 22
        launchpadEdge: launchpadWin.surfaceEdge
        osdX: rightOsd.visualX
        osdY: rightOsd.visualY
        osdEdge: rightOsd.surfaceEdge
        osdWidth: rightOsd.visible && rightOsd.surfaceOpen ? rightOsd.visualWidth : 0
        osdHeight: rightOsd.visible && rightOsd.surfaceOpen ? rightOsd.visualHeight : 0
        osdCornerRadius: 20
        leftPopoutCenter: leftPopout.visualCenter
        leftPopoutWidth: leftPopout.visible ? leftPopout.visualWidth : 0
        leftPopoutHeight: leftPopout.visible ? leftPopout.visualHeight : 0
        leftPopoutCornerRadius: 20
        readonly property bool mergePopup: topRightNotif.visible && !topRightNotif.floating
        notifWidth: mergePopup ? topRightNotif.visualWidth : 0
        notifHeight: mergePopup ? topRightNotif.visualHeight : 0
        notifCornerRadius: 20
        notifX: topRightNotif.visualX
        notifY: topRightNotif.visualY
        notifOpacity: mergePopup ? topRightNotif.surfaceOpacity : 0
        notifNeighbors: (mergePopup && topRightNotif.avoidDrawers) ? root.popupObstacles : []
        barGroupRects: leftBar.groupRects
    }

    property var leftBar: LeftBarWindow {
        targetScreen: root.primaryScreen
        onWorkspaceRequested: (index, delta) => screenFrame.switchWorkspace(index, delta)
        activePopoutSection: bottomLauncher.open ? "search" : (launchpadWin.open ? "launchpad" : (leftPopout.expanded ? leftPopout.section : ""))
        osdActive: rightOsd.shown
        avoidRects: root.notificationRect
        onOpenDashboardTabRequested: function(tabIndex) {
            leftPopout.close()
            bottomLauncher.closeLauncher()
            launchpadWin.closePad()
            topDrawer.openOrToggleTab(tabIndex)
        }
        onOpenTaskMenuRequested: function(targets, anchorCoord, groupKey) {
            taskbarPeek.hideNow()
            if (leftPopout.expanded && leftPopout.section === "task_menu" && leftPopout.taskMenu.groupKey === groupKey) {
                leftPopout.close()
                return
            }
            const menu = WinSurface.taskbarMenu(leftBar, targets)
            if (!menu.windows) {
                leftPopout.close()
                return
            }
            topDrawer.expanded = false
            bottomLauncher.closeLauncher()
            launchpadWin.closePad()
            menu.groupKey = groupKey
            leftPopout.openTaskMenu(menu, anchorCoord)
        }
        onOpenLeftPopoutRequested: function(section, anchorCoord) {
            topDrawer.expanded = false
            bottomLauncher.closeLauncher()
            launchpadWin.closePad()
            leftPopout.openOrToggle(section, anchorCoord)
        }
        onHoverOpenPopoutRequested: function(section, anchorCoord) {
            if (leftPopout.trayMenuHold) return
            if (launchpadWin.open && launchpadWin.interactionHeld) return
            topDrawer.expanded = false
            if (section === "search") {
                launchpadWin.closePad()
                leftPopout.close()
                bottomLauncher.anchorCoord = anchorCoord
                bottomLauncher.openFromHover()
            } else if (section === "launchpad") {
                bottomLauncher.closeLauncher()
                leftPopout.close()
                launchpadWin.anchorCoord = anchorCoord
                launchpadWin.openFromHover()
            } else {
                bottomLauncher.closeLauncher()
                launchpadWin.closePad()
                leftPopout.openSectionFromHover(section, anchorCoord)
            }
        }
        onOpenDesktopMenuRequested: function(desktopIndex, desktopName, anchorCoord) {
            topDrawer.expanded = false
            leftPopout.openDesktopMenu(desktopIndex, desktopName, anchorCoord)
        }
        onMoveAppToDesktopRequested: function(groupKey, anchorCoord) {
            bottomLauncher.closeLauncher()
            launchpadWin.closePad()
            topDrawer.expanded = false
            leftPopout.openMoveApp(groupKey, anchorCoord)
        }
        onToggleLauncherRequested: {
            leftPopout.close()
            launchpadWin.closePad()
            topDrawer.expanded = false
            bottomLauncher.anchorCoord = leftBar.searchAnchorCoord()
            bottomLauncher.toggle()
        }
        onToggleLaunchpadRequested: {
            leftPopout.close()
            topDrawer.expanded = false
            bottomLauncher.closeLauncher()
            launchpadWin.anchorCoord = leftBar.launchpadAnchorCoord()
            launchpadWin.toggle()
        }
        onPeekGroupRequested: function(windowsJson, anchorCoord) {
            if (!leftPopout.expanded) {
                taskbarPeek.showForGroup(windowsJson, anchorCoord)
            }
        }
        onPeekLeaveRequested: {
            taskbarPeek.scheduleHide()
        }
    }

    property var taskbarPeek: TaskbarPeekWindow {
        targetScreen: root.primaryScreen
    }

    property var settingsWindow: SettingsWindow {
        targetScreen: root.primaryScreen
    }

    property var leftPopout: LeftPopoutWindow {
        backgroundOccluders: root.backgroundOccluders("popout")
        surfaceRadii: screenFrame.popoutBodyRadii
        targetScreen: root.primaryScreen
        barTriggerHovered: leftBar.hoveringPopoutWidget && leftBar.hoveredPopoutSection !== "search" && leftBar.hoveredPopoutSection !== "launchpad"
        onOpenSettingsWindowRequested: function(tabIndex) {
            topDrawer.expanded = false
            settingsWindow.openWindow(tabIndex >= 0 ? tabIndex : 1)
        }
    }

    property var topDrawer: TopDrawerWindow {
        backgroundOccluders: root.backgroundOccluders("drawer")
        surfaceRadii: screenFrame.drawerBodyRadii
        targetScreen: root.primaryScreen
        onExpandedChanged: WinSurface.setOutsideClickWatch(expanded)
        onOpenSettingsRequested: {
            leftPopout.close()
            topDrawer.expanded = false
            settingsWindow.openWindow(1)
        }

        property var outsideClickWatcher: Connections {
            target: WinSurface
            function onOutsideMousePressed(x, y) {
                if (topDrawer.expanded
                        && !WinSurface.pointInsideWindow(topDrawer, x, y)
                        && !WinSurface.pointInsideWindow(leftBar, x, y)) {
                    topDrawer.expanded = false
                }
            }
        }
    }

    property var bottomLauncher: BottomLauncherWindow {
        backgroundOccluders: root.backgroundOccluders("launcher")
        surfaceRadii: screenFrame.surfaceRadii(visualX, visualY, visualWidth, visualHeight, 22, screenFrame.notifContact)
        targetScreen: root.primaryScreen
        barTriggerHovered: leftBar.hoveredPopoutSection === "search"
    }

    property var launchpadWin: LaunchpadWindow {
        backgroundOccluders: root.backgroundOccluders("launchpad")
        surfaceRadii: screenFrame.surfaceRadii(visualX, visualY, visualWidth, visualHeight, 22, screenFrame.notifContact)
        targetScreen: root.primaryScreen
        barTriggerHovered: leftBar.hoveredPopoutSection === "launchpad"
    }

    property var wallpaperTransition: WallpaperTransitionWindow {
        targetScreen: root.primaryScreen
    }

    // Caelestia-Shell Top-Right Morphing Notification Popup (liquid-merged with ScreenFrame!)
    property var topRightNotif: TopRightNotifWindow {
        surfaceRadii: floating ? Qt.vector4d(20, 20, 20, 20) : screenFrame.notificationRadii
        targetScreen: root.primaryScreen
        avoidRects: root.popupObstacles
        targetRects: root.drawerRects(true).concat(root.tooltipObstacle).concat(root.previewRect)
    }

    property var shortcutWatcher: Connections {
        target: Core
        function onShortcutTriggered(action) {
            if (action === "controls") {
                topDrawer.expanded = false
                launchpadWin.closePad()
                leftPopout.openOrToggle("controls", leftBar.statusClusterCenterY())
            } else if (action === "notifs") {
                topDrawer.expanded = false
                launchpadWin.closePad()
                leftPopout.openOrToggle("notifs", leftBar.notificationsAnchorCoord())
            } else if (action === "tray") {
                topDrawer.expanded = false
                launchpadWin.closePad()
                leftPopout.openOrToggle("tray", leftBar.trayAnchorCenterY())
            } else if (action === "launchpad") {
                leftPopout.close()
                topDrawer.expanded = false
                bottomLauncher.closeLauncher()
                launchpadWin.anchorCoord = leftBar.launchpadAnchorCoord()
                launchpadWin.toggle()
            } else if (action === "launcher_takeover") {
                leftPopout.close()
                topDrawer.expanded = false
                launchpadWin.closePad()
                bottomLauncher.anchorCoord = leftBar.searchAnchorCoord()
                bottomLauncher.toggleTakeover()
            } else if (action === "launchpad_takeover") {
                leftPopout.close()
                topDrawer.expanded = false
                bottomLauncher.closeLauncher()
                launchpadWin.anchorCoord = leftBar.launchpadAnchorCoord()
                launchpadWin.toggleTakeover()
            } else if (action === "home") {
                leftPopout.close()
                launchpadWin.closePad()
                topDrawer.openOrToggleTab(0)
            }
        }
    }

    property var rightOsd: OsdWindow {
        backgroundOccluders: root.backgroundOccluders("osd")
        surfaceRadii: screenFrame.osdBodyRadii
        avoidRects: surfaceOpen ? root.popupObstacles.concat(topDrawer.visible && !topDrawer.surfaceOpen
            ? [root.panelRect(topDrawer.drawerEdge, topDrawer.shaderCenter, topDrawer.visualWidth, topDrawer.visualHeight)] : [])
            .concat(topRightNotif.visible ? [{x: topRightNotif.visualX,
            y: topRightNotif.visualY, width: topRightNotif.visualWidth, height: topRightNotif.visualHeight}] : []) : []
        targetRects: surfaceOpen ? root.drawerRects(true) : []
        targetScreen: root.primaryScreen
        anchorCenterY: leftBar.statusClusterCenterY()
    }

    property var osdAnchorWatcher: Connections {
        target: Core
        function onOsdTriggered() {
            root.rightOsd.anchorCenterY = root.leftBar.statusClusterCenterY()
            root.rightOsd.syncPosition()
        }
    }

    property var launcherAnchorWatcher: Connections {
        target: Core
        function onToggleLauncherRequested() {
            bottomLauncher.anchorCoord = leftBar.searchAnchorCoord()
            leftPopout.close()
            topDrawer.expanded = false
            launchpadWin.closePad()
        }
    }

    // Lyrics yield to resolved transient surfaces; none of them dodge lyrics back.
    property var topLyrics: TopLyricsWindow {
        targetScreen: root.primaryScreen
        avoidRects: root.popupObstacles.concat(root.notificationRect, root.osdRect, leftBar.tooltipRect)
        dashboardCenterX: topDrawer.drawerEdge === "top" || topDrawer.drawerEdge === "bottom"
                          ? topDrawer.shaderCenter : (topDrawer.targetScreen ? topDrawer.targetScreen.width * 0.5 : Screen.width * 0.5)
        dashboardCenterY: topDrawer.drawerEdge === "left" || topDrawer.drawerEdge === "right"
                          ? topDrawer.shaderCenter : (topDrawer.targetScreen ? topDrawer.targetScreen.height * 0.5 : Screen.height * 0.5)
    }

    // Phase 4: Persistent In-Place Desktop Widgets Model (NEVER destroys/blinks windows on drag/resize!)
    property var desktopWidgetsModel: ListModel {}

    function syncDesktopWidgetsModel() {
        // Only instantiate enabled desktop widgets so disabled ones hold ZERO D3D11 swapchains / RAM / threads!
        const all = Core.desktopWidgets || []
        let src = []
        for (let k = 0; k < all.length; k++) {
            if (all[k] && !!all[k].enabled) src.push(all[k])
        }
        // Only rebuild if enabled widget ID list actually changed (zero blink on drag/resize!)
        let sameIds = (desktopWidgetsModel.count === src.length)
        if (sameIds) {
            for (let i = 0; i < src.length; i++) {
                if (desktopWidgetsModel.get(i).wid !== src[i].id) {
                    sameIds = false
                    break
                }
            }
        }
        if (!sameIds) {
            desktopWidgetsModel.clear()
            for (let i = 0; i < src.length; i++) {
                const w = src[i]
                desktopWidgetsModel.append({
                    wid: w.id || "",
                    wname: w.name || "",
                    wkind: w.kind || "builtin",
                    wenabled: !!w.enabled,
                    wx: w.x || 88,
                    wy: w.y || 48,
                    ww: w.width || 240,
                    wh: w.height || 112,
                    wscale: (w.scale !== undefined && w.scale > 0) ? w.scale : 1.0,
                    wqml: w.qml_path || "",
                    wseq: w.reload_seq || 1
                })
            }
            return
        }
        for (let i = 0; i < src.length; i++) {
            const w = src[i]
            const cur = desktopWidgetsModel.get(i)
            const sc = (w.scale !== undefined && w.scale > 0) ? w.scale : 1.0
            if (cur.wenabled !== !!w.enabled) desktopWidgetsModel.setProperty(i, "wenabled", !!w.enabled)
            if (cur.wx !== (w.x || 88)) desktopWidgetsModel.setProperty(i, "wx", w.x || 88)
            if (cur.wy !== (w.y || 48)) desktopWidgetsModel.setProperty(i, "wy", w.y || 48)
            if (cur.ww !== (w.width || 240)) desktopWidgetsModel.setProperty(i, "ww", w.width || 240)
            if (cur.wh !== (w.height || 112)) desktopWidgetsModel.setProperty(i, "wh", w.height || 112)
            if (Math.abs(cur.wscale - sc) > 0.001) desktopWidgetsModel.setProperty(i, "wscale", sc)
            if (cur.wqml !== (w.qml_path || "")) desktopWidgetsModel.setProperty(i, "wqml", w.qml_path || "")
            if (cur.wseq !== (w.reload_seq || 1)) desktopWidgetsModel.setProperty(i, "wseq", w.reload_seq || 1)
        }
    }

    property var desktopWidgetsSyncWatcher: Connections {
        target: Core
        function onDesktopWidgetsChanged() {
            root.syncDesktopWidgetsModel()
        }
    }

    property var desktopWidgetHost: Instantiator {
        model: root.desktopWidgetsModel
        delegate: DesktopWidgetWindow {
            required property string wid
            required property string wkind
            required property bool wenabled
            required property int wx
            required property int wy
            required property int ww
            required property int wh
            required property real wscale
            required property string wqml
            required property int wseq

            targetScreen: root.primaryScreen
            widgetId: wid
            widgetKind: wkind
            isEnabled: wenabled
            metaX: wx
            metaY: wy
            metaWidth: ww
            metaHeight: wh
            metaScale: wscale
            metaQmlPath: wqml
            metaReloadSeq: wseq
        }
    }

    property bool lastWidgetsEditMode: false
    property bool lastFullscreenActive: false

    property int lastDesktopSignature: -1

    property var desktopWatcher: Connections {
        target: Core
        function onStateChanged() {
            if (Core.fullscreenActive !== root.lastFullscreenActive) {
                const wasFs = root.lastFullscreenActive
                root.lastFullscreenActive = Core.fullscreenActive
                if (wasFs && !Core.fullscreenActive) {
                    root.pinTimer.restart()
                }
            }
            if (Core.widgetsEditMode !== root.lastWidgetsEditMode) {
                root.lastWidgetsEditMode = Core.widgetsEditMode
                WinSurface.setDesktopWidgetsEditMode(Core.widgetsEditMode)
            }
            const list = Core.desktops
            if (!list) return
            let activeIdx = 0
            for (let i = 0; i < list.length; ++i) {
                if (list[i].active) { activeIdx = list[i].index; break }
            }
            const sig = list.length * 100 + activeIdx
            if (sig !== root.lastDesktopSignature) {
                root.lastDesktopSignature = sig
                WinSurface.enforceZOrder()
                WinSurface.sinkDesktopWidgets()
            }
        }
    }

    property var surfaceWatcher: Connections {
        target: WinSurface
        function onShellSurfaceCreated(window) {
            if (window === root.screenFrame) root.screenFrame.syncGeometry()
            if (window === root.leftBar) root.leftBar.syncGeometryAndAppBar()
            if (window === root.topDrawer || window === root.leftPopout
                    || window === root.bottomLauncher || window === root.launchpadWin
                    || window === root.rightOsd || window === root.topLyrics || window === root.topRightNotif)
                window.syncPosition()
            if (window === root.taskbarPeek && window.visible) {
                window.syncPosition()
                window.attachThumb()
            }
            root.pinTimer.restart()
        }
    }

    property var pinTimer: Timer {
        interval: 300
        repeat: false
        running: true
        onTriggered: {
            root.syncDesktopWidgetsModel()
            WinSurface.enforceZOrder()
            if (Core.connected) {
                Core.pinShellWindows(WinSurface.registeredHwnds())
            }
        }
    }

    property var connWatcher: Connections {
        target: Core
        function onConnectedChanged() {
            WinSurface.setLowMemoryRenderLoop(Core.lowMemoryRenderLoop)
            if (Core.connected) {
                root.pinTimer.restart()
            }
        }
        function onStateChanged() {
            WinSurface.setLowMemoryRenderLoop(Core.lowMemoryRenderLoop)
        }
    }
}
