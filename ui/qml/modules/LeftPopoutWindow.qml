import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Dedicated Left-Edge Morphing Side Popout Drawer!
// Emerges smoothly from the Left Bar directly at the clicked icon's Y coordinate:
// - "clock"    -> Clock, Calendar & Focus Timer emerging beside Left Bar Clock
// - "controls" -> Quick Controls (Inline Wi-Fi, Inline Bluetooth, Volume/Brightness, Mixer) beside Status Cluster
// - "notifs"   -> Notification Center emerging beside Bell Icon
// Zero DXGI swapchain stutter: static window geometry while GPU shader + QML clip animate at 60fps.
Window {
    id: popoutWin

    required property var targetScreen
    property bool expanded: false
    property vector4d surfaceRadii: Qt.vector4d(20, 20, 20, 20)
    property var backgroundOccluders: []
    readonly property bool surfaceOpen: expanded || reveal > 0 || pendingSection !== null
    property string section: "clock"
    property var pendingSection: null
    property int desktopMenuIndex: 1
    property string desktopMenuName: "Desktop 1"
    property string moveAppGroupKey: ""
    property var taskMenu: ({})
    property string taskPage: ""
    readonly property int taskRows: taskPage ? taskMenu[taskPage].length : (taskMenu.recent && taskMenu.recent.length ? 3 : 2)
    property real requestedAnchorY: 360
    property bool justOpened: false
    property bool trayMenuHold: false
    property int trayMenuPid: 0
    property bool trayMenuSeenNative: false
    property double lastClosedMs: 0
    property string lastClosedSection: ""

    property bool barTriggerHovered: false
    signal openSettingsWindowRequested(int tabIndex)

    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property string barEdge: Core.barPosition || "left"
    readonly property bool isHorizontalBar: barEdge === "top" || barEdge === "bottom"
    readonly property string frameStyle: Core.frameStyle || "full"
    readonly property int edgeThickness: Core.borderEnabled ? Math.max(4, Core.borderThickness) : 0
    readonly property int topEdge: barEdge === "top" ? barSize : ((Core.borderEnabled && frameStyle === "full") ? edgeThickness : 0)
    readonly property int bottomEdge: barEdge === "bottom" ? barSize : ((Core.borderEnabled && frameStyle === "full") ? edgeThickness : 0)
    readonly property int leftEdge: barEdge === "left" ? barSize : ((Core.borderEnabled && frameStyle === "full") ? edgeThickness : 0)
    readonly property int rightEdge: barEdge === "right" ? barSize : ((Core.borderEnabled && frameStyle === "full") ? edgeThickness : 0)
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    function sectionWidth(s) {
        switch (s) {
        case "controls": return 382
        case "settings": return 380
        case "crypto": return 424
        case "widgets": return 362
        case "notifs": return 368
        case "wallpaper": return 372
        case "disk":
        case "traffic": return 344
        case "tray": return 304
        case "power": return 286
        case "desktop_menu": return 280
        case "move_app": return 300
        case "task_menu":
        case "bar_menu": return 280
        default: return 352
        }
    }

    function sectionHeight(s) {
        switch (s) {
        case "clock": return 534
        case "settings": return 530
        case "controls": return 514
        case "crypto": return 568
        case "widgets": return 480
        case "weather": return 396
        case "disk": return Math.min(460, Math.max(220, (Core.disks ? Core.disks.length : 3) * 66 + 86))
        case "traffic": return 368
        case "notifs": return 468
        case "wallpaper": return 460
        case "tray": return 296
        case "bar_menu": return 294
        case "task_menu": {
            const rows = Math.min(taskRows, 7)
            const header = 2 * 14 + 26 + 10
            return Math.min(monitorHeight - topEdge - bottomEdge, header + rows * 36 + (rows - 1) * 6)
        }
        case "power": return 268
        case "desktop_menu": return 178
        case "move_app": return Math.min(monitorHeight - topEdge - bottomEdge, 88 + Math.min(Core.desktops ? Core.desktops.length : 0, 8) * 42)
        default: return 368
        }
    }

    function sectionGlyph(s) {
        switch (s) {
        case "clock": return "\uE823"
        case "controls": return "\uE9E9"
        case "settings": return "\uE713"
        case "power": return "\uE7E8"
        case "desktop_menu": return "\uE7C4"
        case "move_app": return "\uE7C4"
        case "bar_menu": return "\uE700"
        case "task_menu": return taskPage ? "\uE72B" : "\uE737"
        case "widgets": return "\uF0E2"
        case "weather": return "\uE753"
        case "crypto": return "\uE9D2"
        case "disk": return "\uEDA2"
        case "traffic": return "\uE839"
        case "wallpaper": return "\uEB9F"
        case "tray": return "\uF0E2"
        default: return "\uEA8F"
        }
    }

    function sectionTitle(s) {
        switch (s) {
        case "clock": return "Clock & Calendar"
        case "controls": return "Quick Controls"
        case "settings": return "Celestia-X1 Settings"
        case "power": return "Power Menu"
        case "desktop_menu": return "Virtual Desktop"
        case "move_app": return "Move App to Desktop"
        case "bar_menu": return "Shell Menu"
        case "task_menu": return taskPage === "windows" ? "Close Window" : taskPage === "processes" ? "End Task"
                                 : taskPage === "recent" ? "Recent" : taskMenu.name || "Running App"
        case "widgets": return "Desktop Widgets & SDK"
        case "weather": return "Weather Forecast"
        case "crypto": return "Crypto Market"
        case "disk": return "Storage & Disks"
        case "traffic": return "Network Traffic"
        case "wallpaper": return "Wallpaper Switcher"
        case "tray": return "System Tray"
        default: return "Notifications"
        }
    }

    readonly property int targetWidth: sectionWidth(section)
    readonly property int targetHeight: sectionHeight(section)

    property real monitorWidth: targetScreen ? targetScreen.width : Screen.width
    property real monitorHeight: targetScreen ? targetScreen.height : Screen.height

    function computeTopY(monH) {
        const topE = popoutWin.topEdge
        const botE = popoutWin.bottomEdge
        const snapZone = 56
        const ideal = Math.round(requestedAnchorY - targetHeight * 0.5)
        if (ideal + targetHeight >= monH - botE - snapZone) {
            return Math.max(topE, monH - botE - targetHeight)
        }
        if (ideal <= topE + snapZone) {
            return topE
        }
        return ideal
    }

    function computeLeftX(monW) {
        const lE = popoutWin.leftEdge
        const rE = popoutWin.rightEdge
        const snapZone = 56
        const ideal = Math.round(requestedAnchorY - targetWidth * 0.5)
        if (ideal + targetWidth >= monW - rE - snapZone) {
            return Math.max(lE, monW - rE - targetWidth)
        }
        if (ideal <= lE + snapZone) {
            return lE
        }
        return ideal
    }

    readonly property real clampedTopY: computeTopY(monitorHeight)
    readonly property real clampedLeftX: computeLeftX(monitorWidth)
    readonly property real clampedCenter: isHorizontalBar ? (clampedLeftX + targetWidth * 0.5) : (clampedTopY + targetHeight * 0.5)

    // Share the reveal fraction across section and edge changes, including reversals.
    property real reveal: expanded ? 1 : 0
    Behavior on reveal { NumberAnimation { duration: popoutWin.expanded ? 210 : 170; easing.type: Easing.OutCubic } }
    onRevealChanged: if (reveal === 0 && pendingSection) Qt.callLater(openPendingSection)
    readonly property real visualWidth: targetWidth * (isHorizontalBar ? 1 : reveal)
    readonly property real visualHeight: targetHeight * (isHorizontalBar ? reveal : 1)
    readonly property real visualCenter: clampedCenter

    screen: targetScreen
    visible: surfaceOpen && !Core.fullscreenActive
    onVisibleChanged: if (!visible && pendingSection) close()
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    width: targetWidth
    height: targetHeight
    x: targetScreen ? targetScreen.virtualX : 0
    y: targetScreen ? targetScreen.virtualY : 0

    function openDesktopMenu(idx, name, anchorY) {
        openOrToggle("desktop_menu", anchorY, { index: idx, name: name })
    }

    function openMoveApp(groupKey, anchorY) {
        openOrToggle("move_app", anchorY, groupKey)
    }

    function openTaskMenu(menu, anchorCoord) {
        openOrToggle("task_menu", anchorCoord, menu)
    }

    onTargetHeightChanged: if (expanded && section === "task_menu") syncPosition()

    function openSectionFromHover(nextSection, anchorCoord) {
        if (Core.fullscreenActive) return
        if (nextSection === "settings") {
            close()
            openSettingsWindowRequested(1)
            return
        }
        hoverAutoCloseTimer.stop()
        if (expanded && section === nextSection) {
            requestedAnchorY = anchorCoord
            syncPosition()
            return
        }
        showSection(nextSection, anchorCoord)
    }

    function openOrToggle(nextSection, anchorCoord, data) {
        if (Core.fullscreenActive) return
        if (nextSection === "settings") {
            close()
            openSettingsWindowRequested(1)
            return
        }
        hoverAutoCloseTimer.stop()
        if (nextSection !== "task_menu" && expanded && section === nextSection) {
            close()
            return
        }
        if (nextSection !== "task_menu" && !expanded && !pendingSection && lastClosedSection === nextSection && (Date.now() - lastClosedMs) < 380) {
            lastClosedSection = ""
            return
        }
        showSection(nextSection, anchorCoord, data)
    }

    function showSection(nextSection, anchorCoord, data) {
        const request = { section: nextSection, anchor: anchorCoord, data: data }
        if (reveal > 0 && (!expanded || section !== nextSection)) {
            close()
            pendingSection = request
            return
        }
        openSection(request)
    }

    function openPendingSection() {
        if (pendingSection && !expanded && reveal === 0 && !Core.fullscreenActive)
            openSection(pendingSection)
        else
            pendingSection = null
    }

    function openSection(request) {
        lastClosedSection = ""
        if (request.section === "desktop_menu") {
            desktopMenuIndex = request.data.index
            desktopMenuName = request.data.name
        } else if (request.section === "move_app") {
            moveAppGroupKey = request.data
        } else if (request.section === "task_menu") {
            taskPage = ""
            taskMenu = request.data
        }
        section = request.section
        requestedAnchorY = request.anchor
        syncPosition()
        justOpened = true
        expanded = true
        pendingSection = null
        focusGuardTimer.restart()
        Core.setPopoutState(true, section)
        WinSurface.focusShellWindow(popoutWin)
        if (section === "task_menu") innerPanel.forceActiveFocus()
    }

    onClosing: event => {
        event.accepted = false
        popoutWin.close()
    }

    function close() {
        pendingSection = null
        if (!expanded) return
        if (trayMenuHold) WinSurface.cancelNativeMenu()
        lastClosedMs = Date.now()
        lastClosedSection = section
        expanded = false
        justOpened = false
        focusGuardTimer.stop()
        hoverAutoCloseTimer.stop()
        trayMenuHold = false
        trayMenuWatchTimer.stop()
        trayMenuGraceTimer.stop()
        Core.setPopoutState(false, "")
    }

    function beginTrayContextMenuHold(pid) {
        trayMenuPid = pid
        trayMenuHold = true
        trayMenuSeenNative = false
        trayMenuGraceTimer.restart()
        trayMenuWatchTimer.start()
    }

    function finishTrayContextMenuHold() {
        trayMenuHold = false
        trayMenuSeenNative = false
        trayMenuWatchTimer.stop()
        trayMenuGraceTimer.stop()
        if (expanded && !WinSurface.cursorInWindow(popoutWin)) close()
    }

    function syncPosition() {
        const m = WinSurface.monitorMetrics(popoutWin, screenName, Core.taskbarHidden)
        monitorWidth = m.width
        monitorHeight = m.height
        let relX = 0
        let relY = 0
        if (barEdge === "left") {
            relX = barSize
            relY = computeTopY(m.height)
        } else if (barEdge === "right") {
            relX = Math.max(0, m.width - barSize - targetWidth)
            relY = computeTopY(m.height)
        } else if (barEdge === "top") {
            relX = computeLeftX(m.width)
            relY = barSize
        } else {
            // "bottom"
            relX = computeLeftX(m.width)
            relY = Math.max(0, m.height - barSize - targetHeight)
        }
        popoutWin.x = m.x + relX
        popoutWin.y = m.y + relY
        popoutWin.width = targetWidth
        popoutWin.height = targetHeight
        WinSurface.placeFlushOnScreen(popoutWin, screenName, relX, relY, targetWidth, targetHeight)
    }

    // Hover Auto-Close when Core.barHoverPopout is ON and cursor leaves BOTH drawer & bar widget!
    onBarTriggerHoveredChanged: {
        if (!Core.barHoverPopout || !expanded || section === "task_menu") return
        if (barTriggerHovered || popoutHover.hovered) {
            hoverAutoCloseTimer.stop()
        } else if (!trayMenuHold) {
            hoverAutoCloseTimer.restart()
        }
    }

    Timer {
        id: hoverAutoCloseTimer
        interval: 320
        repeat: false
        onTriggered: {
            if (Core.barHoverPopout && popoutWin.expanded && !popoutHover.hovered && !popoutWin.barTriggerHovered && !popoutWin.trayMenuHold) {
                popoutWin.close()
            }
        }
    }

    HoverHandler {
        id: popoutHover
        onHoveredChanged: {
            if (!Core.barHoverPopout || !popoutWin.expanded || popoutWin.section === "task_menu") return
            if (hovered || popoutWin.barTriggerHovered) {
                hoverAutoCloseTimer.stop()
            } else if (!popoutWin.trayMenuHold) {
                hoverAutoCloseTimer.restart()
            }
        }
    }

    onActiveChanged: {
        if (active && trayMenuHold) return
        // Auto-dismiss cleanly when clicking on desktop or another app window
        if (!active && (expanded || pendingSection) && !justOpened && !trayMenuHold) {
            close()
        }
    }

    Timer {
        id: trayMenuGraceTimer
        interval: 600
        repeat: false
    }

    Timer {
        id: trayMenuWatchTimer
        interval: 120
        repeat: true
        onTriggered: {
            if (!popoutWin.expanded || !popoutWin.trayMenuHold) { stop(); return }
            if (WinSurface.isNativeMenuOrPopupOpen(popoutWin.trayMenuPid)) {
                popoutWin.trayMenuSeenNative = true
                trayMenuGraceTimer.stop()
                return
            }
            if (!popoutWin.trayMenuSeenNative && trayMenuGraceTimer.running) return
            popoutWin.finishTrayContextMenuHold()
        }
    }

    Timer {
        id: focusGuardTimer
        interval: 260
        onTriggered: {
            popoutWin.justOpened = false
            if (popoutWin.section === "task_menu" && popoutWin.expanded && !popoutWin.active) popoutWin.close()
        }
    }

    onSurfaceOpenChanged: {
        if (surfaceOpen) gpuReleaseTimer.stop()
        else if (Core.lowMemoryRenderLoop) gpuReleaseTimer.restart()
    }

    // Release idle popout D3D11 swapchain & render thread only when Low-Memory Render Loop is ON.
    Timer {
        id: gpuReleaseTimer
        interval: 2500
        repeat: false
        onTriggered: {
            if (Core.lowMemoryRenderLoop && !popoutWin.surfaceOpen && !popoutWin.expanded) {
                WinSurface.releaseWindowResources(popoutWin)
            }
        }
    }

    Component.onCompleted: {
        // Focusable (noActivate=false) so Escape & clicking desktop outside auto-dismiss cleanly!
        WinSurface.configureShellWindow(popoutWin, false, false)
        WinSurface.registerShellLayer(popoutWin, screenName, "popout")
        syncPosition()
    }

    Connections {
        target: Core
        function onLayoutConfigChanged() {
            if (popoutWin.surfaceOpen) {
                popoutWin.syncPosition()
            }
        }
    }

    Connections {
        target: popoutWin.targetScreen
        ignoreUnknownSignals: true
        function onWidthChanged() { Qt.callLater(popoutWin.syncPosition) }
        function onHeightChanged() { Qt.callLater(popoutWin.syncPosition) }
        function onVirtualXChanged() { Qt.callLater(popoutWin.syncPosition) }
        function onVirtualYChanged() { Qt.callLater(popoutWin.syncPosition) }
        function onDevicePixelRatioChanged() { Qt.callLater(popoutWin.syncPosition) }
        function onLogicalPixelDensityChanged() { Qt.callLater(popoutWin.syncPosition) }
    }

    // Animated content clipping smoothly outward from ANY of the 4 bar edges!
    RoundedSurface {
        objectName: "surfaceBackground"
        textureBounds: Qt.size(popoutWin.targetWidth, popoutWin.targetHeight)
        x: popoutWin.barEdge === "right" ? (parent.width - width) : 0
        y: popoutWin.barEdge === "bottom" ? (parent.height - height) : 0
        width: popoutWin.isHorizontalBar ? popoutWin.width : popoutWin.visualWidth
        height: popoutWin.isHorizontalBar ? popoutWin.visualHeight : popoutWin.height
        color: "transparent"
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        fillOrigin: Qt.point(popoutWin.x - (targetScreen ? targetScreen.virtualX : 0) + x,
                             popoutWin.y - (targetScreen ? targetScreen.virtualY : 0) + y)
        fillOccluders: popoutWin.backgroundOccluders
        cornerRadii: popoutWin.surfaceRadii

        Item {
            id: innerPanel
            width: popoutWin.targetWidth
            height: popoutWin.targetHeight
            opacity: Math.min(1.0, popoutWin.reveal * 1.25)

            focus: true
            Keys.onEscapePressed: popoutWin.close()

            Item {
                anchors.fill: parent
                anchors.margins: 14

                // Crisp Popout Header
                RowLayout {
                    id: panelHeader
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    spacing: 8

                    Item {
                        Layout.preferredWidth: popoutWin.section === "task_menu" ? 24 : 14
                        Layout.preferredHeight: 24
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: popoutWin.sectionGlyph(popoutWin.section)
                            size: 14
                            color: popoutWin.section === "power" ? Theme.error : Theme.accent
                        }
                        MouseArea {
                            anchors.fill: parent
                            enabled: popoutWin.section === "task_menu" && popoutWin.taskPage !== ""
                            cursorShape: Qt.PointingHandCursor
                            onClicked: popoutWin.taskPage = ""
                        }
                    }
                    Text {
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignVCenter
                        text: popoutWin.sectionTitle(popoutWin.section)
                        textFormat: Text.PlainText
                        elide: Text.ElideRight
                        Layout.minimumWidth: 0
                        font.pixelSize: 13
                        font.bold: true
                        color: Theme.textPrimary
                        verticalAlignment: Text.AlignVCenter
                        wrapMode: Text.NoWrap
                    }

                    Loader {
                        active: popoutWin.section === "controls" && sectionLoader.item !== null
                        visible: active
                        sourceComponent: active ? sectionLoader.item.headerAccessory : null
                        Layout.alignment: Qt.AlignVCenter
                    }

                    StyledRect {
                        objectName: "popoutClose"
                        Layout.preferredWidth: 26
                        Layout.preferredHeight: 26
                        radius: 8
                        color: closeMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE711"
                            size: 10
                            color: Theme.textSecondary
                        }
                        MouseArea {
                            id: closeMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: popoutWin.close()
                        }
                    }
                }

                // Memory-optimized Lazy Loader: ONLY the active popout section is instantiated in RAM/VRAM!
                // When closed, heavy views (1,700-line SettingsView, 47-thumbnail WallpaperView, CryptoView, etc.)
                // are cleanly destroyed and freed immediately.
                Loader {
                    id: sectionLoader
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: panelHeader.bottom
                    anchors.topMargin: 10
                    anchors.bottom: parent.bottom
                    active: popoutWin.surfaceOpen
                    sourceComponent: {
                        switch (popoutWin.section) {
                        case "clock": return clockComp
                        case "controls": return controlsComp
                        case "notifs": return notifsComp
                        case "power": return powerComp
                        case "desktop_menu": return desktopMenuComp
                        case "move_app": return moveAppComp
                        case "bar_menu": return barMenuComp
                        case "task_menu": return taskMenuComp
                        case "settings": return settingsComp
                        case "widgets": return widgetsComp
                        case "weather": return weatherComp
                        case "crypto": return cryptoComp
                        case "tray": return trayComp
                        case "disk": return diskComp
                        case "traffic": return trafficComp
                        case "wallpaper": return wallpaperComp
                        default: return notifsComp
                        }
                    }
                }
            }
        }
    }

    Component { id: clockComp; ClockCalendarView { compact: true } }
    Component { id: controlsComp; ControlCenterView {} }
    Component { id: notifsComp; NotificationsView { onCloseRequested: popoutWin.close() } }
    Component { id: powerComp; PowerMenuView { onCloseRequested: popoutWin.close() } }
    Component {
        id: desktopMenuComp
        DesktopMenuView {
            desktopIndex: popoutWin.desktopMenuIndex
            desktopName: popoutWin.desktopMenuName
            onCloseRequested: popoutWin.close()
        }
    }
    Component {
        id: moveAppComp
        ColumnLayout {
            id: moveDesktopPanel
            spacing: 8
            readonly property bool supported: Core.virtualDesktopBackend === "Win11 Native COM"

            function moveSelection(delta) {
                const count = moveDesktopList.count
                if (count === 0) return
                const current = moveDesktopList.currentIndex < 0 ? (delta > 0 ? -1 : 0) : moveDesktopList.currentIndex
                moveDesktopList.currentIndex = (current + delta + count) % count
                moveDesktopList.positionViewAtIndex(moveDesktopList.currentIndex, ListView.Contain)
            }

            function chooseDesktop(index) {
                if (!supported || index < 0 || index >= moveDesktopList.count) return
                Core.moveRunningAppToDesktop(popoutWin.moveAppGroupKey, moveDesktopList.model[index].index)
                popoutWin.close()
            }

            Text {
                Layout.fillWidth: true
                text: parent.supported
                      ? "Keyboard shortcuts move the foreground window. Use ↑/↓ and Enter to choose this app's desktop."
                      : "Moving windows is unavailable with the current desktop backend."
                font.pixelSize: 10
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }

            ListView {
                id: moveDesktopList
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 4
                model: Core.desktops || []
                Keys.onDownPressed: moveDesktopPanel.moveSelection(1)
                Keys.onUpPressed: moveDesktopPanel.moveSelection(-1)
                Keys.onReturnPressed: moveDesktopPanel.chooseDesktop(currentIndex)
                Keys.onEnterPressed: moveDesktopPanel.chooseDesktop(currentIndex)
                Component.onCompleted: {
                    if (count > 0) currentIndex = 0
                    forceActiveFocus()
                }
                delegate: StyledRect {
                    required property var modelData
                    required property int index
                    width: ListView.view.width
                    height: 36
                    radius: 8
                    opacity: moveDesktopPanel.supported ? 1 : 0.45
                    color: moveDesktopMouse.containsMouse || index === moveDesktopList.currentIndex
                           ? Theme.accent : Theme.surfaceContainer

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        Text {
                            Layout.fillWidth: true
                            text: modelData.name
                            font.pixelSize: 11
                            font.bold: modelData.active
                            color: moveDesktopMouse.containsMouse || index === moveDesktopList.currentIndex
                                   ? Theme.textOnAccent : Theme.textPrimary
                            elide: Text.ElideRight
                        }
                        Text {
                            text: modelData.active ? "Current" : ""
                            font.pixelSize: 9
                            color: moveDesktopMouse.containsMouse || index === moveDesktopList.currentIndex
                                   ? Theme.textOnAccent : Theme.textSecondary
                        }
                    }
                    MouseArea {
                        id: moveDesktopMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        enabled: moveDesktopPanel.supported
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                        onClicked: {
                            moveDesktopPanel.chooseDesktop(index)
                        }
                    }
                }
            }
        }
    }
    Component {
        id: taskMenuComp
        TaskMenuView { panel: popoutWin }
    }
    Component {
        id: barMenuComp
        BarMenuView {
            onCloseRequested: popoutWin.close()
            onOpenWidgetsManagerRequested: popoutWin.openOrToggle("widgets", popoutWin.requestedAnchorY)
            onOpenSettingsRequested: popoutWin.openOrToggle("settings", popoutWin.requestedAnchorY)
        }
    }
    Component { id: settingsComp; SettingsView {} }
    Component { id: widgetsComp; WidgetsManagerView {} }
    Component { id: weatherComp; WeatherView {} }
    Component { id: cryptoComp; CryptoView {} }
    Component {
        id: trayComp
        TrayMenuView {
            onCloseRequested: popoutWin.close()
            onContextMenuOpening: pid => popoutWin.beginTrayContextMenuHold(pid)
        }
    }
    Component { id: diskComp; DiskView { onCloseRequested: popoutWin.close() } }
    Component {
        id: trafficComp
        TrafficView {
            onCloseRequested: popoutWin.close()
            onOpenInternetUsageRequested: {
                popoutWin.close()
                popoutWin.openSettingsWindowRequested(12)
            }
        }
    }
    Component { id: wallpaperComp; WallpaperView { onCloseRequested: popoutWin.close() } }
}
