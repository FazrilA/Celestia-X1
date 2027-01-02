import QtQuick
import QtQuick.Layouts
import CelestiaUI
import "../components/Bluetooth.js" as Bluetooth
import "../components/BatteryGlyph.js" as BatteryGlyph
import "../components/SurfaceLayout.js" as SurfaceLayout

// Interactive 4-Edge Modular Bar (Left / Right / Top / Bottom):
// - 100% Data-Driven 3-Section Layout (Top/Left, Center, Bottom/Right) with free widget reordering
// - 5 Bar Clock Styles (stacked, pill, minimal, badge, inline) + 4 Bar Widget Styles (filled, outlined, minimal, capsule)
// - Configurable Bar Size (40..72px), Text Scale (0.8..1.4x), and Icon Scale (0.8..1.4x)
// - Hover Auto-Show + Auto-Close (including hovering directly over Controls child icons while keeping wheel scroll active!)
// - Pinned System Tray live HICONs (Alt+Click to unpin) + Grouped Running Apps with live DWM Peek
Window {
    id: barWin

    required property var targetScreen
    property string activePopoutSection: ""
    property bool osdActive: false

    signal openDashboardTabRequested(int tabIndex)
    signal openLeftPopoutRequested(string section, real anchorCoord)
    signal hoverOpenPopoutRequested(string section, real anchorCoord)
    signal openDesktopMenuRequested(int desktopIndex, string desktopName, real anchorCoord)
    signal workspaceRequested(int index, int delta)
    signal moveAppToDesktopRequested(string groupKey, real anchorCoord)
    signal openTaskMenuRequested(var targets, real anchorCoord, string groupKey)
    signal toggleLauncherRequested()
    signal toggleLaunchpadRequested()
    signal peekGroupRequested(string windowsJson, real anchorCoord)
    signal peekLeaveRequested()

    readonly property string barEdge: Core.barPosition || "left"
    readonly property bool isHorizontal: barEdge === "top" || barEdge === "bottom"
    readonly property int targetSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property int pillSize: Math.max(28, targetSize - 16)
    readonly property real fScale: Math.max(0.8, Math.min(1.4, Core.barFontScale || 1.0))
    readonly property real iScale: Math.max(0.8, Math.min(1.4, Core.barIconScale || 1.0))
    readonly property string clockStyle: Core.barClockStyle || "stacked"
    readonly property string widgetStyle: Core.barWidgetStyle || "filled"
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    function fs(px) { return Math.max(7, Math.round(px * fScale)) }
    function isz(px) { return Math.max(8, Math.round(px * iScale)) }

    function pillRadius(w, h) {
        if (widgetStyle === "capsule") return Math.round(Math.min(w, h) * 0.5)
        if (widgetStyle === "minimal") return 8
        if (widgetStyle === "outlined") return 10
        return 12
    }

    function pillBg(isActive, isHovered, isHigh) {
        if (isActive) return Theme.accent
        if (adaptiveBar) return isHovered ? Theme.surfaceContainerHigh : "transparent"
        if (widgetStyle === "minimal") {
            return isHovered ? Theme.surfaceContainerHigh : "transparent"
        }
        if (widgetStyle === "outlined") {
            return isHovered
                   ? Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.78)
                   : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.34)
        }
        return isHovered ? Theme.surfaceContainerHigh : (isHigh ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
    }

    function pillBorderW(isActive) {
        if (isActive) return 0
        return widgetStyle === "outlined" ? 1 : 0
    }

    function pillBorderCol() {
        return Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.52)
    }

    // Bar Widget Hover Auto-Show & Auto-Close Tracking (when Core.barHoverPopout is ON)
    property string pendingHoverSection: ""
    property real pendingHoverCoord: 0
    property string hoveredPopoutSection: ""
    readonly property bool hoveringPopoutWidget: hoveredPopoutSection.length > 0

    Timer {
        id: barHoverTimer
        interval: Math.max(160, Core.hoverDelayMs || 180)
        repeat: false
        onTriggered: {
            if (Core.barHoverPopout && barWin.pendingHoverSection.length > 0) {
                barWin.hideTrayTooltip()
                barWin.hoverOpenPopoutRequested(barWin.pendingHoverSection, barWin.pendingHoverCoord)
            }
        }
    }

    function scheduleHoverPopout(section, item) {
        hoveredPopoutSection = section
        if (!Core.barHoverPopout) return
        pendingHoverSection = section
        pendingHoverCoord = anchorCoordOf(item)
        if (activePopoutSection === section) {
            return
        }
        barHoverTimer.restart()
    }

    function cancelHoverPopout(section) {
        if (hoveredPopoutSection === section) {
            hoveredPopoutSection = ""
        }
        if (pendingHoverSection === section) {
            pendingHoverSection = ""
            barHoverTimer.stop()
        }
    }

    function acceptHoverClick() {
        pendingHoverSection = ""
        barHoverTimer.stop()
    }

    // Track dynamic Controls & Tray items so OSD & hotkeys always anchor beside them regardless of bar edge/layout
    property Item controlsAnchorItem: null
    property Item trayAnchorItem: null
    property Item searchAnchorItem: null
    property Item notificationsAnchorItem: null
    property Item launchpadAnchorItem: null
    property int groupLayoutRevision: 0
    readonly property var presentation: Core.presentationConfig || ({})
    readonly property bool adaptiveBar: presentation.bar_style === "adaptive"
    readonly property var groupRects: {
        let groups = []
        const revision = groupLayoutRevision
        const layout = isHorizontal ? horizontalBarLayout.item : verticalBarLayout.item
        const repeaters = layout ? layout.widgetGroups : []
        const padding = presentation.group_padding !== undefined ? presentation.group_padding : 8
        for (let s = 0; s < repeaters.length; s++) {
            let minX = width, minY = height, maxX = 0, maxY = 0, count = 0
            for (let i = 0; i < repeaters[s].count; i++) {
                const slot = repeaters[s].itemAt(i)
                if (!slot || !slot.visible || !slot.item) continue
                const sx = slot.x, sy = slot.y, sw = slot.width, sh = slot.height
                const parentX = slot.parent ? slot.parent.x : 0
                const parentY = slot.parent ? slot.parent.y : 0
                const p = slot.mapToItem(barRoot, 0, 0)
                if (sw <= 0 || sh <= 0) continue
                minX = Math.min(minX, p.x); minY = Math.min(minY, p.y)
                maxX = Math.max(maxX, p.x + sw); maxY = Math.max(maxY, p.y + sh)
                count++
            }
            groups.push(count === 0 ? {x: 0, y: 0, width: 0, height: 0} : {
                x: isHorizontal ? Math.max(0, minX - padding) : 0,
                y: isHorizontal ? 0 : Math.max(0, minY - padding),
                width: isHorizontal ? Math.min(width, maxX + padding) - Math.max(0, minX - padding) : width,
                height: isHorizontal ? height : Math.min(height, maxY + padding) - Math.max(0, minY - padding)
            })
        }
        return groups
    }

    function searchAnchorCoord() { return searchAnchorItem ? anchorCoordOf(searchAnchorItem) : (isHorizontal ? width : height) * 0.15 }
    function notificationsAnchorCoord() { return notificationsAnchorItem ? anchorCoordOf(notificationsAnchorItem) : (isHorizontal ? width : height) * 0.85 }
    function launchpadAnchorCoord() { return launchpadAnchorItem ? anchorCoordOf(launchpadAnchorItem) : (isHorizontal ? width : height) * 0.20 }

    // Floating hover tooltip state
    property string tooltipText: ""
    property string tooltipSub: ""
    property color tooltipAccent: Theme.accent
    property bool tooltipShowDot: false
    property real tooltipAnchorCoord: 0
    property bool tooltipShown: false
    property var avoidRects: []
    readonly property var tooltipBaseRect: trayTooltipWin ? trayTooltipWin.baseScreenRect
                                                          : ({ x: 0, y: 0, width: 0, height: 0 })
    readonly property var tooltipRect: trayTooltipWin && trayTooltipWin.visible
        ? [{ x: trayTooltipWin.x - trayTooltipWin.originX, y: trayTooltipWin.y - trayTooltipWin.originY,
             width: trayTooltipWin.calcW, height: trayTooltipWin.calcH }] : []

    readonly property var fallbackLayout: [
        { id: "x1", section: "top", visible: true },
        { id: "search", section: "top", visible: true },
        { id: "launchpad", section: "top", visible: true },
        { id: "wallpaper", section: "top", visible: true },
        { id: "workspaces", section: "top", visible: true },
        { id: "taskbar", section: "top", visible: true },
        { id: "clock", section: "center", visible: true },
        { id: "weather", section: "center", visible: true },
        { id: "crypto", section: "center", visible: true },
        { id: "disk", section: "center", visible: true },
        { id: "tray", section: "bottom", visible: true },
        { id: "traffic", section: "bottom", visible: true },
        { id: "controls", section: "bottom", visible: true },
        { id: "notifications", section: "bottom", visible: true },
        { id: "power", section: "bottom", visible: true }
    ]

    readonly property var activeLayout: (Core.barLayout && Core.barLayout.length > 0)
                                        ? Core.barLayout
                                        : fallbackLayout

    function sectionWidgetIds(sec) {
        const list = activeLayout || []
        let out = []
        for (let i = 0; i < list.length; i++) {
            const slot = list[i]
            if (slot && slot.section === sec && slot.visible) {
                out.push(slot.id)
            }
        }
        return out
    }

    readonly property var topWidgetIds: sectionWidgetIds("top")
    readonly property var centerWidgetIds: sectionWidgetIds("center")
    readonly property var bottomWidgetIds: sectionWidgetIds("bottom")

    function componentForWidget(wid) {
        switch (wid) {
        case "x1": return compX1
        case "search": return compSearch
        case "launchpad": return compLaunchpad
        case "wallpaper": return compWallpaper
        case "workspaces": return compWorkspaces
        case "taskbar": return compTaskbar
        case "clock": return compClock
        case "weather": return compWeather
        case "crypto": return compCrypto
        case "disk": return compDisk
        case "traffic": return compTraffic
        case "tray": return compTray
        case "controls": return compControls
        case "notifications": return compNotifications
        case "power": return compPower
        default: return null
        }
    }

    function resolveTrayIcon(item) {
        if (item.icon_path && item.icon_path.length > 0) {
            return WinSurface.toFileUrl(item.icon_path)
        }
        if (item.exe_path && item.exe_path.length > 0) {
            return "image://appicon/" + encodeURIComponent(item.exe_path)
        }
        return ""
    }

    property bool bluetoothTip: false
    function showTrayTooltip(text, sub, anchorCoord, accentCol, showDot, bluetooth) {
        if (barWin.osdActive || barWin.activePopoutSection.length > 0) {
            tooltipShown = false
            return
        }
        bluetoothTip = !!bluetooth
        tooltipText = text || ""
        tooltipSub = sub || ""
        tooltipAccent = (accentCol !== undefined && accentCol !== null) ? accentCol : Theme.accent
        tooltipShowDot = !!showDot
        tooltipAnchorCoord = anchorCoord
        tooltipShown = tooltipText.length > 0
    }

    function hideTrayTooltip() {
        tooltipShown = false
        tooltipShowDot = false
    }

    onOsdActiveChanged: {
        if (osdActive) hideTrayTooltip()
    }

    onActivePopoutSectionChanged: {
        if (activePopoutSection.length > 0) hideTrayTooltip()
    }

    function networkGlyph() {
        if (!Core.networkConnected || Core.networkType === "offline") return "\uF384"
        if (Core.networkType === "ethernet") return "\uE839"
        return "\uE701"
    }

    function networkTooltipTitle() {
        if (!Core.networkConnected || Core.networkType === "offline") return "Offline"
        if (Core.networkType === "ethernet") return "Ethernet (LAN)"
        if (Core.wifiConnectedSsid && Core.wifiConnectedSsid.length > 0) return "Wi-Fi • " + Core.wifiConnectedSsid
        if (Core.wifiEnabled) return "Wi-Fi • On"
        return "Connected"
    }

    function networkTooltipSub() {
        if (!Core.networkConnected || Core.networkType === "offline") {
            return Core.wifiEnabled ? "Wi-Fi On • Not connected" : (Core.networkLabel || "Disconnected")
        }
        if (Core.networkType === "ethernet") {
            return (Core.wifiConnectedSsid && Core.wifiConnectedSsid.length > 0)
                   ? ("Connected • Wi-Fi: " + Core.wifiConnectedSsid)
                   : "Connected"
        }
        return "Connected"
    }

    function bluetoothTooltipTitle() {
        if (!Core.bluetoothEnabled) return "Bluetooth • Off"
        if (Core.bluetoothConnectedName && Core.bluetoothConnectedName.length > 0) {
            return "Bluetooth • " + Core.bluetoothConnectedName
        }
        return "Bluetooth • On"
    }

    function bluetoothTooltipSub() {
        if (!Core.bluetoothEnabled) return "Click to open controls"
        const connected = Core.bluetoothDevices.filter(d => d.connected)
        if (!connected.length) return Core.bluetoothDevices.some(d => d.connected == null)
            ? "Connection status unavailable" : "Ready to connect"
        const device = connected[0]
        const battery = Bluetooth.battery(device)
        return Bluetooth.status(device) + " \u2022 " + (battery || "Battery unavailable")
            + (connected.length > 1 ? "  +" + (connected.length - 1) + " more" : "")
    }

    readonly property var primaryDiskItem: {
        const list = Core.disks || []
        const target = (Core.primaryDiskDrive || "C").toUpperCase()
        for (let i = 0; i < list.length; i++) {
            if ((list[i].letter || "").toUpperCase() === target) return list[i]
        }
        return list.length > 0 ? list[0] : null
    }

    function fmtCompactRate(kbps) {
        if (!kbps || kbps < 1) return "0K"
        if (kbps >= 1024) {
            const mb = kbps / 1024.0
            return (mb >= 10 ? mb.toFixed(0) : mb.toFixed(1)) + "M"
        }
        return Math.round(kbps) + "K"
    }

    readonly property var selectedCoin: {
        const c = Core.crypto
        if (!c || !c.coins || c.coins.length === 0) return null
        const idx = Math.max(0, Math.min(c.coins.length - 1, c.selected_index || 0))
        return c.coins[idx]
    }

    readonly property var pinnedTrayIcons: {
        const all = Core.trayApps || []
        let out = []
        for (let i = 0; i < all.length; i++) {
            if (all[i].pinned) out.push(all[i])
        }
        return out
    }

    readonly property int unpinnedTrayCount: {
        const all = Core.trayApps || []
        let n = 0
        for (let i = 0; i < all.length; i++) {
            if (!all[i].pinned) n++
        }
        return n
    }

    function statusClusterCenterY() {
        return anchorCoordOf(controlsAnchorItem)
    }

    function trayAnchorCenterY() {
        return trayAnchorItem ? anchorCoordOf(trayAnchorItem) : (isHorizontal ? width * 0.72 : height * 0.72)
    }

    // YASB-Style Grouped Running Windows ListModel (preserves stable order + zero scroll reset!)
    ListModel { id: runningModel }
    property string pressedRunningKey: ""
    property Item workspaceDropItem: null
    property bool workspaceDropTarget: false

    function isWorkspaceDrop(point) {
        if (!workspaceDropItem) return false
        const origin = workspaceDropItem.mapToGlobal(Qt.point(0, 0))
        return point.x >= origin.x && point.y >= origin.y
                && point.x <= origin.x + workspaceDropItem.width
                && point.y <= origin.y + workspaceDropItem.height
    }

    function workspaceAnchorCoord() {
        if (!workspaceDropItem) return 0
        const origin = workspaceDropItem.mapToItem(barRoot, 0, 0)
        return isHorizontal ? origin.x + workspaceDropItem.width * 0.5
                            : origin.y + workspaceDropItem.height * 0.5
    }

    property string pendingPeekJson: ""
    property real pendingPeekCoord: 200

    Timer {
        id: peekDelayTimer
        interval: 350
        repeat: false
        onTriggered: {
            if (barWin.pendingPeekJson.length > 0 && barWin.activePopoutSection.length === 0) {
                barWin.peekGroupRequested(barWin.pendingPeekJson, barWin.pendingPeekCoord)
            }
        }
    }

    function cancelPendingPeek() {
        peekDelayTimer.stop()
        pendingPeekJson = ""
        peekLeaveRequested()
    }

    function syncRunningModel() {
        if (pressedRunningKey) return
        const src = Core.runningWindows || []
        let groupOrder = []
        let groupMap = Object.create(null)
        for (let i = 0; i < src.length; i++) {
            const w = src[i]
            const gk = (w.group_key && w.group_key.length > 0)
                       ? w.group_key
                       : ((w.exe_path || w.exe_name || String(w.hwnd)).toLowerCase())
            if (!groupMap[gk]) {
                groupMap[gk] = {
                    group_key: gk,
                    primary_hwnd: w.hwnd,
                    primary_pid: w.pid || 0,
                    primary_process_created: w.process_created || "",
                    title: w.title,
                    exe_name: w.exe_name,
                    exe_path: w.exe_path,
                    active: !!w.active,
                    all_minimized: !!w.minimized,
                    windows: []
                }
                groupOrder.push(gk)
            }
            const g = groupMap[gk]
            g.windows.push({
                hwnd: w.hwnd,
                pid: w.pid || 0,
                process_created: w.process_created || "",
                title: w.title,
                exe_name: w.exe_name,
                exe_path: w.exe_path,
                group_key: gk,
                active: !!w.active,
                minimized: !!w.minimized
            })
            if (w.active) {
                g.active = true
                g.primary_hwnd = w.hwnd
                g.primary_pid = w.pid || 0
                g.primary_process_created = w.process_created || ""
                g.title = w.title
                g.exe_name = w.exe_name
                g.exe_path = w.exe_path
            }
            if (!w.minimized) {
                g.all_minimized = false
            }
        }

        const gLen = groupOrder.length
        for (let i = runningModel.count - 1; i >= 0; --i) {
            if (!groupMap[runningModel.get(i).group_key]) runningModel.remove(i)
        }
        for (let i = 0; i < gLen; i++) {
            const g = groupMap[groupOrder[i]]
            const wJson = JSON.stringify(g.windows)
            let existing = i
            while (existing < runningModel.count && runningModel.get(existing).group_key !== g.group_key) ++existing
            if (existing < runningModel.count) {
                if (existing !== i) runningModel.move(existing, i, 1)
                const cur = runningModel.get(i)
                if (cur.hwnd !== g.primary_hwnd) runningModel.setProperty(i, "hwnd", g.primary_hwnd)
                if (cur.pid !== g.primary_pid) runningModel.setProperty(i, "pid", g.primary_pid)
                if (cur.process_created !== g.primary_process_created) runningModel.setProperty(i, "process_created", g.primary_process_created)
                if (cur.title !== g.title) runningModel.setProperty(i, "title", g.title)
                if (cur.exe_name !== g.exe_name) runningModel.setProperty(i, "exe_name", g.exe_name)
                if (cur.exe_path !== g.exe_path) runningModel.setProperty(i, "exe_path", g.exe_path)
                if (cur.active !== g.active) runningModel.setProperty(i, "active", g.active)
                if (cur.minimized !== g.all_minimized) runningModel.setProperty(i, "minimized", g.all_minimized)
                if (cur.count !== g.windows.length) runningModel.setProperty(i, "count", g.windows.length)
                if (cur.windows_json !== wJson) runningModel.setProperty(i, "windows_json", wJson)
            } else {
                runningModel.insert(i, {
                    group_key: g.group_key,
                    hwnd: g.primary_hwnd,
                    pid: g.primary_pid,
                    process_created: g.primary_process_created,
                    title: g.title,
                    exe_name: g.exe_name,
                    exe_path: g.exe_path,
                    active: g.active,
                    minimized: g.all_minimized,
                    count: g.windows.length,
                    windows_json: wJson
                })
            }
        }
    }

    screen: targetScreen
    property bool geometryReady: false
    visible: geometryReady && !Core.fullscreenActive
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    onTargetScreenChanged: Qt.callLater(syncGeometryAndAppBar)

    Connections {
        target: WinSurface
        function onTaskbarGeometryChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
    }

    onVisibleChanged: {
        if (!visible) {
            hideTrayTooltip()
            hoveredPopoutSection = ""
        }
    }

    function batteryGlyph(pct, charging) {
        return BatteryGlyph.glyph(pct, charging)
    }

    function volumeGlyph(pct, muted) {
        if (muted || pct === 0) return "\uE74F"
        if (pct > 60) return "\uE767"
        if (pct > 25) return "\uE994"
        return "\uE993"
    }

    function volumeOpticalOffset(pct, muted) {
        if (muted || pct === 0) return 0
        if (pct > 60) return 0.5
        if (pct > 25) return 2.0
        return 3.0
    }

    function anchorCoordOf(item) {
        if (!item) return isHorizontal ? (width * 0.72) : (height * 0.72)
        const pt = item.mapToItem(barRoot, item.width * 0.5, item.height * 0.5)
        return isHorizontal ? pt.x : pt.y
    }

    function centerYOf(item) {
        return anchorCoordOf(item)
    }

    function syncGeometryAndAppBar() {
        const m = WinSurface.monitorMetrics(barWin, screenName, Core.taskbarHidden)
        let rx = 0, ry = 0, w = targetSize, h = m.height
        if (barEdge === "right") {
            rx = Math.max(0, m.width - targetSize)
            ry = 0
            w = targetSize
            h = m.height
        } else if (barEdge === "top") {
            rx = 0
            ry = 0
            w = m.width
            h = targetSize
        } else if (barEdge === "bottom") {
            rx = 0
            ry = Math.max(0, m.height - targetSize)
            w = m.width
            h = targetSize
        } else {
            rx = 0
            ry = 0
            w = targetSize
            h = m.height
        }

        if (Core.reserveWorkArea) {
            WinSurface.registerAppBar(barWin, screenName, barEdge, targetSize, Core.taskbarHidden)
        } else {
            WinSurface.unregisterAppBar(barWin)
        }
        WinSurface.placeFlushOnScreen(barWin, screenName, rx, ry, w, h)
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(barWin, true, false)
        WinSurface.registerShellLayer(barWin, screenName, "bar")
        syncGeometryAndAppBar()
        syncRunningModel()
        geometryReady = true
    }

    Component.onDestruction: {
        WinSurface.unregisterAppBar(barWin)
    }

    Connections {
        target: Core
        function onRunningWindowsChanged() {
            barWin.syncRunningModel()
        }
        function onLayoutConfigChanged() {
            Qt.callLater(barWin.syncGeometryAndAppBar)
        }
    }

    Connections {
        target: barWin.targetScreen
        ignoreUnknownSignals: true
        function onAvailableGeometryChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onDesktopGeometryChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onWidthChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onHeightChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onVirtualXChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onVirtualYChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onDevicePixelRatioChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
        function onLogicalPixelDensityChanged() { Qt.callLater(barWin.syncGeometryAndAppBar) }
    }

    // =========================================================================
    // CLICK-THROUGH FLOATING HOVER TOOLTIP (4-Edge Aware, Static-Size -> ZERO Flicker!)
    // =========================================================================
    Window {
        id: trayTooltipWin
        objectName: "barTooltipWindow"
        screen: barWin.targetScreen
        readonly property bool activeTip: barWin.visible && !barWin.osdActive && barWin.activePopoutSection.length === 0 && barWin.tooltipShown && barWin.tooltipText.length > 0
        Timer {
            running: trayTooltipWin.activeTip && barWin.bluetoothTip
            triggeredOnStart: true
            repeat: true
            interval: 15000
            onTriggered: Core.refreshBluetooth()
        }
        visible: barWin.visible && (activeTip || tipCard.opacity > 0)
        color: "transparent"
        flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool | Qt.WindowTransparentForInput

        readonly property int calcW: Math.min(320, Math.max(106, Math.max(tipMain.implicitWidth + (barWin.tooltipShowDot ? 16 : 0), tipSub.implicitWidth) + 24))
        readonly property int calcH: Math.max(28, Math.min(88, 14 + tipMain.implicitHeight + (tipSub.visible ? tipSub.implicitHeight + 2 : 0)))
        readonly property int tipGap: 6

        // Monitor-local coordinates: avoids and dodge rects are monitor-local, while QWindow
        // x/y are virtual-desktop coordinates (origin added only when placing the HWND).
        readonly property real originX: barWin.targetScreen && barWin.targetScreen.virtualX !== undefined
                                        ? barWin.targetScreen.virtualX : 0
        readonly property real originY: barWin.targetScreen && barWin.targetScreen.virtualY !== undefined
                                        ? barWin.targetScreen.virtualY : 0
        readonly property real barLocalX: barWin.x - originX
        readonly property real barLocalY: barWin.y - originY
        // Card-anchored target position: the transparent window hugs the card, so the
        // visual gap to the bar matches the vertical bar's 6px spacing on Top/Bottom too.
        function baseCardX() {
            const cw = trayTooltipWin.calcW, gap = trayTooltipWin.tipGap
            if (barWin.barEdge === "right") return barLocalX - cw - gap
            if (barWin.isHorizontal) {
                return Math.max(barLocalX + 10, Math.min(barLocalX + barWin.width - cw - 10,
                    Math.round(barLocalX + barWin.tooltipAnchorCoord - cw * 0.5)))
            }
            return barLocalX + barWin.width + gap
        }
        function baseCardY() {
            const ch = trayTooltipWin.calcH, gap = trayTooltipWin.tipGap
            if (barWin.barEdge === "top") return barLocalY + barWin.height + gap
            if (barWin.barEdge === "bottom") return barLocalY - ch - gap
            return Math.max(barLocalY + 10, Math.min(barLocalY + barWin.height - ch - 10,
                Math.round(barLocalY + barWin.tooltipAnchorCoord - ch * 0.5)))
        }
        readonly property var avoidedCard: {
            const base = { x: baseCardX(), y: baseCardY(), width: calcW, height: calcH }
            const obstacles = SurfaceLayout.pixelObstacles(barWin.avoidRects || [])
            if (!obstacles.length) return base
            const s = barWin.targetScreen
            const bounds = s ? { x: 0, y: 0, width: s.width, height: s.height }
                             : { x: barLocalX, y: barLocalY, width: barWin.width, height: barWin.height }
            return SurfaceLayout.avoid(base, obstacles, bounds, 8)
        }
        x: Math.round(originX + avoidedCard.x)
        y: Math.round(originY + avoidedCard.y)
        width: 324
        height: 92
        Behavior on x { enabled: trayTooltipWin.activeTip; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        Behavior on y { enabled: trayTooltipWin.activeTip; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
        // Base (non-dodged) rect so notifications can dodge tooltips without a feedback loop.
        readonly property var baseScreenRect: {
            if (!trayTooltipWin.activeTip) return { x: 0, y: 0, width: 0, height: 0 }
            return { x: baseCardX(), y: baseCardY(), width: calcW, height: calcH }
        }

        Component.onCompleted: {
            WinSurface.configureShellWindow(trayTooltipWin, true, true)
            WinSurface.registerShellLayer(trayTooltipWin, screenName, "tooltip")
        }

        StyledRect {
            id: tipCard
            x: 0
            y: 0
            width: trayTooltipWin.calcW
            height: trayTooltipWin.calcH
            radius: 10
            opacity: trayTooltipWin.activeTip ? 1.0 : 0.0
            color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.96)
            border.width: 1
            border.color: Qt.rgba(barWin.tooltipAccent.r, barWin.tooltipAccent.g, barWin.tooltipAccent.b, 0.58)

            Behavior on opacity { NumberAnimation { duration: 110 } }

            Column {
                anchors.centerIn: parent
                width: parent.width - 16
                spacing: 1
                Row {
                    width: parent.width
                    spacing: 6
                    Rectangle {
                        visible: barWin.tooltipShowDot && !barWin.bluetoothTip
                        anchors.verticalCenter: parent.verticalCenter
                        width: 7
                        height: 7
                        radius: 3.5
                        color: barWin.tooltipAccent
                    }
                    FluentIcon {
                        visible: barWin.bluetoothTip
                        glyph: "\uE702"; size: 12; color: barWin.tooltipAccent
                        anchors.verticalCenter: parent.verticalCenter
                    }
                    Text {
                        id: tipMain
                        width: parent.width - (barWin.bluetoothTip ? 18 : barWin.tooltipShowDot ? 13 : 0)
                        text: barWin.bluetoothTip ? barWin.bluetoothTooltipTitle() : barWin.tooltipText
                        textFormat: Text.PlainText
                        font.pixelSize: 11
                        font.bold: true
                        color: barWin.tooltipShowDot ? barWin.tooltipAccent : Theme.textPrimary
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                }
                Text {
                    id: tipSub
                    width: parent.width
                    visible: text.length > 0
                    text: barWin.bluetoothTip ? barWin.bluetoothTooltipSub() : barWin.tooltipSub
                    textFormat: Text.PlainText
                    font.pixelSize: 9
                    color: Theme.textSecondary
                    opacity: 0.88
                    wrapMode: Text.Wrap
                    maximumLineCount: 3
                    elide: Text.ElideRight
                }
            }
        }
    }

    // =========================================================================
    // MODULAR WIDGET COMPONENTS (Adaptive Vertical + Horizontal + Bar Styles!)
    // =========================================================================

    // 1. X1 Dashboard Button
    Component {
        id: compX1
        X1WidgetVisual {
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            imageSource: barWin.presentation.x1_media_source || ""
            cropZoom: Number(barWin.presentation.x1_media_zoom === undefined ? 1 : barWin.presentation.x1_media_zoom)
            cropX: Number(barWin.presentation.x1_media_x || 0)
            cropY: Number(barWin.presentation.x1_media_y || 0)
            widgetStyle: barWin.widgetStyle
            adaptiveBar: barWin.adaptiveBar
            textScale: barWin.fScale
            onActivated: barWin.openDashboardTabRequested(0)
        }
    }

    // 2. App Launcher Search Button
    Component {
        id: compSearch
        StyledRect {
            id: searchPill
            Component.onCompleted: barWin.searchAnchorItem = searchPill
            Component.onDestruction: if (barWin.searchAnchorItem === searchPill) barWin.searchAnchorItem = null
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            radius: barWin.pillRadius(width, height)
            readonly property bool isAct: barWin.activePopoutSection === "search"
            color: barWin.pillBg(isAct, searchArea.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            FluentIcon {
                anchors.centerIn: parent
                glyph: "\uE721"
                size: barWin.isz(14)
                color: searchPill.isAct ? Theme.textOnAccent : Theme.textSecondary
            }

            MouseArea {
                id: searchArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: if ((Core.presentationConfig.launcher_position || "bottom") !== "bottom") barWin.scheduleHoverPopout("search", searchPill)
                onExited: barWin.cancelHoverPopout("search")
                onClicked: { barWin.acceptHoverClick(); barWin.toggleLauncherRequested() }
            }
        }
    }

    // 2b. Launchpad Grid Button
    Component {
        id: compLaunchpad
        StyledRect {
            id: launchpadPill
            Component.onCompleted: barWin.launchpadAnchorItem = launchpadPill
            Component.onDestruction: if (barWin.launchpadAnchorItem === launchpadPill) barWin.launchpadAnchorItem = null
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            radius: barWin.pillRadius(width, height)
            readonly property bool isAct: barWin.activePopoutSection === "launchpad"
            color: barWin.pillBg(isAct, lpBtnMa.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            Grid {
                anchors.centerIn: parent
                columns: 3
                spacing: Math.max(2, Math.round(2.5 * barWin.iScale))
                Repeater {
                    model: 9
                    Rectangle {
                        width: Math.max(2.5, Math.round(3 * barWin.iScale))
                        height: width
                        radius: width * 0.5
                        color: launchpadPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                    }
                }
            }

            MouseArea {
                id: lpBtnMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: if (Core.presentationConfig.launchpad_mode === "drawer") barWin.scheduleHoverPopout("launchpad", launchpadPill)
                onExited: barWin.cancelHoverPopout("launchpad")
                onClicked: { barWin.acceptHoverClick(); barWin.toggleLaunchpadRequested() }
            }
        }
    }

    // 2c. Wallpaper Switcher Pill
    Component {
        id: compWallpaper
        StyledRect {
            id: wpPill
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            radius: barWin.pillRadius(width, height)
            readonly property bool isAct: barWin.activePopoutSection === "wallpaper"
            color: barWin.pillBg(isAct, wpBtnMa.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            FluentIcon {
                anchors.centerIn: parent
                glyph: "\uEB9F"
                size: barWin.isz(14)
                color: wpPill.isAct ? Theme.textOnAccent : Theme.textSecondary
            }

            MouseArea {
                id: wpBtnMa
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("wallpaper", wpPill)
                onExited: barWin.cancelHoverPopout("wallpaper")
                onClicked: function(mouse) {
                    barWin.cancelHoverPopout("wallpaper")
                    if (mouse.button === Qt.RightButton) {
                        Core.randomWallpaper()
                    } else {
                        barWin.openLeftPopoutRequested("wallpaper", barWin.anchorCoordOf(wpPill))
                    }
                }
                onWheel: function(wheel) {
                    if (wheel.angleDelta.y !== 0) {
                        Core.cycleWallpaper(wheel.angleDelta.y < 0 ? 1 : -1)
                    }
                    wheel.accepted = true
                }
            }
        }
    }

    // 3. Virtual Desktops Switcher (Adapts Column <-> Row automatically!)
    Component {
        id: compWorkspaces
        StyledRect {
            id: workspacePill
            width: barWin.isHorizontal ? Math.max(barWin.pillSize, wsRow.implicitWidth + 14) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : Math.max(barWin.pillSize, wsCol.implicitHeight + 14)
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: barWin.workspaceDropTarget
                   ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.25)
                   : barWin.pillBg(false, false, false)
            border.width: barWin.workspaceDropTarget ? 2 : barWin.pillBorderW(false)
            border.color: barWin.workspaceDropTarget ? Theme.accent : barWin.pillBorderCol()

            Component.onCompleted: barWin.workspaceDropItem = workspacePill
            Component.onDestruction: if (barWin.workspaceDropItem === workspacePill) barWin.workspaceDropItem = null

            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.NoButton
                onWheel: function(wheel) {
                    if (wheel.angleDelta.y !== 0) {
                        barWin.workspaceRequested(0, wheel.angleDelta.y < 0 ? 1 : -1)
                    }
                    wheel.accepted = true
                }
            }

            Column {
                id: wsCol
                visible: !barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 6

                Repeater {
                    model: !barWin.isHorizontal ? Core.desktops : []
                    delegate: StyledRect {
                        required property var modelData
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: modelData.active ? 10 : 8
                        height: modelData.active ? 22 : (modelData.occupied ? 11 : 8)
                        radius: 5
                        color: modelData.active
                               ? Theme.accent
                               : (modelData.occupied
                                  ? Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.58)
                                  : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.28))

                        Behavior on height { Anim {} }
                        Behavior on width { Anim {} }

                        MouseArea {
                            anchors.fill: parent
                            anchors.margins: -5
                            acceptedButtons: Qt.LeftButton | Qt.RightButton
                            cursorShape: Qt.PointingHandCursor
                            onClicked: function(mouse) {
                                if (mouse.button === Qt.RightButton) {
                                    barWin.openDesktopMenuRequested(modelData.index, modelData.name, barWin.anchorCoordOf(parent))
                                } else {
                                    barWin.workspaceRequested(modelData.index, 0)
                                }
                            }
                        }
                    }
                }
            }

            Row {
                id: wsRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 6

                Repeater {
                    model: barWin.isHorizontal ? Core.desktops : []
                    delegate: StyledRect {
                        required property var modelData
                        anchors.verticalCenter: parent.verticalCenter
                        width: modelData.active ? 22 : (modelData.occupied ? 11 : 8)
                        height: modelData.active ? 10 : 8
                        radius: 5
                        color: modelData.active
                               ? Theme.accent
                               : (modelData.occupied
                                  ? Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.58)
                                  : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.28))

                        Behavior on width { Anim {} }
                        Behavior on height { Anim {} }

                        MouseArea {
                            anchors.fill: parent
                            anchors.margins: -5
                            acceptedButtons: Qt.LeftButton | Qt.RightButton
                            cursorShape: Qt.PointingHandCursor
                            onClicked: function(mouse) {
                                if (mouse.button === Qt.RightButton) {
                                    barWin.openDesktopMenuRequested(modelData.index, modelData.name, barWin.anchorCoordOf(parent))
                                } else {
                                    barWin.workspaceRequested(modelData.index, 0)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. Running Software Taskbar (Vertical & Horizontal ListView!)
    Component {
        id: compTaskbar
        StyledRect {
            visible: runningModel.count > 0
            readonly property int itemStep: Math.max(26, Math.round(28 * barWin.iScale))
            readonly property int maxTaskbarSpan: barWin.isHorizontal
                                                  ? Math.max(96, Math.min(340, barWin.width - 780))
                                                  : Math.max(66, Math.min(220, barWin.height - 600))
            width: barWin.isHorizontal
                   ? (visible ? Math.min(maxTaskbarSpan, runningModel.count * (itemStep + 2) + 10) : 0)
                   : barWin.pillSize
            height: barWin.isHorizontal
                    ? barWin.pillSize
                    : (visible ? Math.min(maxTaskbarSpan, runningModel.count * (itemStep + 2) + 10) : 0)
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: barWin.pillBg(false, false, false)
            border.width: barWin.pillBorderW(false)
            border.color: barWin.pillBorderCol()
            clip: true

            ListView {
                id: taskbarList
                anchors.fill: parent
                anchors.margins: 4
                orientation: barWin.isHorizontal ? ListView.Horizontal : ListView.Vertical
                spacing: 2
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                interactive: barWin.isHorizontal ? (contentWidth > width) : (contentHeight > height)
                model: runningModel
                property int dropIndex: -1
                property bool reordering: false
                cacheBuffer: 32 * (parent.itemStep + spacing)
                Component.onDestruction: barWin.pressedRunningKey = ""
                Component.onCompleted: barWin.syncRunningModel()

                onMovingChanged: {
                    if (moving) barWin.cancelPendingPeek()
                }

                delegate: Item {
                    id: taskItem
                    Accessible.role: Accessible.Button
                    Accessible.name: model.title || model.exe_name || "Running app"
                    Accessible.description: "Use the configured workspace shortcut to move the foreground window to another desktop."
                    opacity: taskMa.dragged && taskMa.pressed ? 0.45 : 1
                    Rectangle {
                        anchors.fill: parent
                        visible: taskbarList.dropIndex === index && model.group_key !== barWin.pressedRunningKey
                        color: "transparent"
                        border.color: Theme.accent
                        border.width: 2
                        radius: 7
                    }
                    width: barWin.isHorizontal ? (Math.max(26, Math.round(28 * barWin.iScale))) : taskbarList.width
                    height: barWin.isHorizontal ? taskbarList.height : (Math.max(26, Math.round(28 * barWin.iScale)))

                    // Edge-adapted active / grouped indicator (explicit x/y -> zero anchor-sticking when moving bar!)
                    Rectangle {
                        visible: !barWin.isHorizontal
                        x: barWin.barEdge === "right" ? (parent.width - width) : 0
                        y: Math.round((parent.height - height) * 0.5)
                        width: 3
                        height: model.active ? (model.count > 1 ? 10 : 14) : 5
                        radius: 1.5
                        color: model.active ? Theme.accent : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.45)
                        Behavior on height { Anim { duration: 140 } }
                    }

                    Rectangle {
                        visible: barWin.isHorizontal
                        x: Math.round((parent.width - width) * 0.5)
                        y: barWin.barEdge === "bottom" ? (parent.height - height) : 0
                        width: model.active ? (model.count > 1 ? 10 : 14) : 5
                        height: 3
                        radius: 1.5
                        color: model.active ? Theme.accent : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.45)
                        Behavior on width { Anim { duration: 140 } }
                    }

                    StyledRect {
                        anchors.centerIn: parent
                        width: Math.min(parent.width - 2, Math.max(22, Math.round(26 * barWin.iScale)))
                        height: Math.min(parent.height - 2, Math.max(22, Math.round(26 * barWin.iScale)))
                        radius: 7
                        color: model.active
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.24)
                               : (taskMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")

                        Image {
                            id: taskIcon
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 5, barWin.isz(19))
                            height: width
                            sourceSize.width: 32
                            sourceSize.height: 32
                            smooth: true
                            asynchronous: true
                            cache: false
                            source: "image://appicon/" + encodeURIComponent("hwnd:" + model.hwnd + "|" + (model.exe_path || "") + "|" + model.group_key)
                            opacity: model.minimized ? 0.50 : 1.0
                            visible: status === Image.Ready
                        }

                        FluentIcon {
                            anchors.centerIn: parent
                            visible: taskIcon.status !== Image.Ready
                            glyph: "\uE737"
                            size: barWin.isz(13)
                            color: model.active ? Theme.accent : Theme.textSecondary
                            opacity: model.minimized ? 0.50 : 1.0
                        }

                        Rectangle {
                            visible: model.count > 1
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.rightMargin: -2
                            anchors.bottomMargin: -2
                            width: 12
                            height: 12
                            radius: 6
                            color: model.active ? Theme.accent : Theme.surfaceContainerHigh
                            border.width: 1
                            border.color: Theme.surface

                            Text {
                                anchors.centerIn: parent
                                text: model.count > 9 ? "9+" : String(model.count)
                                font.pixelSize: 8
                                font.bold: true
                                color: model.active ? Theme.textOnAccent : Theme.textPrimary
                            }
                        }
                    }

                    MouseArea {
                        id: taskMa
                        anchors.fill: parent
                        hoverEnabled: true
                        preventStealing: true
                        property point startPoint
                        property point pointer
                        property point barPointer
                        property bool dragged: false
                        function updateDrop() {
                            const p = taskMa.pointer
                            const list = taskbarList
                            barWin.workspaceDropTarget = barWin.isWorkspaceDrop(taskMa.barPointer)
                            if (p.x < 0 || p.y < 0 || p.x >= list.width || p.y >= list.height) {
                                list.dropIndex = -1
                                return
                            }
                            const horizontal = barWin.isHorizontal
                            const pos = horizontal ? p.x + list.contentX - list.originX : p.y + list.contentY - list.originY
                            list.dropIndex = Math.min(list.count - 1, Math.floor((pos + list.spacing / 2) / (list.parent.itemStep + list.spacing)))
                        }
                        function endGesture() {
                            taskbarList.reordering = false
                            taskbarList.dropIndex = -1
                            barWin.pressedRunningKey = ""
                            barWin.workspaceDropTarget = false
                            Qt.callLater(barWin.syncRunningModel)
                        }
                        onPressed: function(mouse) {
                            dragged = false
                            if (mouse.button !== Qt.LeftButton) return
                            taskbarList.cancelFlick()
                            barWin.pressedRunningKey = model.group_key
                            startPoint = mapToItem(taskbarList, mouse.x, mouse.y)
                            barWin.cancelPendingPeek()
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed || !(mouse.buttons & Qt.LeftButton)) return
                            pointer = mapToItem(taskbarList, mouse.x, mouse.y)
                            barPointer = mapToGlobal(Qt.point(mouse.x, mouse.y))
                            if (!dragged && Math.abs(pointer.x - startPoint.x) + Math.abs(pointer.y - startPoint.y) < Math.max(8, Qt.styleHints.startDragDistance)) return
                            dragged = true
                            taskbarList.reordering = true
                            updateDrop()
                        }
                        Timer {
                            interval: 60
                            repeat: true
                            running: taskMa.pressed && taskbarList.reordering && taskbarList.dropIndex >= 0
                            onTriggered: {
                                const list = taskbarList
                                const horizontal = barWin.isHorizontal
                                const pos = horizontal ? taskMa.pointer.x : taskMa.pointer.y
                                const span = horizontal ? list.width : list.height
                                const delta = pos < 10 ? -8 : pos > span - 10 ? 8 : 0
                                if (!delta) return
                                const origin = horizontal ? list.originX : list.originY
                                const end = origin + (horizontal ? list.contentWidth : list.contentHeight) - span
                                const next = Math.max(origin, Math.min(end, (horizontal ? list.contentX : list.contentY) + delta))
                                if (horizontal) list.contentX = next
                                else list.contentY = next
                                taskMa.updateDrop()
                            }
                        }
                        onCanceled: endGesture()
                        onReleased: function(mouse) {
                            if (mouse.button !== Qt.LeftButton) return
                            if (dragged) {
                                pointer = mapToItem(taskbarList, mouse.x, mouse.y)
                                barPointer = mapToGlobal(Qt.point(mouse.x, mouse.y))
                                updateDrop()
                                const to = taskbarList.dropIndex
                                if (barWin.workspaceDropTarget) {
                                    barWin.moveAppToDesktopRequested(barWin.pressedRunningKey, barWin.workspaceAnchorCoord())
                                } else if (to >= 0 && to !== index) {
                                    Core.moveRunningApp(barWin.pressedRunningKey, runningModel.get(to).group_key)
                                }
                            }
                            endGesture()
                        }
                        acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                        cursorShape: taskbarList.reordering ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                        onEntered: {
                            if (barWin.pressedRunningKey) return
                            barWin.pendingPeekJson = model.windows_json
                            barWin.pendingPeekCoord = barWin.anchorCoordOf(taskItem)
                            peekDelayTimer.restart()
                        }
                        onExited: {
                            peekDelayTimer.stop()
                            barWin.peekLeaveRequested()
                        }
                        onWheel: function(wheel) {
                            barWin.cancelPendingPeek()
                            if (barWin.isHorizontal) {
                                if (taskbarList.contentWidth > taskbarList.width) {
                                    const nextX = taskbarList.contentX - (wheel.angleDelta.y > 0 ? 30 : -30)
                                    taskbarList.contentX = Math.max(taskbarList.originX, Math.min(taskbarList.originX + taskbarList.contentWidth - taskbarList.width, nextX))
                                    wheel.accepted = true
                                } else {
                                    wheel.accepted = false
                                }
                            } else {
                                if (taskbarList.contentHeight > taskbarList.height) {
                                    const nextY = taskbarList.contentY - (wheel.angleDelta.y > 0 ? 30 : -30)
                                    taskbarList.contentY = Math.max(taskbarList.originY, Math.min(taskbarList.originY + taskbarList.contentHeight - taskbarList.height, nextY))
                                    wheel.accepted = true
                                } else {
                                    wheel.accepted = false
                                }
                            }
                        }
                        onClicked: function(mouse) {
                            if (dragged) return
                            peekDelayTimer.stop()
                            if (mouse.button === Qt.RightButton) {
                                barWin.acceptHoverClick()
                                barWin.cancelPendingPeek()
                                barWin.openTaskMenuRequested(JSON.parse(model.windows_json), barWin.anchorCoordOf(taskItem), model.group_key)
                                return
                            }
                            if (mouse.button === Qt.MiddleButton) {
                                Core.closeWindowChecked(model.hwnd, model.pid, model.exe_path, model.process_created)
                                return
                            }
                            if (model.count > 1) {
                                let wins = []
                                try { wins = JSON.parse(model.windows_json) } catch (e) {}
                                if (wins.length > 1) {
                                    let activePos = -1
                                    for (let k = 0; k < wins.length; k++) {
                                        if (wins[k].active) { activePos = k; break }
                                    }
                                    if (activePos >= 0) {
                                        const nextWin = wins[(activePos + 1) % wins.length]
                                        Core.activateWindow(nextWin.hwnd)
                                        return
                                    }
                                }
                            }
                            Core.activateWindow(model.hwnd)
                        }
                    }
                }
            }
        }
    }

    // 5. Bar Clock Widget (5 Distinct Styles: stacked | pill | minimal | badge | inline!)
    component ClockLabel: Text {
        id: label
        TextMetrics {
            id: metrics
            font: label.font
            text: label.text
            renderType: label.renderType
        }
        // Preserve the line box for layout, but center the painted glyphs within it.
        transform: Translate {
            y: metrics.tightBoundingRect.height > 0
               ? label.height / 2 - label.baselineOffset - metrics.tightBoundingRect.y - metrics.tightBoundingRect.height / 2
               : 0
        }
    }

    Component {
        id: compClock
        StyledRect {
            id: clockPill
            readonly property bool isAct: barWin.activePopoutSection === "clock"
            readonly property string st: barWin.clockStyle
            readonly property string hh: Core.timeHm.length >= 2 ? Core.timeHm.slice(0, 2) : "--"
            readonly property string mm: Core.timeHm.length >= 5 ? Core.timeHm.slice(3, 5) : "--"
            readonly property bool hasAp: Core.timeAmPm.length > 0

            width: barWin.isHorizontal
                   ? Math.max(barWin.pillSize + 24, clockHRow.implicitWidth + 18)
                   : barWin.pillSize
            height: barWin.isHorizontal
                    ? barWin.pillSize
                    : Math.max(barWin.pillSize + 14, clockVCol.implicitHeight + 12)
            implicitWidth: width
            implicitHeight: height
            radius: st === "pill" ? Math.round(Math.min(width, height) * 0.5) : barWin.pillRadius(width, height)
            color: {
                if (isAct) return Theme.accent
                if (st === "minimal") return clockArea.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                if (st === "pill") return clockArea.containsMouse ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.34) : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                return barWin.pillBg(false, clockArea.containsMouse, false)
            }
            border.width: st === "pill" ? 1 : (st === "minimal" ? 0 : barWin.pillBorderW(isAct))
            border.color: st === "pill" ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45) : barWin.pillBorderCol()

            // VERTICAL BAR CLOCK (Left / Right)
            Column {
                id: clockVCol
                visible: !barWin.isHorizontal
                anchors.centerIn: parent
                spacing: clockPill.st === "badge" ? 2 : 1

                // Style: BADGE (Split two-tone Material You block!)
                Rectangle {
                    visible: clockPill.st === "badge"
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: barWin.pillSize - 8
                    height: barWin.fs(15) + 6
                    radius: 7
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.accent
                    ClockLabel {
                        anchors.centerIn: parent
                        text: clockPill.hh
                        font.pixelSize: barWin.fs(14)
                        font.weight: Font.Black
                        color: clockPill.isAct ? Theme.accent : Theme.textOnAccent
                    }
                }
                Rectangle {
                    visible: clockPill.st === "badge"
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: barWin.pillSize - 8
                    height: barWin.fs(15) + 6
                    radius: 7
                    color: clockPill.isAct ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.24) : Theme.surfaceContainerHigh
                    ClockLabel {
                        anchors.centerIn: parent
                        text: clockPill.mm
                        font.pixelSize: barWin.fs(14)
                        font.weight: Font.Black
                        color: clockPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                    }
                }

                // Style: STACKED / PILL / MINIMAL / INLINE
                ClockLabel {
                    visible: clockPill.st !== "badge"
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: clockPill.hh
                    font.pixelSize: barWin.fs(clockPill.st === "minimal" ? 16 : 15)
                    font.weight: clockPill.st === "pill" ? Font.Black : Font.Bold
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
                Rectangle {
                    visible: clockPill.st === "stacked" || clockPill.st === "pill"
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: clockPill.st === "pill" ? 10 : 14
                    height: 2
                    radius: 1
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.accent
                }
                ClockLabel {
                    visible: clockPill.st !== "badge"
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: clockPill.mm
                    font.pixelSize: barWin.fs(clockPill.st === "minimal" ? 16 : 15)
                    font.weight: clockPill.st === "pill" ? Font.Black : Font.Bold
                    color: clockPill.isAct
                           ? Theme.textOnAccent
                           : (clockPill.st === "minimal" ? Theme.accent : Theme.accentSecondary)
                }
                ClockLabel {
                    visible: clockPill.hasAp
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: Core.timeAmPm
                    font.pixelSize: barWin.fs(8)
                    font.bold: true
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.accent
                }
                ClockLabel {
                    visible: clockPill.st === "inline"
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: Core.dateShort.slice(0, 3)
                    font.pixelSize: barWin.fs(8)
                    font.bold: true
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                }
            }

            // HORIZONTAL BAR CLOCK (Top / Bottom)
            Row {
                id: clockHRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                height: barWin.pillSize
                spacing: 5

                Rectangle {
                    visible: clockPill.st === "badge"
                    anchors.verticalCenter: parent.verticalCenter
                    width: bdgTxt.implicitWidth + 12
                    height: Math.min(barWin.pillSize - 4, bdgTxt.implicitHeight + 6)
                    radius: 7
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.accent
                    ClockLabel {
                        id: bdgTxt
                        anchors.centerIn: parent
                        text: clockPill.hh + ":" + clockPill.mm
                        font.pixelSize: barWin.fs(12)
                        font.weight: Font.Black
                        color: clockPill.isAct ? Theme.accent : Theme.textOnAccent
                    }
                }

                ClockLabel {
                    visible: clockPill.st !== "badge"
                    anchors.verticalCenter: parent.verticalCenter
                    font.family: "Segoe UI"
                    font.features: ({"tnum": 1})
                    text: clockPill.hh + ":" + clockPill.mm
                    font.pixelSize: barWin.fs(13)
                    font.weight: (clockPill.st === "pill" || clockPill.st === "minimal") ? Font.Black : Font.Bold
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }

                ClockLabel {
                    visible: clockPill.hasAp
                    anchors.verticalCenter: parent.verticalCenter
                    text: Core.timeAmPm
                    font.pixelSize: barWin.fs(9)
                    font.bold: true
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.accent
                }

                ClockLabel {
                    visible: clockPill.st === "inline"
                    anchors.verticalCenter: parent.verticalCenter
                    text: "• " + Core.dateShort
                    font.pixelSize: barWin.fs(10)
                    font.bold: true
                    color: clockPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                }
            }

            MouseArea {
                id: clockArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("clock", clockPill)
                onExited: barWin.cancelHoverPopout("clock")
                onClicked: { barWin.cancelHoverPopout("clock"); barWin.openLeftPopoutRequested("clock", barWin.anchorCoordOf(clockPill)) }
            }
        }
    }

    // 6. Compact Weather Pill
    Component {
        id: compWeather
        StyledRect {
            id: weatherPill
            readonly property bool isAct: barWin.activePopoutSection === "weather"
            width: barWin.isHorizontal ? Math.max(barWin.pillSize + 24, Math.round(62 * barWin.fScale)) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : Math.max(38, Math.round(38 * barWin.fScale))
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: barWin.pillBg(isAct, weatherMa.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            Column {
                visible: !barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 2
                WeatherIcon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    kind: (Core.weather && Core.weather.icon_kind) ? Core.weather.icon_kind : "cloudy"
                    size: barWin.isz(15)
                    color: weatherPill.isAct ? Theme.textOnAccent : Theme.accent
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: (Core.weather && Core.weather.available) ? (Core.weather.temp_c + "°") : "--°"
                    font.pixelSize: barWin.fs(10)
                    font.bold: true
                    color: weatherPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
            }

            Row {
                id: weatherHRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 4
                WeatherIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    kind: (Core.weather && Core.weather.icon_kind) ? Core.weather.icon_kind : "cloudy"
                    size: barWin.isz(15)
                    color: weatherPill.isAct ? Theme.textOnAccent : Theme.accent
                }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: (Core.weather && Core.weather.available) ? (Core.weather.temp_c + "°") : "--°"
                    font.pixelSize: barWin.fs(11)
                    font.bold: true
                    color: weatherPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
            }

            MouseArea {
                id: weatherMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("weather", weatherPill)
                onExited: barWin.cancelHoverPopout("weather")
                onClicked: { barWin.cancelHoverPopout("weather"); barWin.openLeftPopoutRequested("weather", barWin.anchorCoordOf(weatherPill)) }
            }
        }
    }

    // 7. Crypto Price Pill
    Component {
        id: compCrypto
        StyledRect {
            id: cryptoPill
            readonly property bool isAct: barWin.activePopoutSection === "crypto"
            readonly property bool isUp: barWin.selectedCoin ? (barWin.selectedCoin.change_24h >= 0) : true
            width: barWin.isHorizontal ? Math.max(barWin.pillSize + 36, Math.round(86 * barWin.fScale)) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : Math.max(38, Math.round(38 * barWin.fScale))
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: barWin.pillBg(isAct, cryptoMa.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            Column {
                visible: !barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 1
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: barWin.selectedCoin ? barWin.selectedCoin.symbol : "BTC"
                    font.pixelSize: barWin.fs(9)
                    font.bold: true
                    color: cryptoPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: 1
                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: cryptoPill.isUp ? "\uE74A" : "\uE74B"
                        size: barWin.isz(8)
                        color: cryptoPill.isAct ? Theme.textOnAccent : (cryptoPill.isUp ? Theme.positive : "#F38BA8")
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: barWin.selectedCoin ? Math.abs(barWin.selectedCoin.change_24h).toFixed(1) + "%" : "--"
                        font.pixelSize: barWin.fs(8)
                        font.bold: true
                        color: cryptoPill.isAct ? Theme.textOnAccent : (cryptoPill.isUp ? Theme.positive : "#F38BA8")
                    }
                }
            }

            Row {
                id: cryptoHRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 4
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: barWin.selectedCoin ? barWin.selectedCoin.symbol : "BTC"
                    font.pixelSize: barWin.fs(10)
                    font.bold: true
                    color: cryptoPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
                FluentIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    glyph: cryptoPill.isUp ? "\uE74A" : "\uE74B"
                    size: barWin.isz(9)
                    color: cryptoPill.isAct ? Theme.textOnAccent : (cryptoPill.isUp ? Theme.positive : "#F38BA8")
                }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: barWin.selectedCoin ? Math.abs(barWin.selectedCoin.change_24h).toFixed(1) + "%" : "--"
                    font.pixelSize: barWin.fs(10)
                    font.bold: true
                    color: cryptoPill.isAct ? Theme.textOnAccent : (cryptoPill.isUp ? Theme.positive : "#F38BA8")
                }
            }

            MouseArea {
                id: cryptoMa
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("crypto", cryptoPill)
                onExited: barWin.cancelHoverPopout("crypto")
                onClicked: function(mouse) {
                    barWin.cancelHoverPopout("crypto")
                    if (mouse.button === Qt.RightButton) Core.toggleCryptoCurrency()
                    else barWin.openLeftPopoutRequested("crypto", barWin.anchorCoordOf(cryptoPill))
                }
                onWheel: function(wheel) {
                    if (wheel.angleDelta.y !== 0) Core.cycleCryptoCoin(wheel.angleDelta.y < 0 ? 1 : -1)
                    wheel.accepted = true
                }
            }
        }
    }

    // 7b. Disk Storage Pill
    Component {
        id: compDisk
        StyledRect {
            id: diskPill
            readonly property bool isAct: barWin.activePopoutSection === "disk"
            readonly property var drv: barWin.primaryDiskItem
            readonly property int pct: drv ? drv.used_percent : 0
            readonly property color usageCol: pct >= 88 ? Theme.error : (pct >= 70 ? Theme.warning : Theme.accent)
            width: barWin.isHorizontal ? Math.max(barWin.pillSize + 28, Math.round(70 * barWin.fScale)) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : Math.max(38, Math.round(38 * barWin.fScale))
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: barWin.pillBg(isAct, diskMa.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            Column {
                visible: !barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 1
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: drv ? (drv.letter + ":") : "C:"
                    font.pixelSize: barWin.fs(9)
                    font.bold: true
                    color: diskPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: drv ? (drv.used_percent + "%") : "--"
                    font.pixelSize: barWin.fs(9)
                    font.bold: true
                    color: diskPill.isAct ? Theme.textOnAccent : diskPill.usageCol
                }
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.max(18, barWin.pillSize - 14)
                    height: 3
                    radius: 1.5
                    color: diskPill.isAct
                           ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.30)
                           : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30)
                    Rectangle {
                        width: parent.width * Math.max(0.05, Math.min(1.0, diskPill.pct / 100.0))
                        height: parent.height
                        radius: 1.5
                        color: diskPill.isAct ? Theme.textOnAccent : diskPill.usageCol
                    }
                }
            }

            Row {
                id: diskHRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 4
                FluentIcon {
                    anchors.verticalCenter: parent.verticalCenter
                    glyph: "\uEDA2"
                    size: barWin.isz(12)
                    color: diskPill.isAct ? Theme.textOnAccent : diskPill.usageCol
                }
                Text {
                    anchors.verticalCenter: parent.verticalCenter
                    text: (drv ? (drv.letter + ": " + drv.used_percent + "%") : "C: --")
                    font.pixelSize: barWin.fs(10)
                    font.bold: true
                    color: diskPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                }
            }

            MouseArea {
                id: diskMa
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("disk", diskPill)
                onExited: barWin.cancelHoverPopout("disk")
                onClicked: function(mouse) {
                    barWin.cancelHoverPopout("disk")
                    if (mouse.button === Qt.RightButton) Core.openDrivePath(Core.primaryDiskDrive || "C")
                    else barWin.openLeftPopoutRequested("disk", barWin.anchorCoordOf(diskPill))
                }
            }
        }
    }

    // 7c. Live Network Traffic Pill
    Component {
        id: compTraffic
        StyledRect {
            id: trafficPill
            readonly property bool isAct: barWin.activePopoutSection === "traffic"
            readonly property real downK: (Core.traffic && Core.traffic.down_kbps) ? Core.traffic.down_kbps : 0
            readonly property real upK: (Core.traffic && Core.traffic.up_kbps) ? Core.traffic.up_kbps : 0
            width: barWin.isHorizontal ? Math.max(barWin.pillSize + 62, Math.round(106 * barWin.fScale)) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : Math.max(40, Math.round(40 * barWin.fScale))
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: isAct
                   ? Theme.accent
                   : (!Core.networkConnected
                      ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.22)
                      : barWin.pillBg(false, trafficMa.containsMouse, false))
            border.width: !Core.networkConnected ? 1 : barWin.pillBorderW(isAct)
            border.color: !Core.networkConnected ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.65) : barWin.pillBorderCol()

            Column {
                visible: !barWin.isHorizontal && !Core.networkConnected
                anchors.centerIn: parent
                spacing: 1
                FluentIcon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    glyph: "\uF384"
                    size: barWin.isz(13)
                    color: trafficPill.isAct ? Theme.textOnAccent : Theme.error
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: "OFF"
                    font.pixelSize: barWin.fs(7)
                    font.bold: true
                    color: trafficPill.isAct ? Theme.textOnAccent : Theme.error
                }
            }

            Column {
                visible: !barWin.isHorizontal && Core.networkConnected
                anchors.centerIn: parent
                spacing: 2
                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: 1
                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: "\uE74B"
                        size: barWin.isz(7)
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.positive
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: barWin.fmtCompactRate(trafficPill.downK)
                        font.pixelSize: barWin.fs(8)
                        font.bold: true
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                    }
                }
                Row {
                    anchors.horizontalCenter: parent.horizontalCenter
                    spacing: 1
                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: "\uE74A"
                        size: barWin.isz(7)
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.upload
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: barWin.fmtCompactRate(trafficPill.upK)
                        font.pixelSize: barWin.fs(8)
                        font.bold: true
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                    }
                }
            }

            Row {
                id: trafficHRow
                visible: barWin.isHorizontal
                anchors.centerIn: parent
                spacing: 6
                FluentIcon {
                    visible: !Core.networkConnected
                    anchors.verticalCenter: parent.verticalCenter
                    glyph: "\uF384"
                    size: barWin.isz(13)
                    color: trafficPill.isAct ? Theme.textOnAccent : Theme.error
                }
                Text {
                    visible: !Core.networkConnected
                    anchors.verticalCenter: parent.verticalCenter
                    text: "OFF"
                    font.pixelSize: barWin.fs(9)
                    font.bold: true
                    color: trafficPill.isAct ? Theme.textOnAccent : Theme.error
                }
                Row {
                    visible: Core.networkConnected
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE74B"; size: barWin.isz(8); color: trafficPill.isAct ? Theme.textOnAccent : Theme.positive }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.round(33 * barWin.fScale)
                        horizontalAlignment: Text.AlignRight
                        text: barWin.fmtCompactRate(trafficPill.downK)
                        font.pixelSize: barWin.fs(9)
                        font.bold: true
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.textPrimary
                    }
                }
                Row {
                    visible: Core.networkConnected
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: 2
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE74A"; size: barWin.isz(8); color: trafficPill.isAct ? Theme.textOnAccent : Theme.upload }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.round(33 * barWin.fScale)
                        horizontalAlignment: Text.AlignRight
                        text: barWin.fmtCompactRate(trafficPill.upK)
                        font.pixelSize: barWin.fs(9)
                        font.bold: true
                        color: trafficPill.isAct ? Theme.textOnAccent : Theme.textSecondary
                    }
                }
            }

            MouseArea {
                id: trafficMa
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onEntered: {
                    if (Core.networkConnected) {
                        barWin.showTrayTooltip("Connected", "↓ " + barWin.fmtCompactRate(trafficPill.downK) + "/s  •  ↑ " + barWin.fmtCompactRate(trafficPill.upK) + "/s", barWin.anchorCoordOf(trafficPill), Theme.positive, true)
                    } else {
                        barWin.showTrayTooltip("Disconnected", Core.networkLabel || "No Internet", barWin.anchorCoordOf(trafficPill), "#F38BA8", true)
                    }
                    barWin.scheduleHoverPopout("traffic", trafficPill)
                }
                onExited: { barWin.hideTrayTooltip(); barWin.cancelHoverPopout("traffic") }
                onClicked: function(mouse) {
                    barWin.hideTrayTooltip()
                    barWin.cancelHoverPopout("traffic")
                    if (mouse.button === Qt.RightButton) Core.openSystemSettings("ms-settings:network-status")
                    else barWin.openLeftPopoutRequested("traffic", barWin.anchorCoordOf(trafficPill))
                }
            }
        }
    }

    // 8. System Tray (Pinned Live HICON Icons + 2x2 Drawer Button)
    Component {
        id: compTray
        Item {
            readonly property int pinStep: Math.max(22, Math.round(24 * barWin.iScale))
            readonly property int pinBoxSpan: barWin.pinnedTrayIcons.length > 0 ? (barWin.pinnedTrayIcons.length * (pinStep + 2) + 8) : 0
            width: barWin.isHorizontal ? ((pinBoxSpan > 0 ? (pinBoxSpan + 6) : 0) + 30) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : ((pinBoxSpan > 0 ? (pinBoxSpan + 6) : 0) + 30)
            implicitWidth: width
            implicitHeight: height

            GridLayout {
                anchors.fill: parent
                columns: barWin.isHorizontal ? 2 : 1
                rowSpacing: 6
                columnSpacing: 6

                StyledRect {
                    id: pinnedTrayPill
                    visible: barWin.pinnedTrayIcons.length > 0
                    Layout.preferredWidth: barWin.isHorizontal ? parent.parent.pinBoxSpan : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : parent.parent.pinBoxSpan
                    radius: barWin.pillRadius(width, height)
                    color: barWin.pillBg(false, false, false)
                    border.width: barWin.pillBorderW(false)
                    border.color: barWin.pillBorderCol()

                    GridLayout {
                        anchors.centerIn: parent
                        columns: barWin.isHorizontal ? Math.max(1, barWin.pinnedTrayIcons.length) : 1
                        rowSpacing: 2
                        columnSpacing: 2

                        Repeater {
                            model: barWin.pinnedTrayIcons
                            delegate: StyledRect {
                                id: pinnedDelegate
                                required property var modelData
                                Layout.preferredWidth: Math.max(22, Math.round(24 * barWin.iScale))
                                Layout.preferredHeight: Math.max(22, Math.round(24 * barWin.iScale))
                                radius: 7
                                color: pinTrayMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"

                                Image {
                                    id: pinTrayImg
                                    anchors.centerIn: parent
                                    width: barWin.isz(16)
                                    height: width
                                    sourceSize.width: 24
                                    sourceSize.height: 24
                                    smooth: true
                                    cache: false
                                    asynchronous: true
                                    source: barWin.resolveTrayIcon(modelData)
                                    visible: status === Image.Ready
                                }
                                FluentIcon {
                                    anchors.centerIn: parent
                                    visible: pinTrayImg.status !== Image.Ready
                                    glyph: "\uE737"
                                    size: barWin.isz(12)
                                    color: Theme.accent
                                }

                                MouseArea {
                                    id: pinTrayMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
                                    cursorShape: Qt.PointingHandCursor
                                    onEntered: {
                                        const tip = (modelData.tooltip && modelData.tooltip.length > 0) ? modelData.tooltip : modelData.name
                                        barWin.showTrayTooltip(tip, "Alt+Click to unpin", barWin.anchorCoordOf(pinnedDelegate))
                                    }
                                    onExited: barWin.hideTrayTooltip()
                                    onClicked: function(mouse) {
                                        barWin.hideTrayTooltip()
                                        if (mouse.button === Qt.RightButton) Core.trayIconAction(modelData.id, "right")
                                        else if (mouse.button === Qt.MiddleButton || (mouse.button === Qt.LeftButton && (mouse.modifiers & Qt.AltModifier))) Core.togglePinTrayApp(modelData.app_key)
                                        else Core.trayIconAction(modelData.id, "left")
                                    }
                                    onDoubleClicked: function(mouse) {
                                        if (mouse.button === Qt.LeftButton && !(mouse.modifiers & Qt.AltModifier)) {
                                            Core.trayIconAction(modelData.id, "double")
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                StyledRect {
                    id: trayPill
                    readonly property bool isAct: barWin.activePopoutSection === "tray"
                    Layout.preferredWidth: barWin.isHorizontal ? 30 : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : 30
                    radius: barWin.pillRadius(width, height)
                    color: barWin.pillBg(isAct, trayMa.containsMouse, false)
                    border.width: barWin.pillBorderW(isAct)
                    border.color: barWin.pillBorderCol()

                    Component.onCompleted: barWin.trayAnchorItem = trayPill
                    Component.onDestruction: { if (barWin.trayAnchorItem === trayPill) barWin.trayAnchorItem = null }

                    Grid {
                        visible: !trayPill.isAct
                        anchors.centerIn: parent
                        columns: 2
                        spacing: 3
                        Repeater {
                            model: 4
                            Rectangle {
                                width: Math.max(3.5, Math.round(4 * barWin.iScale))
                                height: width
                                radius: width * 0.5
                                color: trayMa.containsMouse ? Theme.accent : Theme.textSecondary
                            }
                        }
                    }

                    FluentIcon {
                        visible: trayPill.isAct
                        anchors.centerIn: parent
                        glyph: barWin.barEdge === "right" ? "\uE76C" : (barWin.barEdge === "top" ? "\uE70E" : (barWin.barEdge === "bottom" ? "\uE70D" : "\uE76B"))
                        size: barWin.isz(11)
                        color: Theme.textOnAccent
                    }

                    Rectangle {
                        visible: barWin.unpinnedTrayCount > 0 && !trayPill.isAct
                        anchors.top: parent.top
                        anchors.right: parent.right
                        anchors.topMargin: 5
                        anchors.rightMargin: 5
                        width: 5
                        height: 5
                        radius: 2.5
                        color: Theme.accent
                    }

                    MouseArea {
                        id: trayMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: barWin.scheduleHoverPopout("tray", trayPill)
                        onExited: barWin.cancelHoverPopout("tray")
                        onClicked: { barWin.cancelHoverPopout("tray"); barWin.openLeftPopoutRequested("tray", barWin.anchorCoordOf(trayPill)) }
                    }
                }
            }
        }
    }

    // 9. Unified Status & Quick Controls Cluster
    // Uses HoverHandler across the ENTIRE cluster so hovering Mic/Volume/Brightness/Network/BT/Battery
    // opens the Controls drawer automatically while keeping mouse-wheel scrolling 100% responsive!
    Component {
        id: compControls
        StyledRect {
            id: statusPill
            readonly property bool isAct: barWin.activePopoutSection === "controls"
            width: barWin.isHorizontal ? (statusGrid.implicitWidth + 14) : barWin.pillSize
            height: barWin.isHorizontal ? barWin.pillSize : (statusGrid.implicitHeight + 14)
            implicitWidth: width
            implicitHeight: height
            radius: barWin.pillRadius(width, height)
            color: isAct
                   ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.28)
                   : barWin.pillBg(false, statusClusterHover.hovered, false)
            border.width: isAct ? 1 : barWin.pillBorderW(false)
            border.color: isAct ? Theme.accent : barWin.pillBorderCol()

            Component.onCompleted: barWin.controlsAnchorItem = statusPill
            Component.onDestruction: { if (barWin.controlsAnchorItem === statusPill) barWin.controlsAnchorItem = null }

            // HoverHandler sees hover even across child MouseAreas (mic, vol, brightness, net, bt, bat)!
            HoverHandler {
                id: statusClusterHover
                onHoveredChanged: {
                    if (hovered) {
                        barWin.scheduleHoverPopout("controls", statusPill)
                    } else {
                        barWin.cancelHoverPopout("controls")
                    }
                }
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: { barWin.cancelHoverPopout("controls"); barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill)) }
            }

            GridLayout {
                id: statusGrid
                anchors.centerIn: parent
                columns: barWin.isHorizontal ? 6 : 1
                rowSpacing: 8
                columnSpacing: 8

                readonly property int slotDim: Math.max(20, Math.round(22 * barWin.iScale))

                // Microphone icon (hover opens controls if auto-show ON + scroll adjusts mic even when drawer open!)
                Item {
                    id: micSlot
                    visible: Core.hasMic
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: (Core.micMuted || Core.micVolumePercent <= 0) ? "\uF781" : "\uE720"
                        size: barWin.isz(14)
                        color: (Core.micMuted || Core.micVolumePercent <= 0) ? Theme.error : Theme.textPrimary
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Qt.PointingHandCursor
                        onEntered: {
                            barWin.showTrayTooltip(
                                (Core.micMuted || Core.micVolumePercent <= 0) ? "Microphone • Muted" : ("Microphone • " + Core.micVolumePercent + "%"),
                                "Scroll to adjust • Right-click to mute",
                                barWin.anchorCoordOf(micSlot),
                                (Core.micMuted || Core.micVolumePercent <= 0) ? Theme.error : Theme.accent,
                                false
                            )
                        }
                        onExited: barWin.hideTrayTooltip()
                        onClicked: function(mouse) {
                            barWin.hideTrayTooltip()
                            if (mouse.button === Qt.RightButton) Core.toggleMicMute()
                            else barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill))
                        }
                        onWheel: function(wheel) {
                            barWin.hideTrayTooltip()
                            const step = wheel.angleDelta.y > 0 ? 5 : -5
                            Core.setMicVolume(Math.max(0, Math.min(100, Core.micVolumePercent + step)))
                            wheel.accepted = true
                        }
                    }
                }

                // Volume icon (hover opens controls if auto-show ON + scroll adjusts volume even when drawer open!)
                Item {
                    id: volSlot
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.horizontalCenterOffset: barWin.volumeOpticalOffset(Core.volumePercent, Core.muted)
                        glyph: barWin.volumeGlyph(Core.volumePercent, Core.muted)
                        size: barWin.isz(14)
                        color: Core.muted ? Theme.error : Theme.textPrimary
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        cursorShape: Qt.PointingHandCursor
                        onEntered: {
                            barWin.showTrayTooltip(
                                Core.muted ? "Volume • Muted" : ("Volume • " + Core.volumePercent + "%"),
                                "Scroll to adjust • Right-click to mute",
                                barWin.anchorCoordOf(volSlot),
                                Core.muted ? Theme.error : Theme.accent,
                                false
                            )
                        }
                        onExited: barWin.hideTrayTooltip()
                        onClicked: function(mouse) {
                            barWin.hideTrayTooltip()
                            if (mouse.button === Qt.RightButton) Core.toggleMute()
                            else barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill))
                        }
                        onWheel: function(wheel) {
                            barWin.hideTrayTooltip()
                            Core.adjustVolume(wheel.angleDelta.y > 0 ? 4 : -4)
                            wheel.accepted = true
                        }
                    }
                }

                // Brightness icon (hover opens controls if auto-show ON + scroll adjusts brightness even when drawer open!)
                Item {
                    id: brightSlot
                    visible: Core.brightnessSupported
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    BrightnessIcon {
                        anchors.centerIn: parent
                        percent: Core.brightnessPercent
                        size: barWin.isz(14)
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton
                        cursorShape: Qt.PointingHandCursor
                        onEntered: {
                            barWin.showTrayTooltip(
                                "Brightness • " + Core.brightnessPercent + "%",
                                "Scroll to adjust display brightness",
                                barWin.anchorCoordOf(brightSlot),
                                Theme.accent,
                                false
                            )
                        }
                        onExited: barWin.hideTrayTooltip()
                        onClicked: {
                            barWin.hideTrayTooltip()
                            barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill))
                        }
                        onWheel: function(wheel) {
                            barWin.hideTrayTooltip()
                            const step = wheel.angleDelta.y > 0 ? 1 : -1
                            Core.setBrightness(Math.max(0, Math.min(100, Core.brightnessPercent + step)))
                            wheel.accepted = true
                        }
                    }
                }

                // Network status icon
                Item {
                    id: netSlot
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: barWin.networkGlyph()
                        size: barWin.isz(14)
                        color: Core.networkConnected ? Theme.textPrimary : Theme.error
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: barWin.showTrayTooltip(barWin.networkTooltipTitle(), barWin.networkTooltipSub(), barWin.anchorCoordOf(netSlot), Core.networkConnected ? Theme.positive : "#F38BA8", true)
                        onExited: barWin.hideTrayTooltip()
                        onClicked: { barWin.hideTrayTooltip(); barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill)) }
                    }
                }

                // Bluetooth status icon
                Item {
                    id: btSlot
                    visible: Core.bluetoothSupported
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: "\uE702"
                        size: barWin.isz(14)
                        color: Core.bluetoothEnabled ? Theme.accent : Theme.textSecondary
                        opacity: Core.bluetoothEnabled ? 1.0 : 0.58
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: barWin.showTrayTooltip(
                            "Bluetooth", "",
                            barWin.anchorCoordOf(btSlot),
                            Core.bluetoothEnabled ? Theme.accent : Theme.textSecondary,
                            true, true
                        )
                        onExited: barWin.hideTrayTooltip()
                        onClicked: { barWin.hideTrayTooltip(); barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill)) }
                    }
                }

                // Battery status icon
                Item {
                    id: batSlot
                    visible: Core.hasBattery
                    Layout.preferredWidth: barWin.isHorizontal ? statusGrid.slotDim : barWin.pillSize
                    Layout.preferredHeight: barWin.isHorizontal ? barWin.pillSize : statusGrid.slotDim

                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: barWin.batteryGlyph(Core.batteryPercent, Core.batteryCharging)
                        size: barWin.isz(14)
                        color: Core.batteryPercent <= 20 && !Core.batteryCharging ? Theme.error : (Core.batteryCharging ? Theme.success : Theme.textPrimary)
                    }

                    MouseArea {
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onEntered: barWin.showTrayTooltip(
                            "Battery • " + Core.batteryPercent + "%",
                            Core.batteryCharging ? "Charging (Plugged in)" : "Discharging (On battery)",
                            barWin.anchorCoordOf(batSlot),
                            Core.batteryCharging ? Theme.positive : (Core.batteryPercent <= 20 ? "#F38BA8" : Theme.accent),
                            true
                        )
                        onExited: barWin.hideTrayTooltip()
                        onClicked: { barWin.hideTrayTooltip(); barWin.openLeftPopoutRequested("controls", barWin.anchorCoordOf(statusPill)) }
                    }
                }
            }
        }
    }

    // 10. Notification Bell
    Component {
        id: compNotifications
        StyledRect {
            id: notifPill
            Component.onCompleted: barWin.notificationsAnchorItem = notifPill
            Component.onDestruction: {
                if (barWin.notificationsAnchorItem === notifPill) barWin.notificationsAnchorItem = null
            }
            readonly property bool isAct: barWin.activePopoutSection === "notifs"
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            radius: barWin.pillRadius(width, height)
            color: barWin.pillBg(isAct, notifArea.containsMouse, false)
            border.width: barWin.pillBorderW(isAct)
            border.color: barWin.pillBorderCol()

            FluentIcon {
                anchors.centerIn: parent
                glyph: Core.dndEnabled ? "\uE7ED" : "\uEA8F"
                size: barWin.isz(14)
                color: notifPill.isAct ? Theme.textOnAccent : (Core.dndEnabled ? Theme.warning : Theme.textSecondary)
            }

            Rectangle {
                visible: !Core.dndEnabled && Core.notifications && Core.notifications.length > 0 && !notifPill.isAct
                anchors.top: parent.top
                anchors.right: parent.right
                anchors.topMargin: 3
                anchors.rightMargin: 3
                width: Math.max(13, notifBadgeTxt.implicitWidth + 5)
                height: 13
                radius: 6.5
                color: Theme.accent
                Text {
                    id: notifBadgeTxt
                    anchors.centerIn: parent
                    text: (Core.notifications && Core.notifications.length > 9) ? "9+" : ("" + (Core.notifications ? Core.notifications.length : 0))
                    font.pixelSize: 8
                    font.bold: true
                    color: Theme.textOnAccent
                }
            }

            MouseArea {
                id: notifArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("notifs", notifPill)
                onExited: barWin.cancelHoverPopout("notifs")
                onClicked: { barWin.cancelHoverPopout("notifs"); barWin.openLeftPopoutRequested("notifs", barWin.anchorCoordOf(notifPill)) }
            }
        }
    }

    // 11. Power Menu Button
    Component {
        id: compPower
        StyledRect {
            id: powerPill
            objectName: "barPowerButton"
            readonly property bool isAct: barWin.activePopoutSection === "power"
            width: barWin.pillSize
            height: barWin.pillSize
            implicitWidth: barWin.pillSize
            implicitHeight: barWin.pillSize
            radius: barWin.pillRadius(width, height)
            color: (isAct || quitArea.containsMouse) ? Theme.error : barWin.pillBg(false, false, true)
            border.width: (isAct || quitArea.containsMouse) ? 0 : barWin.pillBorderW(false)
            border.color: barWin.pillBorderCol()

            FluentIcon {
                anchors.centerIn: parent
                glyph: "\uE7E8"
                size: barWin.isz(14)
                color: (isAct || quitArea.containsMouse) ? Theme.background : Theme.textSecondary
            }

            MouseArea {
                id: quitArea
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onEntered: barWin.scheduleHoverPopout("power", powerPill)
                onExited: barWin.cancelHoverPopout("power")
                onClicked: { barWin.cancelHoverPopout("power"); barWin.openLeftPopoutRequested("power", barWin.anchorCoordOf(powerPill)) }
            }
        }
    }

    // =========================================================================
    // DATA-DRIVEN 3-SECTION BAR LAYOUT (Switches cleanly between Vertical & Horizontal!)
    // =========================================================================
    Item {
        id: barRoot
        anchors.fill: parent

        // Right-click anywhere on empty Bar area -> Bar Menu
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onClicked: function(mouse) {
                barWin.openLeftPopoutRequested("bar_menu", barWin.isHorizontal ? mouse.x : mouse.y)
            }
        }

        // VERTICAL BAR LAYOUT (Left / Right)
        Loader {
            id: verticalBarLayout
            anchors.fill: parent
            anchors.topMargin: Math.max(10, Core.borderThickness + 4)
            anchors.bottomMargin: anchors.topMargin
            active: !barWin.isHorizontal
            sourceComponent: ColumnLayout {
                readonly property var widgetGroups: [verticalStart, verticalCenter, verticalEnd]
                spacing: 6

                Repeater {
                    id: verticalStart
                    model: barWin.topWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: barWin.pillSize
                        Layout.preferredHeight: visible && item ? Math.max(item.height, item.implicitHeight) : 0
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }

                Item { Layout.fillHeight: true }

                Repeater {
                    id: verticalCenter
                    model: barWin.centerWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: barWin.pillSize
                        Layout.preferredHeight: visible && item ? Math.max(item.height, item.implicitHeight) : 0
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }

                Item { Layout.fillHeight: true }

                Repeater {
                    id: verticalEnd
                    model: barWin.bottomWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: barWin.pillSize
                        Layout.preferredHeight: visible && item ? Math.max(item.height, item.implicitHeight) : 0
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }
            }
        }

        // HORIZONTAL BAR LAYOUT (Top / Bottom)
        Loader {
            id: horizontalBarLayout
            anchors.fill: parent
            anchors.leftMargin: Math.max(10, Core.borderThickness + 4)
            anchors.rightMargin: anchors.leftMargin
            active: barWin.isHorizontal
            sourceComponent: RowLayout {
                readonly property var widgetGroups: [horizontalStart, horizontalCenter, horizontalEnd]
                spacing: 6

                Repeater {
                    id: horizontalStart
                    model: barWin.topWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignVCenter
                        Layout.preferredWidth: visible && item ? Math.max(item.width, item.implicitWidth) : 0
                        Layout.preferredHeight: barWin.pillSize
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }

                Item { Layout.fillWidth: true }

                Repeater {
                    id: horizontalCenter
                    model: barWin.centerWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignVCenter
                        Layout.preferredWidth: visible && item ? Math.max(item.width, item.implicitWidth) : 0
                        Layout.preferredHeight: barWin.pillSize
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }

                Item { Layout.fillWidth: true }

                Repeater {
                    id: horizontalEnd
                    model: barWin.bottomWidgetIds
                    onItemAdded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    onItemRemoved: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    delegate: Loader {
                        required property string modelData
                        visible: modelData === "taskbar" ? (runningModel.count > 0) : true
                        Layout.alignment: Qt.AlignVCenter
                        Layout.preferredWidth: visible && item ? Math.max(item.width, item.implicitWidth) : 0
                        Layout.preferredHeight: barWin.pillSize
                        sourceComponent: barWin.componentForWidget(modelData)
                        onLoaded: Qt.callLater(function() { barWin.groupLayoutRevision++ })
                    }
                }
            }
        }
    }
}
