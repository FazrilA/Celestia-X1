import QtQuick
import QtQuick.Controls.Basic as Controls
import QtQuick.Layouts
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// App search with a legacy bottom position or an edge-attached drawer.
Window {
    id: launcherWin
    property var backgroundOccluders: []

    required property var targetScreen
    property bool open: false
    readonly property bool surfaceOpen: open || reveal > 0
    property int selectedIndex: 0
    property bool justOpened: false
    property double lastClosedMs: 0
    property real anchorCoord: -1
    property bool barTriggerHovered: false
    property bool openedFromHover: false
    property bool takeoverPinned: false
    property bool componentReady: false
    property vector4d surfaceRadii: Qt.vector4d(22, 22, 22, 22)
    property var contextApp: null // { name, path } when right-clicking an app row
    readonly property bool allApps: searchInput.text.trim().length === 0
    property bool fileSearchMode: false
    property bool letterPickerOpen: false
    readonly property var selectedEntry: Core.launcherResults && Core.launcherResults.length > selectedIndex
                                          ? Core.launcherResults[selectedIndex] : null

    readonly property int expandedWidth: fileSearchMode ? 720 : 520
    readonly property int expandedHeight: fileSearchMode ? 430 : 376
    readonly property var presentation: Core.presentationConfig || ({})
    readonly property string launcherPosition: presentation.launcher_position === "dashboard" || presentation.launcher_position === "widget"
                                               ? presentation.launcher_position : "bottom"
    readonly property bool drawerMode: launcherPosition !== "bottom"
    readonly property string barEdge: Core.barPosition || "left"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property string dashboardEdge: SurfaceLayout.drawerEdge(barEdge, Core.drawerEdge || "auto")
    readonly property string surfaceEdge: launcherPosition === "widget" ? barEdge
                                          : (launcherPosition === "dashboard" ? dashboardEdge : "bottom")
    readonly property bool hoverAutoCloseEnabled: drawerMode && Core.barHoverPopout
    readonly property string screenName: targetScreen ? targetScreen.name : ""
    readonly property real screenWidth: targetScreen ? targetScreen.width : Screen.width
    readonly property real screenHeight: targetScreen ? targetScreen.height : Screen.height

    property rect panelRect: Qt.rect(0, 0, expandedWidth, expandedHeight)
    property real reveal: open ? 1 : 0
    readonly property bool verticalDrawer: drawerMode && (surfaceEdge === "left" || surfaceEdge === "right")
    readonly property real visualWidth: surfaceOpen && !Core.fullscreenActive
        ? panelRect.width * (drawerMode && !verticalDrawer ? 1 : reveal) : 0
    readonly property real visualHeight: surfaceOpen && !Core.fullscreenActive
        ? panelRect.height * (verticalDrawer ? 1 : reveal) : 0
    readonly property real visualX: panelRect.x + (surfaceEdge === "left" ? 0
                                                : (surfaceEdge === "right" ? panelRect.width - visualWidth
                                                   : (panelRect.width - visualWidth) * 0.5))
    readonly property real visualY: panelRect.y + (surfaceEdge === "top" ? 0
                                                : (surfaceEdge === "bottom" ? panelRect.height - visualHeight
                                                   : (panelRect.height - visualHeight) * 0.5))

    Behavior on reveal { NumberAnimation { duration: launcherWin.open ? 210 : 170; easing.type: Easing.OutCubic } }

    screen: targetScreen
    visible: (open || surfaceOpen) && !Core.fullscreenActive
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    width: expandedWidth
    height: expandedHeight
    x: 0
    y: 0

    function syncPosition() {
        const m = WinSurface.monitorMetrics(launcherWin, screenName, Core.taskbarHidden)
        const ins = SurfaceLayout.insets(barEdge, barSize, Core.frameStyle || "full",
                                         Core.borderEnabled, Core.borderThickness, dashboardEdge)
        const workX = m.workX === undefined ? 0 : m.workX
        const workY = m.workY === undefined ? 0 : m.workY
        const workWidth = m.workWidth === undefined ? m.width : m.workWidth
        const workHeight = m.workHeight === undefined ? m.height : m.workHeight
        // Native work bounds can already contain the bar's reserved area.
        ins.left = Math.max(ins.left, workX)
        ins.top = Math.max(ins.top, workY)
        ins.right = Math.max(ins.right, m.width - workX - workWidth)
        ins.bottom = Math.max(ins.bottom, m.height - workY - workHeight)
        const r = SurfaceLayout.edgeRect(surfaceEdge, launcherPosition === "widget" ? anchorCoord : -1,
                                         expandedWidth, expandedHeight, m.width, m.height, ins)
        panelRect = Qt.rect(Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height))
        launcherWin.x = m.x + panelRect.x
        launcherWin.y = m.y + panelRect.y
        launcherWin.width = panelRect.width
        launcherWin.height = panelRect.height
        WinSurface.placeFlushOnScreen(launcherWin, screenName, panelRect.x, panelRect.y, panelRect.width, panelRect.height)
    }

    function updateHoverAutoClose() {
        if (!componentReady) return
        if (!hoverAutoCloseEnabled || !open || takeoverPinned || barTriggerHovered || launcherHover.hovered) {
            hoverAutoCloseTimer.stop()
        } else {
            hoverAutoCloseTimer.restart()
        }
    }

    onAnchorCoordChanged: if (componentReady && surfaceOpen) syncPosition()
    onLauncherPositionChanged: if (componentReady) syncPosition()
    onSurfaceEdgeChanged: if (componentReady) syncPosition()
    onScreenNameChanged: if (componentReady) syncPosition()
    onScreenWidthChanged: if (componentReady) syncPosition()
    onScreenHeightChanged: if (componentReady) syncPosition()
    onExpandedWidthChanged: if (componentReady) syncPosition()
    onExpandedHeightChanged: if (componentReady) syncPosition()
    onBarTriggerHoveredChanged: updateHoverAutoClose()
    onHoverAutoCloseEnabledChanged: updateHoverAutoClose()

    Connections {
        target: launcherWin.targetScreen
        ignoreUnknownSignals: true
        function onDevicePixelRatioChanged() { Qt.callLater(launcherWin.syncPosition) }
        function onLogicalPixelDensityChanged() { Qt.callLater(launcherWin.syncPosition) }
    }

    function toggle() {
        if (open) {
            if (openedFromHover) openLauncher()
            else closeLauncher()
            return
        }
        // Prevent focus-loss race when clicking Left Bar Search button while Launcher is open
        if ((Date.now() - lastClosedMs) < 380) {
            return
        }
        openLauncher()
    }

    function toggleTakeover() {
        if (open) {
            closeLauncher()
            return
        }
        openLauncher(true, true)
    }

    function openFromHover() {
        if (!hoverAutoCloseEnabled) return
        if (!open) openLauncher(true)
        else updateHoverAutoClose()
    }

    function openLauncher(takeFocus, pinUntilToggle) {
        if (Core.fullscreenActive) return
        const focusRequested = takeFocus !== false
        hoverAutoCloseTimer.stop()
        if (!open) {
            takeoverPinned = pinUntilToggle === true && drawerMode
            openedFromHover = !focusRequested
            WinSurface.configureShellWindow(launcherWin, !focusRequested, false)
            syncPosition()
            contextApp = null
            selectedIndex = 0
            searchInput.text = ""
            fileSearchMode = false
            open = true
            justOpened = true
            Core.searchApps("")
            justOpenedTimer.restart()
        }
        if (focusRequested) {
            openedFromHover = false
            WinSurface.configureShellWindow(launcherWin, false, false)
            WinSurface.focusShellWindow(launcherWin)
            searchInput.forceActiveFocus()
            focusTimer.restart()
        }
        updateHoverAutoClose()
    }

    onClosing: event => {
        event.accepted = false
        closeLauncher()
    }

    function closeLauncher() {
        if (open) {
            lastClosedMs = Date.now()
        }
        hoverAutoCloseTimer.stop()
        focusTimer.stop()
        justOpenedTimer.stop()
        justOpened = false
        contextApp = null
        letterPickerOpen = false
        fileSearchMode = false
        openedFromHover = false
        takeoverPinned = false
        open = false
    }

    function launchSelected() {
        if (letterPickerOpen) {
            letterPickerOpen = false
            return
        }
        const items = Core.launcherResults
        if (!items || items.length === 0) return
        const idx = Math.max(0, Math.min(selectedIndex, items.length - 1))
        const item = items[idx]
        if (item && !item.is_calc) {
            Core.launchApp(item.path)
            closeLauncher()
        }
    }

    function moveSelection(step) {
        letterPickerOpen = false
        const count = resultsList.count
        if (!count) return
        selectedIndex = (selectedIndex + step + count) % count
        resultsList.positionViewAtIndex(selectedIndex, ListView.Contain)
    }

    function formatFileSize(bytes) {
        if (bytes < 1024) return bytes + " B"
        const units = ["KB", "MB", "GB", "TB"]
        let size = bytes
        let unit = -1
        do { size /= 1024; unit++ } while (size >= 1024 && unit < units.length - 1)
        return size.toFixed(1) + " " + units[unit]
    }

    function showApp(index) {
        resultsList.cancelFlick()
        contextApp = null
        letterPickerOpen = false
        selectedIndex = index
        resultsList.positionViewAtIndex(index, ListView.Beginning)
        searchInput.forceActiveFocus()
    }

    function pageApps(direction) {
        const stride = resultsList.rowHeight + resultsList.spacing
        const rows = Math.max(1, Math.floor((resultsList.height + resultsList.spacing) / stride))
        // Wheel scrolling can leave the selection off screen and a row partially visible.
        const top = (resultsList.contentY - resultsList.originY) / stride
        const first = direction > 0 ? Math.floor(top) : Math.ceil(top)
        showApp(Math.max(0, Math.min(resultsList.count - 1, first + direction * rows)))
    }

    component NavigationButton: StyledRect {
        id: button
        required property string label
        property bool highlighted: false
        signal clicked()

        implicitWidth: 30
        implicitHeight: 30
        radius: 8
        opacity: enabled ? 1 : 0.38
        color: highlighted || buttonArea.containsMouse ? Theme.accent : Theme.surfaceContainer
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: if (enabled) clicked()

        Text {
            anchors.centerIn: parent
            text: button.label
            font.pixelSize: 13
            font.bold: true
            color: button.highlighted || buttonArea.containsMouse ? Theme.textOnAccent : Theme.textPrimary
        }
        MouseArea {
            id: buttonArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: button.clicked()
        }
    }

    component ContextLabel: RowLayout {
        id: actionLabel
        required property string glyph
        required property string label
        required property color iconColor
        required property color textColor

        anchors.fill: parent
        anchors.leftMargin: 10
        anchors.rightMargin: 6
        spacing: 5
        FluentIcon {
            Layout.preferredWidth: 12
            Layout.fillHeight: true
            glyph: actionLabel.glyph
            size: 11
            color: actionLabel.iconColor
        }
        Text {
            Layout.fillWidth: true
            Layout.fillHeight: true
            verticalAlignment: Text.AlignVCenter
            elide: Text.ElideRight
            text: actionLabel.label
            font.pixelSize: 10
            font.bold: true
            color: actionLabel.textColor
        }
    }

    Timer {
        id: focusTimer
        interval: 45
        onTriggered: {
            if (launcherWin.open && launcherWin.active && !launcherWin.openedFromHover) {
                searchInput.forceActiveFocus()
            }
        }
    }

    Timer {
        id: justOpenedTimer
        interval: 260
        onTriggered: launcherWin.justOpened = false
    }

    Timer {
        id: searchDebounceTimer
        interval: 180
        onTriggered: Core.searchApps(launcherWin.fileSearchMode ? "/ " + searchInput.text : searchInput.text)
    }

    Timer {
        id: hoverAutoCloseTimer
        interval: 320
        onTriggered: {
            if (launcherWin.hoverAutoCloseEnabled && launcherWin.open
                    && !launcherWin.takeoverPinned && !launcherWin.barTriggerHovered && !launcherHover.hovered) {
                launcherWin.closeLauncher()
            }
        }
    }

    function handleActivationLost() {
        if (!open || (justOpened && !takeoverPinned)) return
        if (takeoverPinned) closeLauncher()
        else if (hoverAutoCloseEnabled) updateHoverAutoClose()
        else closeLauncher()
    }

    onActiveChanged: {
        if (active) openedFromHover = false
        else handleActivationLost()
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(launcherWin, false, false)
        WinSurface.registerShellLayer(launcherWin, screenName, "launcher")
        syncPosition()
        componentReady = true
    }

    Connections {
        target: Core
        function onToggleLauncherRequested() {
            launcherWin.toggle()
        }
        function onLauncherResultsChanged() {
            launcherWin.contextApp = null
            launcherWin.selectedIndex = 0
            resultsList.positionViewAtBeginning()
        }
        function onLayoutConfigChanged() {
            launcherWin.syncPosition()
            launcherWin.updateHoverAutoClose()
        }
    }

    HoverHandler {
        id: launcherHover
        parent: launcherWin.contentItem
        onHoveredChanged: launcherWin.updateHoverAutoClose()

        // Only pointer motion should select a row when the list reappears after a jump.
        readonly property point pointerPosition: point.scenePosition
        onPointerPositionChanged: {
            if (!launcherWin.open || !resultsList.visible) return
            const p = resultsList.mapFromItem(null, pointerPosition)
            if (!resultsList.contains(p)) return
            const row = resultsList.indexAt(p.x + resultsList.contentX, p.y + resultsList.contentY)
            if (row >= 0) launcherWin.selectedIndex = row
        }
    }

    // The first click activates a hover-opened HWND without grabbing child input.
    TapHandler {
        parent: launcherWin.contentItem
        enabled: launcherWin.open
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPressedChanged: {
            if (pressed && launcherWin.openedFromHover) {
                launcherWin.openedFromHover = false
                WinSurface.configureShellWindow(launcherWin, false, false)
                WinSurface.focusShellWindow(launcherWin)
            }
        }
    }

    RoundedSurface {
        id: clipBox
        objectName: "surfaceBackground"
        textureBounds: Qt.size(launcherWin.panelRect.width, launcherWin.panelRect.height)
        x: launcherWin.visualX - launcherWin.panelRect.x
        y: launcherWin.visualY - launcherWin.panelRect.y
        width: launcherWin.visualWidth
        height: Math.max(0, launcherWin.visualHeight)
        color: "transparent"
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        fillOrigin: Qt.point(launcherWin.visualX, launcherWin.visualY)
        fillOccluders: launcherWin.backgroundOccluders
        cornerRadii: launcherWin.surfaceRadii

        Item {
            x: launcherWin.panelRect.x - launcherWin.visualX
            y: launcherWin.panelRect.y - launcherWin.visualY
            width: launcherWin.panelRect.width
            height: launcherWin.panelRect.height
            opacity: Math.min(1.0, launcherWin.reveal * 1.25)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 12

                // Search Bar Pill
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 44
                    radius: 14
                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 14
                        anchors.rightMargin: 12
                        spacing: 10

                        FluentIcon {
                            glyph: "\uE721"
                            size: 15
                            color: Theme.accent
                        }

                        StyledRect {
                            visible: launcherWin.fileSearchMode
                            Layout.preferredWidth: 58
                            Layout.preferredHeight: 24
                            radius: 7
                            color: Theme.accent
                            Text {
                                anchors.centerIn: parent
                                text: "/ Files"
                                font.pixelSize: 10
                                font.bold: true
                                color: Theme.textOnAccent
                            }
                        }

                        TextInput {
                            id: searchInput
                            objectName: "launcherSearch"
                            Layout.fillWidth: true
                            color: Theme.textPrimary
                            selectionColor: Theme.accent
                            selectedTextColor: Theme.textOnAccent
                            font.pixelSize: 14
                            clip: true

                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                width: parent.width
                                elide: Text.ElideRight
                                text: launcherWin.fileSearchMode
                                      ? "Search files..."
                                      : (Core.everythingAvailable
                                         ? "Search apps, math, or / files..."
                                         : "Search apps or type math...")
                                color: Theme.textSecondary
                                opacity: 0.65
                                font.pixelSize: 13
                                visible: searchInput.text.length === 0
                            }

                            // openLauncher already requests the full list after clearing the input.
                            onTextChanged: launcherWin.letterPickerOpen = false
                            onTextEdited: {
                                if (!launcherWin.fileSearchMode && text.startsWith("/ ")) {
                                    launcherWin.fileSearchMode = true
                                    text = text.substring(2)
                                    cursorPosition = text.length
                                } else if (launcherWin.fileSearchMode && text.length === 0) {
                                    launcherWin.fileSearchMode = false
                                }
                                searchDebounceTimer.restart()
                            }

                            Keys.onEscapePressed: {
                                if (launcherWin.letterPickerOpen) launcherWin.letterPickerOpen = false
                                else launcherWin.closeLauncher()
                            }
                            Keys.onPressed: function(event) {
                                if (event.key === Qt.Key_Backspace && launcherWin.fileSearchMode && text.length === 0) {
                                    launcherWin.fileSearchMode = false
                                    searchDebounceTimer.restart()
                                    event.accepted = true
                                }
                            }
                            Keys.onReturnPressed: launcherWin.launchSelected()
                            Keys.onEnterPressed: launcherWin.launchSelected()
                            Keys.onDownPressed: launcherWin.moveSelection(1)
                            Keys.onUpPressed: launcherWin.moveSelection(-1)
                        }

                        Text {
                            visible: launcherWin.allApps
                            text: "All apps (" + resultsList.count + ")"
                            font.pixelSize: 11
                            color: Theme.textSecondary
                        }

                        RowLayout {
                            visible: launcherWin.allApps
                            spacing: 4

                            NavigationButton {
                                objectName: "launcherPageUp"
                                label: "\u2191"
                                Accessible.name: "Page up"
                                enabled: !launcherWin.letterPickerOpen && !resultsList.atYBeginning
                                onClicked: launcherWin.pageApps(-1)
                            }
                            NavigationButton {
                                objectName: "launcherPageDown"
                                label: "\u2193"
                                Accessible.name: "Page down"
                                enabled: !launcherWin.letterPickerOpen && !resultsList.atYEnd
                                onClicked: launcherWin.pageApps(1)
                            }
                            NavigationButton {
                                objectName: "launcherAZ"
                                label: "A-Z"
                                implicitWidth: 40
                                highlighted: launcherWin.letterPickerOpen
                                enabled: resultsList.count > 0 || highlighted
                                onClicked: {
                                    launcherWin.contextApp = null
                                    launcherWin.letterPickerOpen = !launcherWin.letterPickerOpen
                                    searchInput.forceActiveFocus()
                                }
                            }
                        }

                        Text {
                            text: "ESC"
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textSecondary
                            opacity: 0.7
                        }
                    }
                }

                RowLayout {
                    visible: !launcherWin.fileSearchMode
                    Layout.fillWidth: true
                    spacing: 10

                    NavigationButton {
                        id: refreshButton
                        objectName: "launcherRefreshApps"
                        implicitWidth: 104
                        label: Core.appIndexRefreshing ? "Refreshing…" : "Refresh apps"
                        enabled: Core.connected && !Core.appIndexRefreshing
                        activeFocusOnTab: true
                        border.width: activeFocus ? 1 : 0
                        border.color: Theme.accent
                        Accessible.description: "Reload installed apps for Launcher and Launchpad Quick Pick."
                        Controls.ToolTip.visible: refreshHover.hovered || activeFocus
                        Controls.ToolTip.text: Accessible.description
                        Controls.ToolTip.delay: 500
                        HoverHandler { id: refreshHover }
                        Keys.onReturnPressed: if (enabled) clicked()
                        Keys.onEnterPressed: if (enabled) clicked()
                        Keys.onSpacePressed: if (enabled) clicked()
                        Keys.onEscapePressed: launcherWin.closeLauncher()
                        onClicked: {
                            searchDebounceTimer.stop()
                            Core.searchApps(searchInput.text)
                            Core.refreshApps()
                        }
                    }

                    Text {
                        objectName: "launcherRefreshStatus"
                        Layout.fillWidth: true
                        text: Core.appIndexError || (Core.appIndexRefreshing
                              ? "Updating installed apps…" : "Also updates Launchpad Quick Pick")
                        textFormat: Text.PlainText
                        color: Core.appIndexError ? Theme.error : Theme.textSecondary
                        font.pixelSize: 10
                        wrapMode: Text.Wrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                }

                // Results List
                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: launcherWin.fileSearchMode ? 8 : 0

                    ListView {
                        id: resultsList
                        objectName: "launcherResults"
                        readonly property int rowHeight: 42
                        visible: !launcherWin.letterPickerOpen
                        Layout.fillWidth: !launcherWin.fileSearchMode
                        Layout.fillHeight: true
                        Layout.preferredWidth: launcherWin.fileSearchMode ? parent.width * 0.59 : -1
                        clip: true
                        spacing: 4
                        model: Core.launcherResults
                        currentIndex: launcherWin.selectedIndex

                        delegate: StyledRect {
                            required property var modelData
                            required property int index

                            width: resultsList.width
                            height: resultsList.rowHeight
                            radius: 10
                            color: index === launcherWin.selectedIndex
                                   ? Theme.accent
                                   : (rowArea.containsMouse
                                      ? Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.85)
                                      : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.55))

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 12
                                spacing: 10

                                // Real Native Windows App Icon via `image://appicon/` with graceful FluentIcon fallback
                                Item {
                                    Layout.preferredWidth: 28
                                    Layout.preferredHeight: 28

                                    Image {
                                        id: nativeIcon
                                        anchors.centerIn: parent
                                        width: 24
                                        height: 24
                                        smooth: true
                                        asynchronous: true
                                        fillMode: Image.PreserveAspectFit
                                        source: (!modelData.is_calc && modelData.path && modelData.path.length > 0)
                                                ? ("image://appicon/" + encodeURIComponent(modelData.path))
                                                : ""
                                        visible: status === Image.Ready
                                    }

                                    FluentIcon {
                                        anchors.centerIn: parent
                                        visible: nativeIcon.status !== Image.Ready
                                        glyph: modelData.is_calc ? "\uE8EF" : "\uE71D"
                                        size: 14
                                        color: index === launcherWin.selectedIndex ? Theme.textOnAccent : Theme.accentSecondary
                                    }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    spacing: 0
                                    Text {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        textFormat: Text.PlainText
                                        font.pixelSize: 13
                                        font.bold: index === launcherWin.selectedIndex || modelData.is_calc
                                        color: index === launcherWin.selectedIndex ? Theme.textOnAccent : Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                    Text {
                                        visible: launcherWin.fileSearchMode
                                        Layout.fillWidth: true
                                        text: (modelData.is_file && modelData.file_size !== undefined && modelData.file_size !== null
                                               ? launcherWin.formatFileSize(modelData.file_size) + " · " : "") + (modelData.path || "")
                                        textFormat: Text.PlainText
                                        font.pixelSize: 9
                                        color: index === launcherWin.selectedIndex
                                               ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.76)
                                               : Theme.textSecondary
                                        elide: Text.ElideMiddle
                                    }
                                }

                                Text {
                                    visible: !launcherWin.fileSearchMode
                                    Layout.maximumWidth: resultsList.width * 0.4
                                    text: modelData.category
                                    elide: Text.ElideRight
                                    font.pixelSize: 11
                                    color: index === launcherWin.selectedIndex ? Theme.textOnAccent : Theme.textSecondary
                                    opacity: 0.85
                                }
                            }

                            MouseArea {
                                id: rowArea
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.LeftButton | Qt.RightButton
                                cursorShape: Qt.PointingHandCursor
                                onClicked: function(mouse) {
                                    launcherWin.selectedIndex = index
                                    if (mouse.button === Qt.RightButton) {
                                        if (!modelData.is_calc) {
                                            launcherWin.contextApp = modelData
                                        }
                                    } else {
                                        launcherWin.contextApp = null
                                        launcherWin.launchSelected()
                                    }
                                }
                            }
                        }
                    }

                    StyledRect {
                        visible: launcherWin.fileSearchMode
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: 12
                        color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.22)

                        ColumnLayout {
                            anchors.fill: parent
                            anchors.margins: 12
                            spacing: 8

                            Item {
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                                Image {
                                    id: detailIcon
                                    anchors.centerIn: parent
                                    width: 60
                                    height: 60
                                    asynchronous: true
                                    fillMode: Image.PreserveAspectFit
                                    source: selectedEntry && selectedEntry.path
                                            ? "image://appicon/" + encodeURIComponent(selectedEntry.path) : ""
                                    visible: status === Image.Ready
                                }
                                FluentIcon {
                                    anchors.centerIn: parent
                                    glyph: selectedEntry && selectedEntry.category === "Folder" ? "\uE8B7" : "\uE8A5"
                                    size: 54
                                    color: Theme.accent
                                    visible: selectedEntry && detailIcon.status !== Image.Ready
                                }
                            }

                            Rectangle { Layout.fillWidth: true; height: 1; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25) }

                            Text {
                                Layout.fillWidth: true
                                text: selectedEntry ? selectedEntry.name : "Select a result"
                                textFormat: Text.PlainText
                                font.pixelSize: 12
                                font.bold: true
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            Text {
                                Layout.fillWidth: true
                                text: selectedEntry ? selectedEntry.path : ""
                                textFormat: Text.PlainText
                                font.pixelSize: 10
                                color: Theme.textSecondary
                                wrapMode: Text.WrapAnywhere
                                maximumLineCount: 2
                                elide: Text.ElideMiddle
                            }
                            RowLayout {
                                visible: !!selectedEntry
                                Layout.fillWidth: true
                                Text { text: "Created"; font.pixelSize: 10; color: Theme.textSecondary }
                                Text { Layout.fillWidth: true; text: selectedEntry && selectedEntry.created ? selectedEntry.created : "Unavailable"; horizontalAlignment: Text.AlignRight; font.pixelSize: 10; color: Theme.textPrimary }
                            }
                            RowLayout {
                                visible: !!selectedEntry
                                Layout.fillWidth: true
                                Text { text: "Last Modified"; font.pixelSize: 10; color: Theme.textSecondary }
                                Text { Layout.fillWidth: true; text: selectedEntry && selectedEntry.modified ? selectedEntry.modified : "Unavailable"; horizontalAlignment: Text.AlignRight; font.pixelSize: 10; color: Theme.textPrimary }
                            }
                            RowLayout {
                                visible: selectedEntry && selectedEntry.is_file
                                Layout.fillWidth: true
                                Text { text: "File Size"; font.pixelSize: 10; color: Theme.textSecondary }
                                Text {
                                    Layout.fillWidth: true
                                    text: selectedEntry && selectedEntry.file_size !== undefined && selectedEntry.file_size !== null
                                          ? launcherWin.formatFileSize(selectedEntry.file_size) : "Unavailable"
                                    horizontalAlignment: Text.AlignRight
                                    font.pixelSize: 10
                                    color: Theme.textPrimary
                                }
                            }
                        }
                    }
                }

                GridLayout {
                    id: letterPicker
                    visible: launcherWin.letterPickerOpen
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    columns: 7
                    rowSpacing: 6
                    columnSpacing: 6

                    readonly property var firstByLetter: {
                        const first = {}
                        if (!visible) return first
                        const apps = Core.launcherResults
                        for (let i = 0; i < apps.length; ++i) {
                            if (apps[i].is_calc) continue
                            const initial = apps[i].name.trim().charAt(0)
                            const key = /^[A-Za-z]$/.test(initial) ? initial.toUpperCase() : "#"
                            if (first[key] === undefined) first[key] = i
                        }
                        return first
                    }

                    Repeater {
                        model: launcherWin.letterPickerOpen ? "ABCDEFGHIJKLMNOPQRSTUVWXYZ#".split("") : []
                        NavigationButton {
                            required property string modelData
                            readonly property var targetIndex: letterPicker.firstByLetter[modelData]
                            objectName: "launcherLetter" + modelData
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            label: modelData
                            enabled: targetIndex !== undefined
                            onClicked: launcherWin.showApp(targetIndex)
                        }
                    }
                }

                // Inline Right-Click Context Action Bar
                StyledRect {
                    visible: launcherWin.contextApp !== null
                    Layout.fillWidth: true
                    Layout.preferredHeight: 68
                    radius: 10
                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.94)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.6)

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 8
                        anchors.topMargin: 7
                        anchors.bottomMargin: 7
                        spacing: 5

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 20
                            spacing: 6

                            Text {
                                Layout.fillWidth: true
                                text: launcherWin.contextApp ? launcherWin.contextApp.name : ""
                                font.pixelSize: 11
                                font.bold: true
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }

                            StyledRect {
                                Layout.preferredWidth: 24
                                Layout.preferredHeight: 24
                                radius: 6
                                color: "transparent"
                                FluentIcon { anchors.centerIn: parent; glyph: "\uE711"; size: 9; color: Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: launcherWin.contextApp = null }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 28
                            spacing: 6

                            StyledRect {
                                visible: launcherWin.contextApp && !launcherWin.contextApp.is_file
                                Layout.preferredWidth: 104
                                Layout.preferredHeight: 28
                                radius: 7
                                color: adminMa.containsMouse ? Theme.warning : Theme.surfaceContainer
                                ContextLabel {
                                    glyph: "\uEA18"
                                    label: "Run as Admin"
                                    iconColor: adminMa.containsMouse ? Theme.background : Theme.warning
                                    textColor: adminMa.containsMouse ? Theme.background : Theme.textPrimary
                                }
                                MouseArea {
                                    id: adminMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (launcherWin.contextApp) {
                                            Core.launchAppAdmin(launcherWin.contextApp.path)
                                            launcherWin.closeLauncher()
                                        }
                                    }
                                }
                            }

                            StyledRect {
                                visible: launcherWin.contextApp && !launcherWin.contextApp.is_file
                                Layout.preferredWidth: 120
                                Layout.preferredHeight: 28
                                radius: 7
                                color: locMa.containsMouse ? Theme.accent : Theme.surfaceContainer
                                ContextLabel {
                                    glyph: "\uE8B7"
                                    label: "Open Location"
                                    iconColor: locMa.containsMouse ? Theme.textOnAccent : Theme.accent
                                    textColor: locMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: locMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (launcherWin.contextApp) {
                                            Core.openFileLocation(launcherWin.contextApp.path)
                                            launcherWin.closeLauncher()
                                        }
                                    }
                                }
                            }

                            StyledRect {
                                visible: launcherWin.contextApp && (launcherWin.contextApp.is_file || launcherWin.contextApp.category === "Folder")
                                Layout.preferredWidth: 132
                                Layout.preferredHeight: 28
                                radius: 7
                                color: revealFileMa.containsMouse ? Theme.accent : Theme.surfaceContainer
                                ContextLabel {
                                    glyph: "\uE8B7"
                                    label: "Reveal in Explorer"
                                    iconColor: revealFileMa.containsMouse ? Theme.textOnAccent : Theme.accent
                                    textColor: revealFileMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: revealFileMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (launcherWin.contextApp) {
                                            Core.openFileLocation(launcherWin.contextApp.path)
                                            launcherWin.closeLauncher()
                                        }
                                    }
                                }
                            }

                            StyledRect {
                                visible: launcherWin.contextApp && (launcherWin.contextApp.is_file || launcherWin.contextApp.category === "Folder")
                                Layout.preferredWidth: 90
                                Layout.preferredHeight: 28
                                radius: 7
                                color: copyPathMa.containsMouse ? Theme.accent : Theme.surfaceContainer
                                ContextLabel {
                                    glyph: "\uE8C8"
                                    label: "Copy Path"
                                    iconColor: copyPathMa.containsMouse ? Theme.textOnAccent : Theme.accent
                                    textColor: copyPathMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: copyPathMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (launcherWin.contextApp) {
                                            Core.copyFilePath(launcherWin.contextApp.path)
                                            launcherWin.contextApp = null
                                        }
                                    }
                                }
                            }

                            StyledRect {
                                visible: launcherWin.contextApp && launcherWin.contextApp.is_file
                                Layout.preferredWidth: 86
                                Layout.preferredHeight: 28
                                radius: 7
                                color: copyFileMa.containsMouse ? Theme.accent : Theme.surfaceContainer
                                ContextLabel {
                                    glyph: "\uE8C8"
                                    label: "Copy File"
                                    iconColor: copyFileMa.containsMouse ? Theme.textOnAccent : Theme.accent
                                    textColor: copyFileMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: copyFileMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (launcherWin.contextApp) {
                                            Core.copyFile(launcherWin.contextApp.path)
                                            launcherWin.contextApp = null
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
