import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Dedicated Resizable Celestia-X1 Shell Settings Window:
// - Uses the Dashboard Personalization dark sidebar layout
// - 100% Segoe Fluent Icons (ZERO emoji!), Minimize / Maximize / Close titlebar controls
// - Full 8-edge native window resizing (`startSystemResize`) + draggable titlebar (`startSystemMove`)
// - Lazy body and delayed release of the hidden window's render resources
Window {
    id: settingsWin
    objectName: "celestiaShellSettings"

    required property var targetScreen
    property int activeTab: 1 // Default to "Bar & Frame" (with Live Mini-Monitor Preview!)

    readonly property var navItems: [
        { tab: 1, title: "Bar & Frame",     sub: "Edge position, styles, sizing & live preview", glyph: "\uE740" },
        { tab: 8, title: "Bar Layout",      sub: "Organize, move & toggle widgets on the bar",   glyph: "\uE8FD" },
        { tab: 9, title: "Popups & Drawers", sub: "Notifications, launchers & scrolling", glyph: "\uEA8F" },
        { tab: 0, title: "Desktop & Clock", sub: "Startup, gaming mode, widgets & clock styles", glyph: "\uE7F4" },
        { tab: 2, title: "System Tray",     sub: "Pin, reorder & manage notification icons",     glyph: "\uE9D5" },
        { tab: 3, title: "Lyrics",          sub: "Karaoke style, caching, sources & fonts",      glyph: "\uEC4F" },
        { tab: 4, title: "Crypto",          sub: "Watchlist coins & currency display",           glyph: "\uE9D2" },
        { tab: 5, title: "Visualizer",      sub: "Audio bars, waveform, colors & smoothing",     glyph: "\uE995" },
        { tab: 6, title: "Hotkeys",         sub: "Global shortcuts & Win-key takeover",          glyph: "\uE765" },
        { tab: 7, title: "Wallpaper",       sub: "Folder gallery, transitions & auto-rotate",    glyph: "\uEB9F" },
        { tab: 10, title: "Settings Text",  sub: "Fonts and sizes for this window only",          glyph: "\uE8D2" },
        { tab: 11, title: "Cheat sheet",    sub: "Shell shortcuts and keyboard navigation",      glyph: "\uE765" },
        { tab: 12, title: "Internet Usage", sub: "Connection, usage history and live traffic",   glyph: "\uE774" }
    ]

    readonly property var currentNav: {
        for (let i = 0; i < navItems.length; i++) {
            if (navItems[i].tab === activeTab) return navItems[i]
        }
        return navItems[0]
    }

    readonly property bool isMax: visibility === Window.Maximized
    property rect normalGeometry: Qt.rect(0, 0, width, height)
    property real titleDragStartX: 0
    property real titleDragStartY: 0
    property bool titleDragWasMaximized: false
    property bool titleDragStarted: false

    screen: targetScreen
    title: "Celestia-X1 Settings"
    visible: false
    color: "transparent"
    flags: Qt.Window | Qt.FramelessWindowHint

    width: 960
    height: 730
    minimumWidth: 740
    minimumHeight: 520

    function openWindow(tabIndex) {
        releaseTimer.stop()
        if (tabIndex !== undefined && tabIndex >= 0) {
            activeTab = tabIndex
        }
        if (!visible) {
            const sx = targetScreen ? targetScreen.virtualX : 0
            const sw = targetScreen ? targetScreen.width : Screen.width
            const m = WinSurface.monitorMetrics(settingsWin, targetScreen ? targetScreen.name : "", false)
            height = Math.max(minimumHeight, Math.min(height, Math.floor(m.workHeight) - 16))
            x = sx + Math.round((sw - width) * 0.5)
            y = m.y + m.workY + Math.max(0, Math.round((m.workHeight - height) * 0.5))
            visible = true
        }
        if (visibility === Window.Minimized) {
            showNormal()
        }
        raise()
        requestActivate()
    }

    function closeWindow() {
        visible = false
        releaseTimer.restart()
    }

    function rememberNormalGeometry() {
        if (visible && visibility === Window.Windowed)
            normalGeometry = Qt.rect(x, y, width, height)
    }

    function toggleMaximized() {
        if (isMax) {
            const restore = normalGeometry
            showNormal()
            x = restore.x
            y = restore.y
            width = restore.width
            height = restore.height
        } else {
            rememberNormalGeometry()
            showMaximized()
        }
    }

    function moveTitleBar(mouse) {
        if (!titleBarDrag.pressed || titleDragStarted
                || (Math.abs(mouse.x - titleDragStartX) < 5 && Math.abs(mouse.y - titleDragStartY) < 5))
            return

        titleDragStarted = true
        if (!titleDragWasMaximized) {
            startSystemMove()
            return
        }

        const restore = normalGeometry
        const cursor = titleBarDrag.mapToGlobal(Qt.point(mouse.x, mouse.y))
        const horizontalAnchor = titleDragStartX / Math.max(1, width)
        const verticalAnchor = titleDragStartY
        showNormal()
        width = restore.width
        height = restore.height
        x = Math.round(cursor.x - restore.width * horizontalAnchor)
        y = Math.round(cursor.y - verticalAnchor)
        Qt.callLater(function() { settingsWin.startSystemMove() })
    }

    onClosing: function(event) {
        event.accepted = false
        closeWindow()
    }
    onVisibleChanged: {
        if (!visible) {
            releaseTimer.restart()
        } else {
            releaseTimer.stop()
            Qt.callLater(function() { WinSurface.configureAppWindow(settingsWin) })
        }
    }
    onXChanged: rememberNormalGeometry()
    onYChanged: rememberNormalGeometry()
    onWidthChanged: rememberNormalGeometry()
    onHeightChanged: rememberNormalGeometry()

    Component.onCompleted: {
        WinSurface.configureAppWindow(settingsWin)
    }

    Timer {
        id: releaseTimer
        interval: 1500
        repeat: false
        onTriggered: {
            if (!settingsWin.visible) {
                WinSurface.releaseWindowResources(settingsWin)
            }
        }
    }

    // Main Rounded Window Shell
    Rectangle {
        id: winFrame
        anchors.fill: parent
        radius: settingsWin.isMax ? 0 : 16
        color: Theme.surface
        border.width: settingsWin.isMax ? 0 : 1
        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.45)
        clip: true
        layer.enabled: !settingsWin.isMax
        layer.smooth: true
        layer.effect: ShaderEffect {
            property variant source
            property vector2d size: Qt.vector2d(winFrame.width, winFrame.height)
            property real radius: winFrame.radius
            fragmentShader: "qrc:/CelestiaUI/shaders/rounded_image.frag.qsb"
        }

        Keys.onEscapePressed: settingsWin.closeWindow()

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // =========================================================
            // CUSTOM DRAGGABLE TITLEBAR (Gear Badge + Min / Max / Close)
            // =========================================================
            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.max(58, titleText.implicitHeight + 10)
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.55)

                // Drag window + double-click to maximize/restore
                MouseArea {
                    id: titleBarDrag
                    anchors.fill: parent
                    onPressed: function(mouse) {
                        settingsWin.titleDragStartX = mouse.x
                        settingsWin.titleDragStartY = mouse.y
                        settingsWin.titleDragWasMaximized = settingsWin.isMax
                        settingsWin.titleDragStarted = false
                    }
                    onPositionChanged: function(mouse) { settingsWin.moveTitleBar(mouse) }
                    onReleased: settingsWin.titleDragStarted = false
                    onDoubleClicked: {
                        settingsWin.titleDragStarted = false
                        settingsWin.toggleMaximized()
                    }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 16
                    anchors.rightMargin: 14
                    spacing: 12

                    // Accent Rounded Gear Badge
                    Rectangle {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 34
                        radius: 10
                        color: Theme.accent
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE713"
                            size: 16
                            color: Theme.textOnAccent
                        }
                    }

                    Column {
                        id: titleText
                        Layout.fillWidth: true
                        spacing: 1
                        SettingsText {
                            text: "Settings"
                            level: SettingsText.Header
                            font.bold: true
                            color: Theme.textPrimary
                        }
                        SettingsText {
                            text: "Celestia-X1 Shell Personalization"
                            color: Theme.textSecondary
                        }
                    }

                    // Minimize Button
                    StyledRect {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 30
                        radius: 8
                        color: minMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.45)
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE921"; size: 10; color: Theme.textPrimary }
                        MouseArea {
                            id: minMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: settingsWin.showMinimized()
                        }
                    }

                    // Maximize / Restore Button
                    StyledRect {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 30
                        radius: 8
                        color: maxMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.45)
                        FluentIcon { anchors.centerIn: parent; glyph: settingsWin.isMax ? "\uE923" : "\uE922"; size: 10; color: Theme.textPrimary }
                        MouseArea {
                            id: maxMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: settingsWin.toggleMaximized()
                        }
                    }

                    // Close Button
                    StyledRect {
                        Layout.preferredWidth: 34
                        Layout.preferredHeight: 30
                        radius: 8
                        color: clsMa.containsMouse ? Theme.error : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.45)
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE8BB"; size: 10; color: clsMa.containsMouse ? Theme.background : Theme.textPrimary }
                        MouseArea {
                            id: clsMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: settingsWin.closeWindow()
                        }
                    }
                }

                // Bottom separator line
                Rectangle {
                    anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom
                    height: 1
                    color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)
                }
            }

            // =========================================================
            // BODY: LEFT PREFERENCES SIDEBAR + RIGHT CONTENT AREA
            // =========================================================
            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 0

                // LEFT SIDEBAR
                Rectangle {
                    Layout.preferredWidth: 224
                    Layout.fillHeight: true
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.36)

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        anchors.topMargin: 16
                        anchors.bottomMargin: 14
                        spacing: 4

                        SettingsText {
                            id: preferencesHeading
                            Layout.leftMargin: 10
                            Layout.bottomMargin: 6
                            text: "PREFERENCES"
                            level: SettingsText.Subheader
                            font.bold: true
                            font.letterSpacing: 1.1
                            color: Theme.textSecondary
                        }

                        Repeater {
                            model: settingsWin.navItems
                            delegate: StyledRect {
                                id: navButton
                                required property var modelData
                                Layout.fillWidth: true
                                Layout.preferredHeight: Math.min(38, Math.floor((parent.height - preferencesHeading.implicitHeight - 6
                                    - (sidebarFooter.visible ? sidebarFooter.implicitHeight : 0)
                                    - parent.spacing * (settingsWin.navItems.length + 2)) / settingsWin.navItems.length))
                                radius: 10
                                readonly property bool active: settingsWin.activeTab === modelData.tab
                                color: active
                                       ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                       : (navMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                                border.width: activeFocus ? 2 : active ? 1 : 0
                                border.color: activeFocus ? Theme.accent : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)
                                activeFocusOnTab: true
                                Accessible.role: Accessible.PageTab
                                Accessible.name: modelData.title
                                Accessible.selected: active
                                Accessible.onPressAction: settingsWin.activeTab = modelData.tab
                                Keys.onReturnPressed: settingsWin.activeTab = modelData.tab
                                Keys.onSpacePressed: settingsWin.activeTab = modelData.tab

                                RowLayout {
                                    anchors.fill: parent
                                    anchors.leftMargin: 12
                                    anchors.rightMargin: 10
                                    spacing: 10

                                    FluentIcon {
                                        glyph: modelData.glyph
                                        size: 14
                                        color: active ? Theme.accent : Theme.textSecondary
                                    }

                                    SettingsText {
                                        Layout.fillWidth: true
                                        text: modelData.title
                                        font.bold: active
                                        color: active ? Theme.textPrimary : Theme.textSecondary
                                        elide: Text.ElideRight
                                    }
                                }

                                MouseArea {
                                    id: navMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        navButton.forceActiveFocus(Qt.MouseFocusReason)
                                        settingsWin.activeTab = modelData.tab
                                    }
                                }
                            }
                        }

                        Item { Layout.fillHeight: true }

                        // Sidebar Footer
                        Column {
                            id: sidebarFooter
                            objectName: "settingsSidebarFooter"
                            visible: parent.height >= 520
                            Layout.leftMargin: 10
                            spacing: 2
                            SettingsText { text: "Celestia-X1"; font.bold: true; color: Theme.textSecondary }
                            SettingsText { text: "Native Windows 11 Shell"; color: Theme.textSecondary; opacity: 0.72 }
                        }
                    }

                    // Right divider border
                    Rectangle {
                        anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.right: parent.right
                        width: 1
                        color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.26)
                    }
                }

                // RIGHT CONTENT PANEL
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.margins: 22
                    spacing: 14

                    // Section Header Banner
                    RowLayout {
                        visible: settingsWin.activeTab !== 12
                        Layout.fillWidth: true
                        Layout.fillHeight: false
                        spacing: 12

                        Rectangle {
                            Layout.preferredWidth: 38
                            Layout.preferredHeight: 38
                            radius: 10
                            color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.16)
                            border.width: 1
                            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.32)

                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: settingsWin.currentNav.glyph
                                size: 17
                                color: Theme.accent
                            }
                        }

                        Column {
                            Layout.fillWidth: true
                            spacing: 2
                            SettingsText {
                                text: settingsWin.currentNav.title
                                level: SettingsText.Header
                                font.bold: true
                                color: Theme.textPrimary
                            }
                            SettingsText {
                                text: settingsWin.currentNav.sub
                                width: parent.width
                                wrapMode: Text.WordWrap
                                color: Theme.textSecondary
                            }
                        }
                    }

                    // Lazy-loaded unified SettingsView (freed automatically when window closes!)
                    Loader {
                        id: settingsBodyLoader
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        active: settingsWin.visible
                        sourceComponent: SettingsView {
                            embeddedInWindow: true
                            currentTab: settingsWin.activeTab
                        }
                    }
                }
            }
        }

        // =========================================================
        // 8-EDGE NATIVE RESIZE HANDLES (when not maximized)
        // =========================================================
        readonly property int edgeHit: 6

        MouseArea {
            visible: !settingsWin.isMax
            anchors.left: parent.left; anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.topMargin: 8; anchors.bottomMargin: 8
            width: winFrame.edgeHit; cursorShape: Qt.SizeHorCursor
            onPressed: settingsWin.startSystemResize(Qt.LeftEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.right: parent.right; anchors.top: parent.top; anchors.bottom: parent.bottom; anchors.topMargin: 8; anchors.bottomMargin: 8
            width: winFrame.edgeHit; cursorShape: Qt.SizeHorCursor
            onPressed: settingsWin.startSystemResize(Qt.RightEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.top: parent.top; anchors.left: parent.left; anchors.right: parent.right; anchors.leftMargin: 8; anchors.rightMargin: 8
            height: winFrame.edgeHit; cursorShape: Qt.SizeVerCursor
            onPressed: settingsWin.startSystemResize(Qt.TopEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.bottom: parent.bottom; anchors.left: parent.left; anchors.right: parent.right; anchors.leftMargin: 8; anchors.rightMargin: 8
            height: winFrame.edgeHit; cursorShape: Qt.SizeVerCursor
            onPressed: settingsWin.startSystemResize(Qt.BottomEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.left: parent.left; anchors.top: parent.top; width: 10; height: 10; cursorShape: Qt.SizeFDiagCursor
            onPressed: settingsWin.startSystemResize(Qt.TopEdge | Qt.LeftEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.right: parent.right; anchors.top: parent.top; width: 10; height: 10; cursorShape: Qt.SizeBDiagCursor
            onPressed: settingsWin.startSystemResize(Qt.TopEdge | Qt.RightEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.left: parent.left; anchors.bottom: parent.bottom; width: 10; height: 10; cursorShape: Qt.SizeBDiagCursor
            onPressed: settingsWin.startSystemResize(Qt.BottomEdge | Qt.LeftEdge)
        }
        MouseArea {
            visible: !settingsWin.isMax
            anchors.right: parent.right; anchors.bottom: parent.bottom; width: 10; height: 10; cursorShape: Qt.SizeFDiagCursor
            onPressed: settingsWin.startSystemResize(Qt.BottomEdge | Qt.RightEdge)
        }
    }
}
