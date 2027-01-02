import QtQuick
import QtQuick.Layouts
import CelestiaUI

// 3-Tab Top-Center Caelestia Dashboard Hub:
// Tab 0: Media (5 Styles from Celestia + Mac Island & Dock: Classic, Pixel, One UI, Win 11, Cover + hidden Visualizer Whitelist)
// Tab 1: Performance (On-demand CPU %, RAM GB/%, Network Down/Up + Sparklines)
// Tab 2: Tool (Material You, Workspaces, Active Window, Shell Mode Switcher, Reload & Emergency Rescue)
Window {
    id: drawerWin

    required property var targetScreen
    property bool expanded: false
    readonly property bool surfaceOpen: expanded
                                        || visualWidth !== collapsedWidth
                                        || visualHeight !== collapsedHeight
    property int currentTab: 0
    property bool homeDetailsExpanded: false
    property string audioAppsPicker: ""
    onAudioAppsPickerChanged: if (audioAppsPicker.length > 0) syncAudioApps()

    ListModel { id: runningAudioApps }

    Connections {
        target: Core
        function onRunningAudioAppsChanged() {
            if (drawerWin.audioAppsPicker.length > 0) drawerWin.syncAudioApps()
        }
    }

    function syncAudioApps() {
        const apps = Core.runningAudioApps
        const pending = new Map(apps.map(app => [app.pid, app]))
        for (let i = runningAudioApps.count - 1; i >= 0; --i) {
            const row = runningAudioApps.get(i)
            const app = pending.get(row.pid)
            if (!app) runningAudioApps.remove(i)
            else {
                if (row.active !== app.active || row.exe_name !== app.exe_name || row.device_name !== app.device_name)
                    runningAudioApps.set(i, app)
                pending.delete(row.pid)
            }
        }
        pending.forEach(app => runningAudioApps.append(app))
    }

    component AudioAppsButton: StyledRect {
        id: appsButton
        required property string picker
        readonly property bool opened: drawerWin.audioAppsPicker === picker
        objectName: picker + "AudioAppsButton"
        Layout.preferredWidth: 24
        Layout.preferredHeight: 22
        radius: 6
        color: opened ? Theme.accent : Theme.surfaceContainerHigh
        FluentIcon {
            anchors.centerIn: parent
            glyph: appsButton.opened ? "\uE70E" : "\uE70D"
            size: 10
            color: appsButton.opened ? Theme.textOnAccent : Theme.textPrimary
        }
        MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: drawerWin.audioAppsPicker = appsButton.opened ? "" : appsButton.picker
        }
    }

    component AudioAppsList: ListView {
        id: appsView
        required property string picker
        objectName: picker + "AudioAppsList"
        visible: drawerWin.audioAppsPicker === picker
        Layout.fillWidth: true
        Layout.fillHeight: true
        clip: true
        spacing: 4
        boundsBehavior: Flickable.StopAtBounds
        model: runningAudioApps

        Text {
            anchors.centerIn: parent
            visible: appsView.count === 0
            text: "No active audio processes detected"
            font.pixelSize: 10
            color: Theme.textSecondary
        }

        delegate: StyledRect {
            id: appRow
            required property string exe_name
            required property int pid
            required property string device_name
            required property bool active
            width: ListView.view.width
            height: 26
            radius: 6
            color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.72)

            function addEntry(entry: string) {
                if (appsView.picker === "visualizer") Core.addVisualizerWhitelist(entry)
                else Core.addLyricsWhitelist(entry)
            }

            RowLayout {
                id: appRowLayout
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 6
                spacing: 6
                Rectangle {
                    Layout.preferredWidth: 6
                    Layout.preferredHeight: 6
                    radius: 3
                    color: appRow.active ? Theme.success : Theme.textSecondary
                    opacity: appRow.active ? 1 : 0.45
                }
                Text {
                    objectName: "audioAppName"
                    Layout.maximumWidth: appRowLayout.width * 0.45
                    text: appRow.exe_name
                    font.pixelSize: 11
                    font.bold: true
                    color: Theme.textPrimary
                    elide: Text.ElideRight
                }
                Text {
                    objectName: "audioAppPid"
                    text: "PID " + appRow.pid
                    font.pixelSize: 10
                    color: Theme.accent
                }
                Text {
                    Layout.fillWidth: true
                    text: "• " + appRow.device_name
                    font.pixelSize: 9
                    color: Theme.textSecondary
                    elide: Text.ElideRight
                }
                StyledRect {
                    objectName: "audioAppAdd"
                    Layout.preferredWidth: 44
                    Layout.preferredHeight: 20
                    radius: 5
                    color: Theme.accent
                    Text { anchors.centerIn: parent; text: "+ App"; font.pixelSize: 9; font.bold: true; color: Theme.textOnAccent }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: appRow.addEntry(appRow.exe_name)
                    }
                }
                StyledRect {
                    objectName: "audioPidAdd"
                    Layout.preferredWidth: 42
                    Layout.preferredHeight: 20
                    radius: 5
                    color: Theme.surfaceContainer
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.5)
                    Text { anchors.centerIn: parent; text: "+ PID"; font.pixelSize: 9; font.bold: true; color: Theme.textPrimary }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: appRow.addEntry(appRow.exe_name + ":" + appRow.pid)
                    }
                }
            }
        }
    }

    signal openSettingsRequested()

    readonly property string barEdge: Core.barPosition || "left"
    readonly property string drawerEdge: {
        const req = Core.drawerEdge || "auto"
        if ((req === "top" || req === "bottom" || req === "left" || req === "right") && req !== barEdge) {
            return req
        }
        if (barEdge === "left") return "right"
        if (barEdge === "right") return "left"
        if (barEdge === "top") return "bottom"
        return "top"
    }
    readonly property bool isSideDrawer: drawerEdge === "left" || drawerEdge === "right"
    readonly property bool isBarOnly: (Core.frameStyle || "full") === "left_only"
    readonly property bool hasDrawerFrameEdge: {
        if (!Core.borderEnabled || isBarOnly || (Core.frameStyle || "full") === "bar_drawer_no_frame") return false
        if ((Core.frameStyle || "full") === "full") return true
        const opp = (barEdge === "left" && drawerEdge === "right")
                    || (barEdge === "right" && drawerEdge === "left")
                    || (barEdge === "top" && drawerEdge === "bottom")
                    || (barEdge === "bottom" && drawerEdge === "top")
        return !opp
    }
    readonly property int edgeInset: hasDrawerFrameEdge ? Math.max(4, Core.borderThickness) : 0
    readonly property string mediaStyle: Core.drawerMediaStyle || "default"
    readonly property int mediaControlsHeight: 148
    readonly property int largeMediaCardHeight: 184
    readonly property int whitelistHeight: 174
    readonly property int audioPickerHeight: 112
    readonly property int mediaCardHeight: {
        if (mediaStyle === "pixel" || mediaStyle === "cover") return largeMediaCardHeight
        if (mediaStyle === "one_ui") return 174
        if (mediaStyle === "windows") return 166
        const vh = (Core.visualizerConfig && Core.visualizerConfig.max_height) ? Core.visualizerConfig.max_height : 44
        return Math.max(88, Math.min(124, vh + 42))
    }
    readonly property real mediaProgress: (Core.hasMedia && Core.mediaDurationMs > 0)
                                          ? Math.max(0.0, Math.min(1.0, Core.mediaPositionMs / Core.mediaDurationMs))
                                          : 0.0
    property bool mediaSeeking: false
    property real mediaSeekProgress: 0.0
    property int mediaSeekTargetMs: 0
    readonly property real mediaDisplayProgress: mediaSeeking ? mediaSeekProgress : mediaProgress
    readonly property int collapsedWidth: isSideDrawer ? (isBarOnly ? 0 : 6) : 88
    readonly property int collapsedHeight: isSideDrawer ? 88 : (isBarOnly ? 0 : 6)
    readonly property int expandedWidth: 500
    readonly property int expandedHeight: {
        if (currentTab === 1) return 396
        if (currentTab === 2) return 268
        const baseMediaH = mediaControlsHeight + mediaCardHeight
        const wlExtra = homeDetailsExpanded ? whitelistHeight + (audioAppsPicker.length > 0 ? audioPickerHeight : 0) : 0
        return baseMediaH + wlExtra
    }
    readonly property int backingHeight: mediaControlsHeight + largeMediaCardHeight + whitelistHeight + audioPickerHeight
    readonly property string screenName: targetScreen ? targetScreen.name : ""
    property real shaderCenter: isSideDrawer ? ((targetScreen ? targetScreen.height : Screen.height) * 0.5)
                                             : ((targetScreen ? targetScreen.width : Screen.width) * 0.5)
    property real surfaceCenter: 48
    property vector4d surfaceRadii: Qt.vector4d(22, 22, 22, 22)
    property var backgroundOccluders: []

    function formatMediaTime(ms) {
        const totalSec = Math.max(0, Math.floor((ms || 0) / 1000))
        const m = Math.floor(totalSec / 60)
        const s = totalSec % 60
        return m + ":" + (s < 10 ? "0" + s : "" + s)
    }

    component MediaSeekArea: MouseArea {
        hoverEnabled: true
        enabled: Core.hasMedia && Core.mediaDurationMs > 0
        cursorShape: Qt.PointingHandCursor

        function updateSeek(mouse) {
            const ratio = Math.max(0.0, Math.min(1.0, mouse.x / Math.max(1, width)))
            drawerWin.mediaSeekProgress = ratio
        }

        onPressed: function(mouse) {
            drawerWin.mediaSeeking = true
            updateSeek(mouse)
        }
        onPositionChanged: function(mouse) {
            if (pressed) updateSeek(mouse)
        }
        onReleased: function(mouse) {
            updateSeek(mouse)
            drawerWin.mediaSeekTargetMs = Math.round(drawerWin.mediaSeekProgress * Core.mediaDurationMs)
            Core.mediaSeek(drawerWin.mediaSeekTargetMs)
            mediaSeekCommitTimer.restart()
        }
        onCanceled: drawerWin.finishMediaSeek()
    }

    function finishMediaSeek() {
        mediaSeekCommitTimer.stop()
        mediaSeeking = false
    }

    Timer {
        id: mediaSeekCommitTimer
        interval: 2200
        repeat: false
        onTriggered: drawerWin.finishMediaSeek()
    }

    Connections {
        target: Core
        function onMediaChanged() {
            if (mediaSeeking && Math.abs(Core.mediaPositionMs - mediaSeekTargetMs) <= 750) {
                finishMediaSeek()
            }
        }
    }

    Timer {
        id: styleSwitchGuard
        interval: 650
        repeat: false
    }

    onMediaStyleChanged: {
        if (expanded && currentTab === 0) {
            styleSwitchGuard.restart()
            collapseTimer.stop()
        }
    }

    onExpandedHeightChanged: if (expanded) Qt.callLater(updateInputMask)
    onDrawerEdgeChanged: {
        Qt.callLater(syncPosition)
    }

    property real visualWidth: expanded ? expandedWidth : collapsedWidth
    property real visualHeight: expanded ? expandedHeight : collapsedHeight
    readonly property bool visualSizeSettled: visualWidth === (expanded ? expandedWidth : collapsedWidth)
                                            && visualHeight === (expanded ? expandedHeight : collapsedHeight)

    Behavior on visualWidth { NumberAnimation { duration: 210; easing.type: Easing.OutCubic } }
    Behavior on visualHeight { NumberAnimation { duration: 210; easing.type: Easing.OutCubic } }

    screen: targetScreen
    visible: Core.topDrawerEnabled && !Core.fullscreenActive && (expanded || !isBarOnly || surfaceOpen)
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    width: surfaceOpen ? (expandedWidth + (isSideDrawer ? edgeInset : 0)) : (isSideDrawer ? (collapsedWidth + edgeInset + 2) : 96)
    height: surfaceOpen ? (backingHeight + (isSideDrawer ? 0 : edgeInset)) : (isSideDrawer ? 96 : (collapsedHeight + edgeInset + 2))
    x: targetScreen ? targetScreen.virtualX : 0
    y: targetScreen ? targetScreen.virtualY : 0

    function openOrToggleTab(tabIdx) {
        if (!Core.topDrawerEnabled || Core.fullscreenActive) return
        openDelayTimer.stop()
        collapseTimer.stop()
        if (expanded && currentTab === tabIdx) {
            expanded = false
        } else {
            currentTab = tabIdx
            Core.setDashboardTab(tabIdx)
            expanded = true
        }
    }

    function switchTab(tabIdx) {
        currentTab = tabIdx
        Core.setDashboardTab(tabIdx)
    }

    function toggleHomeDetails() {
        homeDetailsExpanded = !homeDetailsExpanded
        if (!homeDetailsExpanded) {
            audioAppsPicker = ""
        }
    }

    function submitWhitelistApp() {
        const val = wlInput.text.trim()
        if (val.length > 0) {
            Core.addVisualizerWhitelist(val)
            wlInput.text = ""
        }
    }

    function submitLyricsWhitelistApp() {
        const val = lyricWlInput.text.trim()
        if (val.length > 0) {
            Core.addLyricsWhitelist(val)
            lyricWlInput.text = ""
        }
    }

    function formatSpeed(kbps) {
        if (kbps >= 1024) return (kbps / 1024.0).toFixed(1) + " MB/s"
        return kbps.toFixed(0) + " KB/s"
    }

    function syncPosition() {
        const m = WinSurface.monitorMetrics(drawerWin, screenName, Core.taskbarHidden)
        const ins = drawerWin.edgeInset
        // Keep the swapchain at one size while tabs, styles and pickers animate.
        const panelHeight = backingHeight
        let targetW = 96
        let targetH = 16
        let localX = 0
        let localY = 0

        if (drawerEdge === "top") {
            targetW = surfaceOpen ? expandedWidth : 96
            targetH = surfaceOpen ? (panelHeight + ins) : (collapsedHeight + ins + 2)
            localX = Math.round((m.width - targetW) / 2)
            localY = 0
            shaderCenter = m.width * 0.5
        } else if (drawerEdge === "bottom") {
            targetW = surfaceOpen ? expandedWidth : 96
            targetH = surfaceOpen ? (panelHeight + ins) : (collapsedHeight + ins + 2)
            localX = Math.round((m.width - targetW) / 2)
            localY = m.height - targetH
            shaderCenter = m.width * 0.5
        } else if (drawerEdge === "left") {
            targetW = surfaceOpen ? (expandedWidth + ins) : (collapsedWidth + ins + 2)
            targetH = surfaceOpen ? panelHeight : 96
            localX = 0
            localY = Math.round((m.height - targetH) / 2)
            shaderCenter = m.height * 0.5
        } else {
            // "right"
            targetW = surfaceOpen ? (expandedWidth + ins) : (collapsedWidth + ins + 2)
            targetH = surfaceOpen ? panelHeight : 96
            localX = m.width - targetW
            localY = Math.round((m.height - targetH) / 2)
            shaderCenter = m.height * 0.5
        }

        surfaceCenter = shaderCenter - (isSideDrawer ? localY : localX)
        drawerWin.x = m.x + localX
        drawerWin.y = m.y + localY
        drawerWin.width = targetW
        drawerWin.height = targetH
        WinSurface.placeFlushOnScreen(drawerWin, screenName, localX, localY, targetW, targetH)
        Qt.callLater(updateInputMask)
    }

    function panelX(w) {
        if (drawerEdge === "left") return edgeInset
        if (drawerEdge === "right") return Math.max(0, width - edgeInset - w)
        return surfaceCenter - w * 0.5
    }

    function panelY(h) {
        if (drawerEdge === "top") return edgeInset
        if (drawerEdge === "bottom") return Math.max(0, height - edgeInset - h)
        return surfaceCenter - h * 0.5
    }

    function updateInputMask() {
        if (!visible) return
        // Cover both ends of the animation without changing the native region every frame.
        const w = Math.max(visualWidth, expanded ? expandedWidth : collapsedWidth)
        const h = Math.max(visualHeight, expanded ? expandedHeight : collapsedHeight)
        const x = drawerEdge === "left" ? 0 : panelX(w)
        const y = drawerEdge === "top" ? 0 : panelY(h)
        const area = surfaceOpen ? Qt.rect(x, y, w + (isSideDrawer ? edgeInset : 0),
                                            h + (isSideDrawer ? 0 : edgeInset)) : Qt.rect(0, 0, width, height)
        WinSurface.setSurfaceMask(drawerWin, area, Qt.rect(0, 0, 0, 0))
    }

    onExpandedChanged: {
        openDelayTimer.stop()
        collapseTimer.stop()
        Core.setDashboardOpen(expanded)
        Qt.callLater(updateInputMask)
        if (expanded) WinSurface.enforceZOrder()
    }

    onClosing: event => {
        event.accepted = false
        expanded = false
    }

    onSurfaceOpenChanged: syncPosition()
    onVisualSizeSettledChanged: if (visualSizeSettled) Qt.callLater(updateInputMask)

    onVisibleChanged: {
        if (visible) {
            syncPosition()
            WinSurface.enforceZOrder()
        }
    }

    // Respect user's Top Drawer Hover settings AND `Bar Only` Style (hover disabled; hotkey / X1 still work!)
    readonly property bool hoverAllowed: visible && !isBarOnly && Core.topHoverEnabled && !(Core.topHoverDisableMaximized && Core.maximizedActive)
    onHoverAllowedChanged: {
        if (!hoverAllowed && !expanded) {
            openDelayTimer.stop()
        }
    }

    Timer {
        id: openDelayTimer
        interval: Math.max(140, Core.hoverDelayMs)
        onTriggered: {
            if (drawerHover.hovered && drawerWin.hoverAllowed) {
                drawerWin.expanded = true
            }
        }
    }

    Timer {
        id: collapseTimer
        interval: 380
        onTriggered: {
            if (!drawerHover.hovered && !wlInput.activeFocus && !lyricWlInput.activeFocus && !styleSwitchGuard.running) {
                drawerWin.expanded = false
            }
        }
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(drawerWin, false, false)
        WinSurface.registerShellLayer(drawerWin, screenName, "drawer")
        syncPosition()
    }

    Connections {
        target: Core
        function onLayoutConfigChanged() {
            drawerWin.syncPosition()
        }
    }

    Connections {
        target: drawerWin.targetScreen
        ignoreUnknownSignals: true
        function onWidthChanged() { Qt.callLater(drawerWin.syncPosition) }
        function onHeightChanged() { Qt.callLater(drawerWin.syncPosition) }
        function onVirtualXChanged() { Qt.callLater(drawerWin.syncPosition) }
        function onVirtualYChanged() { Qt.callLater(drawerWin.syncPosition) }
        function onDevicePixelRatioChanged() { Qt.callLater(drawerWin.syncPosition) }
        function onLogicalPixelDensityChanged() { Qt.callLater(drawerWin.syncPosition) }
    }

    HoverHandler {
        id: drawerHover
        onHoveredChanged: {
            if (hovered) {
                collapseTimer.stop()
                if (!drawerWin.expanded && drawerWin.hoverAllowed) {
                    openDelayTimer.restart()
                }
            } else {
                openDelayTimer.stop()
                collapseTimer.restart()
            }
        }
    }

    // Main Dashboard Hub Container (anchors flush to whichever edge drawerEdge is!)
    RoundedSurface {
        id: contentClip
        objectName: "surfaceBackground"
        textureBounds: Qt.size(drawerWin.expandedWidth, drawerWin.backingHeight)
        x: drawerWin.panelX(drawerWin.visualWidth)
        y: drawerWin.panelY(drawerWin.visualHeight)
        width: Math.max(0, drawerWin.visualWidth)
        height: Math.max(0, drawerWin.visualHeight)
        color: "transparent"
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        fillOrigin: Qt.point(drawerWin.x - (targetScreen ? targetScreen.virtualX : 0) + x,
                             drawerWin.y - (targetScreen ? targetScreen.virtualY : 0) + y)
        fillOccluders: drawerWin.backgroundOccluders
        cornerRadii: drawerWin.surfaceRadii
        visible: drawerWin.surfaceOpen

        Item {
            id: contentArea
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.top: parent.top
            width: drawerWin.expandedWidth
            height: drawerWin.expandedHeight
            opacity: drawerWin.expanded ? 1.0 : 0.0
            Behavior on opacity { NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 16
                spacing: 12

                // Top Navigation Tab Bar + Dark/Light Toggle
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 34
                        radius: 11
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.85)

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 3
                            spacing: 3

                            Repeater {
                                model: [
                                    { label: "Media", glyph: "\uEC4F" },
                                    { label: "Performance", glyph: "\uE9D9" },
                                    { label: "Tool", glyph: "\uE90F" }
                                ]

                                delegate: StyledRect {
                                    required property var modelData
                                    required property int index

                                    Layout.fillWidth: true
                                    Layout.fillHeight: true
                                    radius: 8
                                    color: drawerWin.currentTab === index
                                           ? Theme.accent
                                           : (tabMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")

                                    Row {
                                        anchors.centerIn: parent
                                        spacing: 6
                                        FluentIcon {
                                            anchors.verticalCenter: parent.verticalCenter
                                            glyph: modelData.glyph
                                            size: 13
                                            color: drawerWin.currentTab === index ? Theme.textOnAccent : Theme.textSecondary
                                        }
                                        Text {
                                            anchors.verticalCenter: parent.verticalCenter
                                            text: modelData.label
                                            font.pixelSize: 11
                                            font.bold: drawerWin.currentTab === index
                                            color: drawerWin.currentTab === index ? Theme.textOnAccent : Theme.textSecondary
                                        }
                                    }

                                    MouseArea {
                                        id: tabMa
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: drawerWin.switchTab(index)
                                    }
                                }
                            }
                        }
                    }

                    // Shell Settings Button
                    StyledRect {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 34
                        radius: 11
                        color: gearMa.containsMouse
                               ? Theme.accent
                               : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)

                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE713"
                            size: 14
                            color: gearMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }

                        MouseArea {
                            id: gearMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                drawerWin.expanded = false
                                drawerWin.openSettingsRequested()
                            }
                        }
                    }

                    // Native Fluent Dark/Light Toggle
                    StyledRect {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 34
                        radius: 11
                        color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)

                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: Theme.darkMode ? "\uE708" : "\uE706"
                            size: 14
                            color: Theme.textPrimary
                        }

                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.setDarkMode(!Theme.darkMode)
                        }
                    }
                }

                // =============================================================
                // TAB 0: MEDIA (5 Styles: Classic + Mac Island Pixel/OneUI/Win11/Cover + Hidden Visualizer Whitelist)
                // =============================================================
                ColumnLayout {
                    id: mediaTab
                    visible: drawerWin.currentTab === 0
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 8

                    readonly property bool spectrumActive: visible && drawerWin.visible && drawerWin.expanded
                                                           && Core.visualizerConfig.bg_opacity !== 0
                    readonly property int spectrumHeight: Math.max(24, Math.min(82, Core.visualizerConfig.max_height || 44))

                    Component {
                        id: drawerSpectrum
                        AudioVisualizerCanvas { }
                    }

                    // Compact 5-Style Switcher Bar (Classic + 4 Mac Island & Dock styles!)
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.preferredHeight: 24
                        Layout.maximumHeight: 24
                        spacing: 4

                        Repeater {
                            model: [
                                { id: "default", label: "Classic" },
                                { id: "pixel", label: "Pixel" },
                                { id: "one_ui", label: "One UI" },
                                { id: "windows", label: "Win 11" },
                                { id: "cover", label: "Cover" }
                            ]
                            delegate: StyledRect {
                                required property var modelData
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                radius: 7
                                readonly property bool active: drawerWin.mediaStyle === modelData.id
                                color: active
                                       ? Theme.accent
                                       : (msMa.containsMouse
                                          ? Theme.surfaceContainerHigh
                                          : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.65))
                                Text {
                                    anchors.centerIn: parent
                                    text: modelData.label
                                    font.pixelSize: 9
                                    font.bold: active
                                    color: active ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    id: msMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setDrawerMediaStyle(modelData.id)
                                }
                            }
                        }
                    }

                    // ---------------------------------------------------------
                    // STYLE 1: CLASSIC (Original Celestia-X1 Media + Visualizer)
                    // ---------------------------------------------------------
                    StyledRect {
                        visible: drawerWin.mediaStyle === "default"
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.minimumHeight: drawerWin.mediaCardHeight
                        Layout.preferredHeight: drawerWin.mediaCardHeight
                        Layout.maximumHeight: drawerWin.mediaCardHeight
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)
                        border.width: 1
                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)
                        clip: true

                        Loader {
                            active: visible && mediaTab.spectrumActive
                            sourceComponent: drawerSpectrum
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.leftMargin: 10
                            anchors.rightMargin: 10
                            anchors.bottomMargin: 4
                            height: Math.min(parent.height - 10, mediaTab.spectrumHeight)
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 10

                            StyledRect {
                                Layout.preferredWidth: 50
                                Layout.preferredHeight: 50
                                radius: 12
                                color: Theme.surfaceContainerHigh

                                RoundedImage {
                                    id: albumArt
                                    anchors.fill: parent
                                    radius: 12
                                    cacheImage: false
                                    source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                                }

                                FluentIcon {
                                    anchors.centerIn: parent
                                    visible: albumArt.status !== Image.Ready
                                    glyph: "\uEC4F"
                                    size: 18
                                    color: Theme.accent
                                }
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2

                                Text {
                                    text: Core.hasMedia ? (Core.mediaApp + " • NOW PLAYING") : "MEDIA PLAYER"
                                    font.pixelSize: 10
                                    font.weight: Font.DemiBold
                                    color: Theme.textSecondary
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: Core.hasMedia ? Core.mediaTitle : "No active media session"
                                    font.pixelSize: 13
                                    font.bold: true
                                    color: Theme.textPrimary
                                    elide: Text.ElideRight
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: Core.hasMedia && Core.mediaArtist.length > 0 ? Core.mediaArtist : "Play music in Spotify, YouTube, or VLC"
                                    font.pixelSize: 11
                                    color: Theme.textSecondary
                                    elide: Text.ElideRight
                                }
                            }

                            Row {
                                spacing: 6
                                StyledRect {
                                    width: 32; height: 32; radius: 11
                                    color: prevBtnMa.containsMouse
                                           ? Theme.surfaceContainerHigh
                                           : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.78)
                                    scale: prevBtnMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 14; color: Theme.textPrimary }
                                    MouseArea { id: prevBtnMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                                }
                                StyledRect {
                                    width: 38; height: 32; radius: 11
                                    color: Theme.accent
                                    scale: playBtnMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 15; color: Theme.textOnAccent }
                                    MouseArea { id: playBtnMa; anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                                }
                                StyledRect {
                                    width: 32; height: 32; radius: 11
                                    color: nextBtnMa.containsMouse
                                           ? Theme.surfaceContainerHigh
                                           : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.78)
                                    scale: nextBtnMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 14; color: Theme.textPrimary }
                                    MouseArea { id: nextBtnMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                                }
                            }
                        }
                    }

                    // ---------------------------------------------------------
                    // STYLE 2: ANDROID PIXEL (Mac Island `kMediaStylePixel` — Full Cover + Squircle FAB + Wavy Squiggle!)
                    // ---------------------------------------------------------
                    StyledRect {
                        visible: drawerWin.mediaStyle === "pixel"
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.minimumHeight: 184
                        Layout.preferredHeight: 184
                        Layout.maximumHeight: 184
                        radius: 22
                        color: Theme.surfaceContainer
                        clip: true

                        Loader {
                            id: pixelCover
                            anchors.fill: parent
                            active: visible && Core.hasMedia && Core.mediaThumbnailUrl.length > 0
                            readonly property bool ready: item !== null && item.status === Image.Ready
                            sourceComponent: RoundedImage {
                                objectName: "pixelMediaArtwork"
                                radius: 22
                                source: Core.mediaThumbnailUrl
                            }
                        }

                        // Rich dark Android Pixel gradient scrim over cover art
                        Rectangle {
                            anchors.fill: parent
                            radius: 22
                            gradient: Gradient {
                                GradientStop { position: 0.0; color: Qt.rgba(0.05, 0.06, 0.09, pixelCover.ready ? 0.56 : 0.85) }
                                GradientStop { position: 0.52; color: Qt.rgba(0.05, 0.06, 0.09, pixelCover.ready ? 0.50 : 0.90) }
                                GradientStop { position: 1.0; color: Qt.rgba(0.03, 0.04, 0.07, pixelCover.ready ? 0.88 : 0.95) }
                            }
                        }

                        Loader {
                            active: visible && mediaTab.spectrumActive
                            sourceComponent: drawerSpectrum
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.bottom: parent.bottom
                            anchors.leftMargin: 16
                            anchors.rightMargin: 16
                            anchors.bottomMargin: 8
                            height: Math.min(36, mediaTab.spectrumHeight)
                            opacity: 0.38
                        }

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 14
                            spacing: 6

                            // Top-left App Badge
                            RowLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: false
                                Layout.preferredHeight: 22
                                Layout.maximumHeight: 22
                                StyledRect {
                                    Layout.preferredWidth: pxAppRow.implicitWidth + 16
                                    Layout.preferredHeight: 22
                                    radius: 11
                                    color: Qt.rgba(1, 1, 1, 0.16)
                                    Row {
                                        id: pxAppRow
                                        anchors.centerIn: parent
                                        spacing: 5
                                        FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uEC4F"; size: 10; color: "#FFFFFF" }
                                        Text { anchors.verticalCenter: parent.verticalCenter; text: Core.hasMedia ? Core.mediaApp : "Media"; font.pixelSize: 10; font.bold: true; color: "#FFFFFF" }
                                    }
                                }
                                Item { Layout.fillWidth: true }
                            }

                            Item { Layout.fillHeight: true }

                            // Middle: Title/Artist left + Android Pixel Morphing Squircle Play/Pause FAB right
                            RowLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: false
                                Layout.preferredHeight: 48
                                Layout.maximumHeight: 48
                                spacing: 12

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                                        font.pixelSize: 15
                                        font.bold: true
                                        color: "#FFFFFF"
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia && Core.mediaArtist.length > 0 ? Core.mediaArtist : "Play music to control"
                                        font.pixelSize: 11
                                        color: Qt.rgba(1, 1, 1, 0.78)
                                        elide: Text.ElideRight
                                    }
                                }

                                StyledRect {
                                    Layout.preferredWidth: 46
                                    Layout.preferredHeight: 46
                                    radius: Core.mediaPlaying ? 14 : 23
                                    Behavior on radius { Anim { duration: 180 } }
                                    color: Theme.accent
                                    scale: pxPlayMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 18; color: Theme.textOnAccent }
                                    MouseArea { id: pxPlayMa; anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                                }
                            }

                            // Bottom: Prev | Animated Wavy Squiggle Timeline | Next
                            RowLayout {
                                Layout.fillWidth: true
                                Layout.fillHeight: false
                                Layout.preferredHeight: 36
                                Layout.maximumHeight: 36
                                spacing: 8

                                StyledRect {
                                    Layout.preferredWidth: 34; Layout.preferredHeight: 34; radius: 17
                                    color: pxPrevMa.containsMouse ? Qt.rgba(1, 1, 1, 0.18) : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 15; color: "#FFFFFF" }
                                    MouseArea { id: pxPrevMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 1

                                    Canvas {
                                        id: pixelWaveCanvas
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 20
                                        property real phase: 0.0
                                        property real prog: drawerWin.mediaDisplayProgress
                                        property bool isPlaying: Core.mediaPlaying && Core.hasMedia
                                        onProgChanged: requestPaint()
                                        onIsPlayingChanged: requestPaint()
                                        onVisibleChanged: if (visible) requestPaint()

                                        Timer {
                                            interval: 50
                                            repeat: true
                                            running: drawerWin.visible && drawerWin.expanded && pixelWaveCanvas.visible && pixelWaveCanvas.isPlaying
                                            onTriggered: {
                                                pixelWaveCanvas.phase = (pixelWaveCanvas.phase + 0.22) % (Math.PI * 2)
                                                pixelWaveCanvas.requestPaint()
                                            }
                                        }

                                        onPaint: {
                                            const ctx = getContext("2d")
                                            ctx.clearRect(0, 0, width, height)
                                            const midY = height * 0.5
                                            const padX = 4
                                            const usableW = Math.max(1, width - padX * 2)
                                            const reachX = padX + usableW * prog

                                            // Unplayed straight dim track
                                            ctx.beginPath()
                                            ctx.strokeStyle = "rgba(255,255,255,0.30)"
                                            ctx.lineWidth = 2.6
                                            ctx.lineCap = "round"
                                            ctx.moveTo(reachX, midY)
                                            ctx.lineTo(width - padX, midY)
                                            ctx.stroke()

                                            // Played wavy squiggle (smoothly straight when paused!)
                                            ctx.beginPath()
                                            ctx.strokeStyle = "#FFFFFF"
                                            ctx.lineWidth = 2.8
                                            ctx.lineCap = "round"
                                            const amp = isPlaying ? 3.2 : 0.0
                                            const freq = 0.24
                                            ctx.moveTo(padX, midY + Math.sin(phase) * amp)
                                            for (let x = padX + 2; x <= reachX; x += 2) {
                                                const y = midY + Math.sin((x - padX) * freq - phase) * amp
                                                ctx.lineTo(x, y)
                                            }
                                            ctx.stroke()

                                            // Android Pixel vertical pill thumb
                                            ctx.beginPath()
                                            ctx.strokeStyle = "#FFFFFF"
                                            ctx.lineWidth = 4.0
                                            ctx.lineCap = "round"
                                            ctx.moveTo(reachX, midY - 5.5)
                                            ctx.lineTo(reachX, midY + 5.5)
                                            ctx.stroke()
                                        }

                                        MediaSeekArea { anchors.fill: parent }
                                    }

                                    RowLayout {
                                        Layout.fillWidth: true
                                        visible: Core.hasMedia && Core.mediaDurationMs > 0
                                        Text { text: drawerWin.formatMediaTime(Core.mediaPositionMs); font.pixelSize: 9; color: Qt.rgba(1, 1, 1, 0.72) }
                                        Item { Layout.fillWidth: true }
                                        Text { text: drawerWin.formatMediaTime(Core.mediaDurationMs); font.pixelSize: 9; color: Qt.rgba(1, 1, 1, 0.72) }
                                    }
                                }

                                StyledRect {
                                    Layout.preferredWidth: 34; Layout.preferredHeight: 34; radius: 17
                                    color: pxNextMa.containsMouse ? Qt.rgba(1, 1, 1, 0.18) : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 15; color: "#FFFFFF" }
                                    MouseArea { id: pxNextMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                                }
                            }
                        }
                    }

                    // ---------------------------------------------------------
                    // STYLE 3: SAMSUNG ONE UI 7 (Mac Island `kMediaStyleOneUi`)
                    // ---------------------------------------------------------
                    StyledRect {
                        visible: drawerWin.mediaStyle === "one_ui"
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.minimumHeight: 174
                        Layout.preferredHeight: 174
                        Layout.maximumHeight: 174
                        radius: 22
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)
                        border.width: 1
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.32)
                        clip: true

                        // Subtle One UI top-right ambient accent wash
                        Rectangle {
                            anchors.fill: parent
                            radius: 22
                            gradient: Gradient {
                                orientation: Gradient.Horizontal
                                GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.14) }
                                GradientStop { position: 1.0; color: "transparent" }
                            }
                        }

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 16
                            spacing: 10

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12

                                StyledRect {
                                    Layout.preferredWidth: 54
                                    Layout.preferredHeight: 54
                                    radius: 14
                                    color: Theme.surfaceContainerHigh
                                    RoundedImage {
                                        id: oneUiArt
                                        anchors.fill: parent
                                        radius: 14
                                        cacheImage: false
                                        source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                                    }
                                    FluentIcon { anchors.centerIn: parent; visible: oneUiArt.status !== Image.Ready; glyph: "\uEC4F"; size: 20; color: Theme.accent }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 2
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                                        font.pixelSize: 14
                                        font.bold: true
                                        color: Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia && Core.mediaArtist.length > 0 ? Core.mediaArtist : "Samsung One UI Player"
                                        font.pixelSize: 11
                                        color: Theme.textSecondary
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        visible: Core.hasMedia
                                        Layout.fillWidth: true
                                        text: Core.mediaApp
                                        elide: Text.ElideRight
                                        font.pixelSize: 9
                                        font.bold: true
                                        color: Theme.accent
                                    }
                                }

                                Loader {
                                    active: visible && mediaTab.spectrumActive
                                    sourceComponent: drawerSpectrum
                                    Layout.preferredWidth: 148
                                    Layout.preferredHeight: Math.min(54, mediaTab.spectrumHeight)
                                }
                            }

                            // Thin sleek One UI progress line + timestamps
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Item {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 16
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: parent.width
                                        height: 4
                                        radius: 2
                                        color: Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.16)
                                        Rectangle {
                                            width: parent.width * drawerWin.mediaDisplayProgress
                                            height: parent.height
                                            radius: 2
                                            color: Theme.textPrimary
                                        }
                                    }
                                    MediaSeekArea { anchors.fill: parent }
                                }
                                RowLayout {
                                    Layout.fillWidth: true
                                    Text { text: drawerWin.formatMediaTime(Core.mediaPositionMs); font.pixelSize: 9; color: Theme.textSecondary }
                                    Item { Layout.fillWidth: true }
                                    Text { text: drawerWin.formatMediaTime(Core.mediaDurationMs); font.pixelSize: 9; color: Theme.textSecondary }
                                }
                            }

                            // Wide centered One UI transport buttons
                            Row {
                                Layout.alignment: Qt.AlignHCenter
                                spacing: 34

                                StyledRect {
                                    width: 38; height: 38; radius: 19
                                    color: ouPrevMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 17; color: Theme.textPrimary }
                                    MouseArea { id: ouPrevMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                                }
                                StyledRect {
                                    width: 44; height: 44; radius: 22
                                    color: ouPlayMa.containsMouse ? Theme.accent : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                    scale: ouPlayMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 20; color: ouPlayMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { id: ouPlayMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                                }
                                StyledRect {
                                    width: 38; height: 38; radius: 19
                                    color: ouNextMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 17; color: Theme.textPrimary }
                                    MouseArea { id: ouNextMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                                }
                            }
                        }
                    }

                    // ---------------------------------------------------------
                    // STYLE 4: WINDOWS 11 FLYOUT (Mac Island `kMediaStyleWindows`)
                    // ---------------------------------------------------------
                    StyledRect {
                        visible: drawerWin.mediaStyle === "windows"
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.minimumHeight: 166
                        Layout.preferredHeight: 166
                        Layout.maximumHeight: 166
                        radius: 14
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.92)
                        border.width: 1
                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.40)

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 14
                            spacing: 8

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                FluentIcon { glyph: "\uEC4F"; size: 11; color: Theme.accent }
                                Text {
                                    text: Core.hasMedia ? Core.mediaApp : "Windows Media"
                                    font.pixelSize: 10
                                    font.weight: Font.DemiBold
                                    color: Theme.textSecondary
                                }
                                Item { Layout.fillWidth: true }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 4
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia ? Core.mediaTitle : "No media playing"
                                        font.pixelSize: 14
                                        font.bold: true
                                        color: Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: Core.hasMedia && Core.mediaArtist.length > 0 ? Core.mediaArtist : "Start playback to see controls"
                                        font.pixelSize: 11
                                        color: Theme.textSecondary
                                        elide: Text.ElideRight
                                    }

                                    // Compact Win11 transport controls directly under text
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.topMargin: 4
                                        spacing: 8
                                        StyledRect {
                                            Layout.preferredWidth: 30; Layout.preferredHeight: 30; radius: 7
                                            color: wPrevMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                                            MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 13; color: Theme.textPrimary }
                                            MouseArea { id: wPrevMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                                        }
                                        StyledRect {
                                            Layout.preferredWidth: 34; Layout.preferredHeight: 30; radius: 7
                                            color: wPlayMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                                            MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 14; color: wPlayMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                                            MouseArea { id: wPlayMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                                        }
                                        StyledRect {
                                            Layout.preferredWidth: 30; Layout.preferredHeight: 30; radius: 7
                                            color: wNextMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                                            MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 13; color: Theme.textPrimary }
                                            MouseArea { id: wNextMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                                        }
                                        Loader {
                                            active: visible && mediaTab.spectrumActive
                                            sourceComponent: drawerSpectrum
                                            Layout.fillWidth: true
                                            Layout.leftMargin: 8
                                            Layout.preferredHeight: Math.min(30, mediaTab.spectrumHeight)
                                        }
                                    }
                                }

                                // Win11 Right-Aligned Album Art
                                StyledRect {
                                    Layout.preferredWidth: 66
                                    Layout.preferredHeight: 66
                                    radius: 10
                                    color: Theme.surfaceContainerHigh
                                    RoundedImage {
                                        id: win11Art
                                        anchors.fill: parent
                                        radius: 10
                                        cacheImage: false
                                        source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                                    }
                                    FluentIcon { anchors.centerIn: parent; visible: win11Art.status !== Image.Ready; glyph: "\uEC4F"; size: 22; color: Theme.accent }
                                }
                            }

                            // Signature Windows 11 Accent Slider with Circular Knob + Inner Accent Dot
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 8
                                Text { text: drawerWin.formatMediaTime(Core.mediaPositionMs); font.pixelSize: 9; color: Theme.textSecondary }

                                Item {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 16
                                    Rectangle {
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: parent.width
                                        height: 4
                                        radius: 2
                                        color: Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.18)
                                        Rectangle {
                                            width: parent.width * drawerWin.mediaDisplayProgress
                                            height: parent.height
                                            radius: 2
                                            color: Theme.accent
                                        }
                                    }
                                    // Win11 circular thumb knob
                                    Rectangle {
                                        x: Math.max(0, Math.min(parent.width - width, parent.width * drawerWin.mediaDisplayProgress - width * 0.5))
                                        anchors.verticalCenter: parent.verticalCenter
                                        width: 14; height: 14; radius: 7
                                        color: Theme.darkMode ? "#454545" : "#FFFFFF"
                                        border.width: 1
                                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.55)
                                        Rectangle {
                                            anchors.centerIn: parent
                                            width: 8; height: 8; radius: 4
                                            color: Theme.accent
                                        }
                                    }
                                    MediaSeekArea { anchors.fill: parent }
                                }

                                Text { text: drawerWin.formatMediaTime(Core.mediaDurationMs); font.pixelSize: 9; color: Theme.textSecondary }
                            }
                        }
                    }

                    // ---------------------------------------------------------
                    // STYLE 5: COVER ART / COMPACT (Mac Island `kMediaStyleCompact`)
                    // ---------------------------------------------------------
                    StyledRect {
                        visible: drawerWin.mediaStyle === "cover"
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.minimumHeight: 184
                        Layout.preferredHeight: 184
                        Layout.maximumHeight: 184
                        radius: 20
                        color: Theme.surfaceContainer
                        clip: true

                        RoundedImage {
                            id: compactCover
                            anchors.fill: parent
                            radius: 20
                            cacheImage: false
                            source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                        }

                        // Dual top + bottom scrims so white text & controls pop cleanly over any cover art
                        Rectangle {
                            anchors.fill: parent
                            radius: 20
                            gradient: Gradient {
                                GradientStop { position: 0.0; color: Qt.rgba(0, 0, 0, 0.72) }
                                GradientStop { position: 0.45; color: Qt.rgba(0, 0, 0, 0.22) }
                                GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.84) }
                            }
                        }

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 16
                            spacing: 6

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 2
                                Text {
                                    Layout.fillWidth: true
                                    text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                                    font.pixelSize: 15
                                    font.bold: true
                                    color: "#FFFFFF"
                                    elide: Text.ElideRight
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: Core.hasMedia && Core.mediaArtist.length > 0 ? (Core.mediaArtist + " • " + Core.mediaApp) : "Cover Art Mode"
                                    font.pixelSize: 11
                                    color: Qt.rgba(1, 1, 1, 0.82)
                                    elide: Text.ElideRight
                                }
                            }

                            Item {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                Loader {
                                    active: visible && mediaTab.spectrumActive
                                    sourceComponent: drawerSpectrum
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    anchors.bottom: parent.bottom
                                    width: parent.width
                                    height: Math.min(parent.height, mediaTab.spectrumHeight)
                                }
                            }

                            // Crisp white overlay progress line
                            Item {
                                Layout.fillWidth: true
                                Layout.preferredHeight: 16
                                Rectangle {
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: parent.width
                                    height: 3.5
                                    radius: 2
                                    color: Qt.rgba(1, 1, 1, 0.30)
                                    Rectangle {
                                        width: parent.width * drawerWin.mediaDisplayProgress
                                        height: parent.height
                                        radius: 2
                                        color: "#FFFFFF"
                                    }
                                }
                                MediaSeekArea { anchors.fill: parent }
                            }

                            Row {
                                Layout.alignment: Qt.AlignHCenter
                                spacing: 24
                                topPadding: 2

                                StyledRect {
                                    width: 36; height: 36; radius: 18
                                    color: cvPrevMa.containsMouse ? Qt.rgba(1, 1, 1, 0.22) : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 16; color: "#FFFFFF" }
                                    MouseArea { id: cvPrevMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                                }
                                StyledRect {
                                    width: 44; height: 44; radius: 22
                                    color: cvPlayMa.containsMouse ? Qt.rgba(1, 1, 1, 0.32) : Qt.rgba(1, 1, 1, 0.20)
                                    scale: cvPlayMa.pressed ? 0.90 : 1.0
                                    Behavior on scale { Anim { duration: 90 } }
                                    MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 19; color: "#FFFFFF" }
                                    MouseArea { id: cvPlayMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                                }
                                StyledRect {
                                    width: 36; height: 36; radius: 18
                                    color: cvNextMa.containsMouse ? Qt.rgba(1, 1, 1, 0.22) : "transparent"
                                    MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 16; color: "#FFFFFF" }
                                    MouseArea { id: cvNextMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                                }
                            }
                        }
                    }

                    // Collapsible Visualizer Whitelist Block (Hidden by default; revealed via bottom expand line!)
                    ColumnLayout {
                        visible: drawerWin.homeDetailsExpanded
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 8

                        // Audio Visualizer App Whitelist Editor + Live Running Audio Apps (with PID!) Expander
                        StyledRect {
                            Layout.fillWidth: true
                            Layout.preferredHeight: drawerWin.audioAppsPicker === "visualizer" ? 180 : 68
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)
                            border.width: 1
                            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 8
                                spacing: 5

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    FluentIcon { Layout.alignment: Qt.AlignVCenter; glyph: "\uE9E9"; size: 12; color: Theme.accent }
                                    Text {
                                        Layout.alignment: Qt.AlignVCenter
                                        text: "VISUALIZER WHITELIST"
                                        font.pixelSize: 10
                                        font.bold: true
                                        color: Theme.textSecondary
                                        Layout.fillWidth: true
                                    }

                                    StyledRect {
                                        Layout.preferredWidth: 126
                                        Layout.preferredHeight: 22
                                        radius: 6
                                        color: Theme.surfaceContainerHigh
                                        border.width: wlInput.activeFocus ? 1 : 0
                                        border.color: Theme.accent

                                        TextInput {
                                            id: wlInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 6
                                            anchors.rightMargin: 6
                                            verticalAlignment: TextInput.AlignVCenter
                                            color: Theme.textPrimary
                                            selectionColor: Theme.accent
                                            selectedTextColor: Theme.textOnAccent
                                            font.pixelSize: 10
                                            clip: true
                                            onActiveFocusChanged: {
                                                if (activeFocus) {
                                                    collapseTimer.stop()
                                                    WinSurface.focusShellWindow(drawerWin)
                                                }
                                            }
                                            Keys.onReturnPressed: drawerWin.submitWhitelistApp()
                                            Keys.onEnterPressed: drawerWin.submitWhitelistApp()

                                            Text {
                                                anchors.verticalCenter: parent.verticalCenter
                                                text: "app or app:PID"
                                                font.pixelSize: 10
                                                color: Theme.textSecondary
                                                opacity: 0.65
                                                visible: wlInput.text.length === 0
                                            }
                                        }
                                    }

                                    StyledRect {
                                        Layout.preferredWidth: 22
                                        Layout.preferredHeight: 22
                                        radius: 6
                                        color: Theme.accent
                                        FluentIcon { anchors.centerIn: parent; glyph: "\uE710"; size: 10; color: Theme.textOnAccent }
                                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: drawerWin.submitWhitelistApp() }
                                    }

                                    AudioAppsButton { picker: "visualizer" }
                                }

                                // Whitelisted Chips Row
                                ListView {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 24
                                    orientation: ListView.Horizontal
                                    clip: true
                                    spacing: 5
                                    model: Core.visualizerWhitelist

                                    delegate: StyledRect {
                                        required property string modelData
                                        height: 22
                                        width: chipRow.implicitWidth + 14
                                        radius: 7
                                        color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                        border.width: 1
                                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                                        Row {
                                            id: chipRow
                                            anchors.centerIn: parent
                                            spacing: 5
                                            Text { text: modelData; font.pixelSize: 10; font.bold: true; color: Theme.textPrimary }
                                            FluentIcon {
                                                glyph: "\uE711"
                                                size: 8
                                                color: Theme.textSecondary
                                                anchors.verticalCenter: parent.verticalCenter
                                            }
                                        }
                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: Core.removeVisualizerWhitelist(modelData)
                                        }
                                    }
                                }

                                AudioAppsList { picker: "visualizer" }
                            }
                        }

                        // Lyrics App Whitelist Editor (only matching apps fetch lyrics)
                        StyledRect {
                            Layout.fillWidth: true
                            Layout.preferredHeight: drawerWin.audioAppsPicker === "lyrics" ? 200 : 88
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)
                            border.width: 1
                            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                            ColumnLayout {
                                anchors.fill: parent
                                anchors.margins: 8
                                spacing: 5

                                RowLayout {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    FluentIcon { Layout.alignment: Qt.AlignVCenter; glyph: "\uE8D6"; size: 12; color: Theme.accent }
                                    Text {
                                        Layout.alignment: Qt.AlignVCenter
                                        text: "LYRICS WHITELIST"
                                        font.pixelSize: 10
                                        font.bold: true
                                        color: Theme.textSecondary
                                        Layout.fillWidth: true
                                    }

                                    StyledRect {
                                        Layout.preferredWidth: 126
                                        Layout.preferredHeight: 22
                                        radius: 6
                                        color: Theme.surfaceContainerHigh
                                        border.width: lyricWlInput.activeFocus ? 1 : 0
                                        border.color: Theme.accent

                                        TextInput {
                                            id: lyricWlInput
                                            anchors.fill: parent
                                            anchors.leftMargin: 6
                                            anchors.rightMargin: 6
                                            verticalAlignment: TextInput.AlignVCenter
                                            color: Theme.textPrimary
                                            selectionColor: Theme.accent
                                            selectedTextColor: Theme.textOnAccent
                                            font.pixelSize: 10
                                            clip: true
                                            onActiveFocusChanged: {
                                                if (activeFocus) {
                                                    collapseTimer.stop()
                                                    WinSurface.focusShellWindow(drawerWin)
                                                }
                                            }
                                            Keys.onReturnPressed: drawerWin.submitLyricsWhitelistApp()
                                            Keys.onEnterPressed: drawerWin.submitLyricsWhitelistApp()

                                            Text {
                                                anchors.verticalCenter: parent.verticalCenter
                                                text: "app, app id or app:PID"
                                                font.pixelSize: 10
                                                color: Theme.textSecondary
                                                opacity: 0.65
                                                visible: lyricWlInput.text.length === 0
                                            }
                                        }
                                    }

                                    StyledRect {
                                        Layout.preferredWidth: 22
                                        Layout.preferredHeight: 22
                                        radius: 6
                                        color: Theme.accent
                                        FluentIcon { anchors.centerIn: parent; glyph: "\uE710"; size: 10; color: Theme.textOnAccent }
                                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: drawerWin.submitLyricsWhitelistApp() }
                                    }

                                    AudioAppsButton { picker: "lyrics" }
                                }

                                ListView {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 40
                                    orientation: ListView.Horizontal
                                    clip: true
                                    spacing: 5
                                    model: Core.lyricsWhitelist

                                    Text {
                                        y: 4
                                        text: "Empty list disables lyrics"
                                        font.pixelSize: 10
                                        color: Theme.textSecondary
                                        visible: Core.lyricsWhitelist.length === 0
                                    }

                                    delegate: StyledRect {
                                        required property string modelData
                                        height: 22
                                        width: lyricChipRow.implicitWidth + 14
                                        radius: 7
                                        color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                        border.width: 1
                                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                                        Row {
                                            id: lyricChipRow
                                            anchors.centerIn: parent
                                            spacing: 5
                                            Text { text: modelData; font.pixelSize: 10; font.bold: true; color: Theme.textPrimary }
                                            FluentIcon {
                                                glyph: "\uE711"
                                                size: 8
                                                color: Theme.textSecondary
                                                anchors.verticalCenter: parent.verticalCenter
                                            }
                                        }
                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: Core.removeLyricsWhitelist(modelData)
                                        }
                                    }
                                }
                                AudioAppsList { picker: "lyrics" }
                            }
                        }
                    }

                    // Sleek Bottom Expand/Collapse Line Handle (click to show/hide Visualizer Whitelist)
                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 16

                        Rectangle {
                            anchors.centerIn: parent
                            width: expandLineMa.containsMouse ? 92 : 60
                            height: 4
                            radius: 2
                            color: expandLineMa.containsMouse ? Theme.accent : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.45)
                            Behavior on width { Anim { duration: 150 } }
                            Behavior on color { ColorAnimation { duration: 150 } }
                        }

                        MouseArea {
                            id: expandLineMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: drawerWin.toggleHomeDetails()
                        }
                    }
                }

                // =============================================================
                // TAB 1: PERFORMANCE (On-Demand CPU, RAM, Network + Sparklines)
                // =============================================================
                ColumnLayout {
                    visible: drawerWin.currentTab === 1
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 10

                    // CPU Card + 24-point Sparkline
                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 112
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)
                        border.width: 1
                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 6

                            RowLayout {
                                Layout.fillWidth: true
                                FluentIcon { glyph: "\uE950"; size: 15; color: Theme.accent }
                                Text { text: "CPU UTILIZATION"; font.pixelSize: 11; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                                Text { text: Core.cpuPercent + "%"; font.pixelSize: 18; font.bold: true; color: Theme.textPrimary }
                            }

                            Row {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                spacing: 4
                                Repeater {
                                    model: Core.cpuHistory
                                    delegate: Rectangle {
                                        required property var modelData
                                        anchors.bottom: parent.bottom
                                        width: Math.max(4, (parent.width - 23 * 4) / 24)
                                        height: Math.max(4, parent.height * Number(modelData))
                                        radius: 3
                                        color: Theme.accent
                                        Behavior on height { Anim { duration: 180 } }
                                    }
                                }
                            }
                        }
                    }

                    // RAM Card + 24-point Sparkline
                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 112
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)
                        border.width: 1
                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 6

                            RowLayout {
                                Layout.fillWidth: true
                                FluentIcon { glyph: "\uE7F4"; size: 15; color: Theme.accentSecondary }
                                Text { text: "MEMORY (RAM)"; font.pixelSize: 11; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                                Text {
                                    text: Core.ramUsedGb.toFixed(1) + " / " + Core.ramTotalGb.toFixed(1) + " GB (" + Core.ramPercent + "%)"
                                    font.pixelSize: 14
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                            }

                            Row {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                spacing: 4
                                Repeater {
                                    model: Core.ramHistory
                                    delegate: Rectangle {
                                        required property var modelData
                                        anchors.bottom: parent.bottom
                                        width: Math.max(4, (parent.width - 23 * 4) / 24)
                                        height: Math.max(4, parent.height * Number(modelData))
                                        radius: 3
                                        color: Theme.accentSecondary
                                        Behavior on height { Anim { duration: 180 } }
                                    }
                                }
                            }
                        }
                    }

                    // Network Throughput Row
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 8

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 12; spacing: 10
                                FluentIcon { glyph: "\uE896"; size: 18; color: Theme.success }
                                Column {
                                    Text { text: "DOWNLOAD"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                                    Text { text: drawerWin.formatSpeed(Core.netDownKbps); font.pixelSize: 16; font.bold: true; color: Theme.textPrimary }
                                }
                            }
                        }

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)
                            RowLayout {
                                anchors.fill: parent; anchors.margins: 12; spacing: 10
                                FluentIcon { glyph: "\uE898"; size: 18; color: Theme.accent }
                                Column {
                                    Text { text: "UPLOAD"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                                    Text { text: drawerWin.formatSpeed(Core.netUpKbps); font.pixelSize: 16; font.bold: true; color: Theme.textPrimary }
                                }
                            }
                        }
                    }
                }

                // =============================================================
                // TAB 2: TOOL (Material You, Workspaces, Active Window, Shell Modes, Reload & Emergency Rescue)
                // =============================================================
                ColumnLayout {
                    visible: drawerWin.currentTab === 2
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 9

                    // Material You + Workspaces
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.preferredHeight: 50
                        Layout.maximumHeight: 50
                        spacing: 8

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.78)
                            border.width: 1
                            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 10
                                spacing: 8

                                Row {
                                    spacing: 4
                                    Rectangle { width: 12; height: 12; radius: 6; color: Theme.accent }
                                    Rectangle { width: 12; height: 12; radius: 6; color: Theme.accentSecondary }
                                    Rectangle { width: 12; height: 12; radius: 6; color: Theme.surfaceContainerHigh; border.width: 1; border.color: Theme.outline }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 1
                                    Text { text: "MATERIAL YOU"; font.pixelSize: 10; font.weight: Font.DemiBold; color: Theme.textSecondary }
                                    Text { text: Core.paletteSource; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary; elide: Text.ElideRight; Layout.fillWidth: true }
                                }

                                StyledRect {
                                    Layout.preferredWidth: 28; Layout.preferredHeight: 28; radius: 8
                                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                                    FluentIcon { anchors.centerIn: parent; glyph: "\uE72C"; size: 13; color: Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshWallpaperTheme() }
                                }
                            }
                        }

                        StyledRect {
                            Layout.preferredWidth: 164
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.78)
                            border.width: 1
                            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                            Column {
                                anchors.centerIn: parent
                                spacing: 2
                                Text { anchors.horizontalCenter: parent.horizontalCenter; text: "WORKSPACES"; font.pixelSize: 10; font.weight: Font.DemiBold; color: Theme.textSecondary }
                                Text { anchors.horizontalCenter: parent.horizontalCenter; text: Core.virtualDesktopBackend; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
                            }
                        }
                    }

                    // Active Window Pill
                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 36
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72)

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            anchors.rightMargin: 12
                            spacing: 8
                            FluentIcon { glyph: "\uE7C4"; size: 13; color: Theme.accentSecondary }
                            Text {
                                Layout.fillWidth: true
                                text: Core.activeWindowTitle
                                font.pixelSize: 12
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            Text {
                                text: "Alt+Space: Launcher"
                                font.pixelSize: 10
                                color: Theme.textSecondary
                            }
                        }
                    }

                    // Shell Mode Switcher
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.preferredHeight: 34
                        Layout.maximumHeight: 34
                        spacing: 8

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Core.shellMode === "safe_companion"
                                   ? Theme.accent
                                   : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                            Text {
                                anchors.centerIn: parent
                                text: "Mode 1: Safe Companion"
                                font.pixelSize: 12
                                font.bold: true
                                color: Core.shellMode === "safe_companion" ? Theme.textOnAccent : Theme.textPrimary
                            }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setShellMode("safe_companion") }
                        }

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Core.shellMode === "soft_replacement"
                                   ? Theme.accent
                                   : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                            Text {
                                anchors.centerIn: parent
                                text: "Mode 2: Hide Taskbar"
                                font.pixelSize: 12
                                font.bold: true
                                color: Core.shellMode === "soft_replacement" ? Theme.textOnAccent : Theme.textPrimary
                            }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setShellMode("soft_replacement") }
                        }
                    }

                    // Footer Actions (Reload + Emergency Rescue)
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        Layout.preferredHeight: 34
                        Layout.maximumHeight: 34
                        spacing: 8

                        StyledRect {
                            Layout.preferredWidth: 122
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                            Row {
                                anchors.centerIn: parent; spacing: 6
                                FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE72C"; size: 12; color: Theme.textPrimary }
                                Text { anchors.verticalCenter: parent.verticalCenter; text: "Reload"; font.pixelSize: 12; font.weight: Font.Medium; color: Theme.textPrimary }
                            }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.reloadConfig() }
                        }

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            radius: Theme.radiusSmall
                            color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.20)
                            border.width: 1
                            border.color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.5)
                            Row {
                                anchors.centerIn: parent; spacing: 6
                                FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uEA18"; size: 13; color: Theme.warning }
                                Text { anchors.verticalCenter: parent.verticalCenter; text: "Emergency Rescue"; font.pixelSize: 12; font.bold: true; color: Theme.warning }
                            }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.triggerRescue() }
                        }
                    }

                    Item { Layout.fillHeight: true }
                }
            }
        }
    }
}
