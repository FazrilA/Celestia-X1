import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Unified Celestia-X1 Shell Settings View:
// - Tab 0 (Desktop): Lock/Unlock Desktop Widget Positions, end-4 Clock Style + Smooth Auto-Place Animation (Enable/Duration/Easing/Sensitivity), Desktop Widgets & SDK
// - Tab 1 (Bar UI) : Show / Hide ANY Bar & Top widget
// - Tab 2 (Tray)   : Native System Tray Pin/Unpin to Left Bar + Reorder Up/Down + Refresh
// - Tab 3 (Lyrics) : Cache & Manual `.lrc` Manager, Language Mode (Original/Romanized/Translation), Visual Style, Animation & Per-Script Custom Fonts + Live Preview!
// - Tab 4 (Crypto) : Add/Remove Crypto coins by name + IDR/USD toggle
// - Tab 9 (Popups & Drawers): Popup placement and launcher/drawer modes
Item {
    id: root

    property int currentTab: 0
    property bool embeddedInWindow: false

    component StepperGrid: GridLayout {
        id: grid
        Layout.alignment: Qt.AlignLeft | Qt.AlignVCenter
        Layout.fillWidth: false
        columnSpacing: 24
        rowSpacing: 6
        readonly property int gap: 5
        readonly property int buttonWidth: 28
        readonly property int controlsWidth: 2 * buttonWidth + 3 * gap

        // Measure natural sizes only, so switching columns cannot feed back into the breakpoint.
        function measure(start, stride) {
            let label = 0, value = 0
            for (let i = start; i < children.length; i += stride) {
                label = Math.max(label, children[i].labelWidth)
                value = Math.max(value, children[i].valueWidth)
            }
            return {label, value, width: label + value + controlsWidth}
        }
        readonly property var firstColumn: measure(0, 2)
        readonly property var secondColumn: measure(1, 2)
        readonly property var single: measure(0, 1)
        columns: children.length > 1 && parent.width >= firstColumn.width + secondColumn.width + columnSpacing ? 2 : 1
    }

    component NumberStepper: RowLayout {
        id: stepper
        required property string label
        required property string valueText
        required property string widestValue
        readonly property StepperGrid grid: parent
        readonly property var sizes: grid.columns === 1 ? grid.single
                                    : grid.children.indexOf(stepper) % 2 ? grid.secondColumn : grid.firstColumn
        readonly property int labelWidth: Math.ceil(caption.implicitWidth)
        readonly property int valueWidth: Math.ceil(Math.max(value.implicitWidth, sample.advanceWidth))
        signal decrease()
        signal increase()
        spacing: grid.gap
        Layout.fillWidth: false
        Layout.alignment: Qt.AlignLeft | Qt.AlignVCenter

        SettingsText {
            id: caption
            text: stepper.label + ":"
            color: Theme.textSecondary
            Layout.preferredWidth: Math.min(stepper.sizes.label,
                Math.max(1, stepper.grid.parent.width - stepper.grid.controlsWidth - stepper.sizes.value))
            Layout.fillHeight: true
            verticalAlignment: Text.AlignVCenter
            wrapMode: Text.Wrap
        }
        TextMetrics { id: sample; font: value.font; text: stepper.widestValue }
        SettingsText {
            id: value
            text: stepper.valueText
            font.features: ({ "tnum": 1 })
            color: Theme.textSecondary
            Layout.preferredWidth: stepper.sizes.value
            Layout.fillHeight: true
            horizontalAlignment: Text.AlignRight
            verticalAlignment: Text.AlignVCenter
        }
        Repeater {
            model: ["-", "+"]
            delegate: StyledRect {
                required property string modelData
                readonly property bool plus: modelData === "+"
                Layout.preferredWidth: stepper.grid.buttonWidth
                Layout.preferredHeight: 24
                radius: 6
                color: button.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                Accessible.name: (plus ? "Increase " : "Decrease ") + stepper.label + ": " + stepper.valueText
                Accessible.role: Accessible.Button
                Accessible.onPressAction: plus ? stepper.increase() : stepper.decrease()
                SettingsText {
                    anchors.centerIn: parent
                    text: parent.modelData
                    font.bold: true
                    color: button.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                }
                MouseArea {
                    id: button
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: parent.plus ? stepper.increase() : stepper.decrease()
                }
            }
        }
    }

    // Live Hover Preview overrides for the Mini-Monitor Preview in Bar & Frame tab
    property string previewBarPos: ""
    property string previewDrawerEdge: ""
    property string previewFrameStyle: ""
    property string previewClockStyle: ""
    property string previewWidgetStyle: ""

    function resolvePreviewDrawer(bEdge, dEdge) {
        if (dEdge && dEdge !== "auto" && dEdge !== bEdge) return dEdge
        if (bEdge === "left") return "right"
        if (bEdge === "right") return "left"
        if (bEdge === "top") return "bottom"
        return "top"
    }

    function applyBarAppearance(patch) {
        const pos = patch.position !== undefined ? patch.position : (Core.barPosition || "left")
        let dEdge = patch.drawer_edge !== undefined ? patch.drawer_edge : (Core.drawerEdge || "auto")
        if (dEdge === pos) dEdge = "auto"
        const w = patch.width !== undefined ? patch.width : (Core.barWidth || 52)
        const fs = patch.font_scale !== undefined ? patch.font_scale : (Core.barFontScale || 1.0)
        const is = patch.icon_scale !== undefined ? patch.icon_scale : (Core.barIconScale || 1.0)
        const cs = patch.clock_style !== undefined ? patch.clock_style : (Core.barClockStyle || "stacked")
        const ws = patch.widget_style !== undefined ? patch.widget_style : (Core.barWidgetStyle || "filled")
        Core.updateBarAppearance(pos, dEdge, w, fs, is, cs, ws)
    }

    readonly property var lyrCfg: Core.lyricsConfig || ({})
    property string manualLyricsPathDraft: ""
    readonly property var vizCfg: Core.visualizerConfig || ({})
    readonly property var hkCfg: Core.hotkeysConfig || ({})
    readonly property var globalShortcutItems: [
        { key: "launcher", action: "launcher", label: "App Launcher", def: "Alt+Space" },
        { key: "control_center", action: "controls", label: "Control Center", def: "Alt+A" },
        { key: "notifications", action: "notifs", label: "Notifications", def: "Alt+N" },
        { key: "tray", action: "tray", label: "System Tray", def: "Alt+B" },
        { key: "launchpad", action: "launchpad", label: "Launchpad", def: "Alt+L" },
        { key: "home_drawer", action: "home", label: "Home Drawer", def: "Alt+D" },
        { key: "move_window_to_1", action: "move_window_to_1", label: "Move active window to Desktop 1", def: "Win+Ctrl+1" },
        { key: "move_window_to_2", action: "move_window_to_2", label: "Move active window to Desktop 2", def: "Win+Ctrl+2" },
        { key: "move_window_to_3", action: "move_window_to_3", label: "Move active window to Desktop 3", def: "Win+Ctrl+3" },
        { key: "move_window_to_4", action: "move_window_to_4", label: "Move active window to Desktop 4", def: "Win+Ctrl+4" },
        { key: "move_window_to_5", action: "move_window_to_5", label: "Move active window to Desktop 5", def: "Win+Ctrl+5" },
        { key: "move_window_to_6", action: "move_window_to_6", label: "Move active window to Desktop 6", def: "Win+Ctrl+6" },
        { key: "move_window_to_7", action: "move_window_to_7", label: "Move active window to Desktop 7", def: "Win+Ctrl+7" },
        { key: "move_window_to_8", action: "move_window_to_8", label: "Move active window to Desktop 8", def: "Win+Ctrl+8" },
        { key: "move_window_to_9", action: "move_window_to_9", label: "Move active window to Desktop 9", def: "Win+Ctrl+9" }
    ]
    readonly property var wpCfg: Core.wallpaperConfig || ({})
    readonly property var presentationCfg: Core.presentationConfig || ({})
    readonly property bool fullFrame: (Core.frameStyle || "full") === "full"

    function presentationValue(key, fallback) {
        const value = presentationCfg[key]
        return value === undefined ? fallback : value
    }

    function patchPresentation(key, value) {
        let patch = {}
        patch[key] = value
        Core.updatePresentationConfig(patch)
    }

    function isVis(key) {
        const v = Core.widgetVisibility
        if (!v || v[key] === undefined) return true
        return !!v[key]
    }

    function barWidgetLabel(id) {
        switch (id) {
        case "x1": return "X1 Dashboard"
        case "search": return "App Search"
        case "launchpad": return "Launchpad"
        case "wallpaper": return "Wallpaper"
        case "workspaces": return "Workspaces"
        case "taskbar": return "Running Apps"
        case "clock": return "Bar Clock"
        case "weather": return "Weather"
        case "crypto": return "Crypto"
        case "disk": return "Disk Storage"
        case "traffic": return "Network Traffic"
        case "tray": return "System Tray"
        case "controls": return "Status Controls"
        case "notifications": return "Notifications"
        case "power": return "Power Menu"
        default: return id
        }
    }

    readonly property var orderedBarLayout: {
        const raw = (Core.barLayout && Core.barLayout.length > 0) ? Core.barLayout : []
        const secs = ["top", "center", "bottom"]
        let out = []
        for (let s = 0; s < secs.length; s++) {
            for (let i = 0; i < raw.length; i++) {
                if (raw[i].section === secs[s]) out.push(raw[i])
            }
        }
        return out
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

    function patchLyrics(patch) {
        let copy = Object.assign({
            cache_enabled: true,
            layer_mode: "always_on_top",
            language_mode: "original",
            click_through: false,
            hide_in_fullscreen: false,
            animation_style: "scroll",
            animation_duration_ms: 240,
            karaoke_enabled: true,
            karaoke_offset_ms: 0,
            karaoke_max_line_ms: 4000,
            pill_font_size: 14,
            font_size: 13,
            active_font_size: 16,
            font_weight: 600,
            line_spacing: 12,
            text_opacity: 0.72,
            normal_color: "",
            active_color: "",
            karaoke_color: "",
            alignment: "left",
            font_default: "Segoe UI",
            font_japanese: "Resource Han Rounded J",
            font_chinese: "Microsoft YaHei UI",
            font_korean: "Malgun Gothic",
            font_cyrillic: "Segoe UI"
        }, Core.lyricsConfig || {}, patch)
        Core.updateLyricsConfig(copy)
    }

    function patchVisualizer(patch) {
        let copy = Object.assign({
            style: "rounded",
            bar_count: 20,
            max_height: 44,
            bar_width: 5,
            spacing: 3,
            corner_radius: 3,
            speed_ms: 48,
            sensitivity: 1.15,
            smoothing: 0.45,
            color_hex: "",
            secondary_color_hex: "",
            bg_opacity: 0.55
        }, Core.visualizerConfig || {}, patch)
        Core.updateVisualizerConfig(copy)
    }

    function patchHotkeys(patch) {
        let copy = Object.assign({
            enabled: true,
            launcher: "Alt+Space",
            control_center: "Alt+A",
            notifications: "Alt+N",
            tray: "Alt+B",
            launchpad: "Alt+L",
            home_drawer: "Alt+D",
            move_window_to_1: "Win+Ctrl+1",
            move_window_to_2: "Win+Ctrl+2",
            move_window_to_3: "Win+Ctrl+3",
            move_window_to_4: "Win+Ctrl+4",
            move_window_to_5: "Win+Ctrl+5",
            move_window_to_6: "Win+Ctrl+6",
            move_window_to_7: "Win+Ctrl+7",
            move_window_to_8: "Win+Ctrl+8",
            move_window_to_9: "Win+Ctrl+9",
            win_key_takeover_in_replacement: false,
            win_key_action: "home",
            disable_in_games: true
        }, Core.hotkeysConfig || {}, patch)
        Core.updateHotkeysConfig(copy)
    }

    function patchWallpaper(patch) {
        let copy = Object.assign({
            folder: "",
            current_path: "",
            auto_interval_mins: 0,
            transition_style: "crossfade",
            transition_duration_ms: 480
        }, Core.wallpaperConfig || {}, patch)
        Core.updateWallpaperConfig(copy)
    }

    function hotkeyStatusFor(action) {
        const list = Core.hotkeyStatuses || []
        for (let i = 0; i < list.length; i++) {
            if (list[i].action === action) return list[i]
        }
        return null
    }

    readonly property Flickable activeScrollTarget: {
        switch (currentTab) {
        case 0: return tab0Loader.item
        case 1: return tab1Loader.item
        case 2: return tab2Loader.item ? tab2Loader.item.scrollTarget : null
        case 3: return tab3Loader.item
        case 4: return tab4Loader.item ? tab4Loader.item.scrollTarget : null
        case 5: return tab5Loader.item
        case 6: return tab6Loader.item
        case 7: return tab7Loader.item
        case 8: return tab8Loader.item ? tab8Loader.item.scrollTarget : null
        case 9: return tab9Loader.item
        case 10: return typographyLoader.item
        case 11: return cheatSheetLoader.item
        case 12: return internetUsageLoader.item
        default: return null
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.rightMargin: settingsScrollRail.visible ? 26 : 0
        spacing: 8

        // Two-row navigation, hidden when embedded in the SettingsWindow sidebar.
        StyledRect {
            visible: !root.embeddedInWindow
            Layout.fillWidth: true
            Layout.preferredHeight: 90
            radius: 10
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)

            GridLayout {
                anchors.fill: parent
                anchors.margins: 4
                columns: 5
                rowSpacing: 3
                columnSpacing: 3

                Repeater {
                    model: [
                        { label: "Desktop" },
                        { label: "Bar & Frame" },
                        { label: "Tray" },
                        { label: "Lyrics" },
                        { label: "Crypto" },
                        { label: "Visualizer" },
                        { label: "Hotkeys" },
                        { label: "Wallpaper" },
                        { label: "Bar Layout" },
                        { label: "Popups & Drawers" },
                        { label: "Cheat sheet", tab: 11 },
                        { label: "Internet Usage", tab: 12 }
                    ]
                    delegate: StyledRect {
                        id: tabButton
                        required property var modelData
                        required property int index
                        readonly property int tabIndex: modelData.tab === undefined ? index : modelData.tab
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: 7
                        border.width: activeFocus ? 2 : 0
                        border.color: root.currentTab === tabIndex ? Theme.textOnAccent : Theme.accent
                        activeFocusOnTab: true
                        Accessible.role: Accessible.PageTab
                        Accessible.name: modelData.label
                        Accessible.selected: root.currentTab === tabIndex
                        Accessible.onPressAction: root.currentTab = tabIndex
                        Keys.onReturnPressed: root.currentTab = tabIndex
                        Keys.onSpacePressed: root.currentTab = tabIndex
                        color: root.currentTab === tabIndex
                               ? Theme.accent
                               : (stTabMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")

                        SettingsText {
                            anchors.centerIn: parent
                            width: parent.width - 8
                            text: modelData.label
                            horizontalAlignment: Text.AlignHCenter
                            elide: Text.ElideRight
                            font.bold: root.currentTab === tabIndex
                            color: root.currentTab === tabIndex ? Theme.textOnAccent : Theme.textSecondary
                        }

                        MouseArea {
                            id: stTabMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                tabButton.forceActiveFocus(Qt.MouseFocusReason)
                                root.currentTab = tabIndex
                            }
                        }
                    }
                }
            }
        }

        // =================================================================
        // TAB 0: DESKTOP WIDGETS LOCK + END-4 CLOCK SMOOTH AUTO-PLACE
        // =================================================================
        Component {
            id: tab0Component
            Flickable {
            id: tab0Flick
            clip: true
            contentWidth: width
            contentHeight: desktopCol.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: desktopCol
                width: parent.width
                spacing: 7

                // System Startup & Auto Gaming Low-Usage Mode Card
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(158, startupRows.implicitHeight + 20)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                    ColumnLayout {
                        id: startupRows
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        // Row 1: Start with Windows (HKCU\...\Run\CelestiaX1)
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 9
                            FluentIcon {
                                glyph: "\uE7E8"
                                size: 14
                                color: Core.autostartEnabled ? Theme.accent : Theme.textSecondary
                            }
                            Column {
                                Layout.fillWidth: true
                                SettingsText {
                                    text: "Start with Windows"
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                SettingsText {
                                    width: parent.width
                                    text: Core.autostartEnabled
                                          ? "Enabled — launches automatically on Windows sign-in"
                                          : "Disabled — manual launch only"
                                    color: Core.autostartEnabled ? Theme.accent : Theme.textSecondary
                                    elide: Text.ElideRight
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: Core.autostartEnabled ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter
                                    x: Core.autostartEnabled ? (parent.width - width - 3) : 3
                                    color: Core.autostartEnabled ? Theme.textOnAccent : Theme.textSecondary
                                    Behavior on x { Anim { duration: 150 } }
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setAutostart(!Core.autostartEnabled)
                                }
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 1
                            color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25)
                        }

                        // Row 2: Auto Gaming Low-Usage Mode
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 9
                            FluentIcon {
                                glyph: "\uE7FC"
                                size: 14
                                color: Core.gamingLowUsage ? Theme.accent : Theme.textSecondary
                            }
                            Column {
                                Layout.fillWidth: true
                                Row {
                                    spacing: 6
                                    SettingsText {
                                        text: "Auto Gaming Low-Usage Mode"
                                        font.bold: true
                                        color: Theme.textPrimary
                                    }
                                    StyledRect {
                                        visible: Core.gamingModeActive
                                        width: activeLabel.implicitWidth + 12; height: activeLabel.implicitHeight + 2; radius: 7
                                        color: Theme.accent
                                        anchors.verticalCenter: parent.verticalCenter
                                        SettingsText {
                                            id: activeLabel
                                            anchors.centerIn: parent
                                            text: "ACTIVE"
                                            font.bold: true
                                            color: Theme.textOnAccent
                                        }
                                    }
                                }
                                SettingsText {
                                    width: parent.width
                                    text: Core.gamingLowUsage
                                          ? "Throttles polling & pauses animations in fullscreen games"
                                          : "Disabled — normal polling during fullscreen apps"
                                    color: Theme.textSecondary
                                    wrapMode: Text.WordWrap
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: Core.gamingLowUsage ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter
                                    x: Core.gamingLowUsage ? (parent.width - width - 3) : 3
                                    color: Core.gamingLowUsage ? Theme.textOnAccent : Theme.textSecondary
                                    Behavior on x { Anim { duration: 150 } }
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setGamingLowUsage(!Core.gamingLowUsage)
                                }
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 1
                            color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25)
                        }

                        // Row 3: Low-Memory Render Loop (opt-in, applies on next shell start)
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 9
                            FluentIcon {
                                glyph: "\uE950"
                                size: 14
                                color: Core.lowMemoryRenderLoop ? Theme.accent : Theme.textSecondary
                            }
                            Column {
                                Layout.fillWidth: true
                                SettingsText {
                                    text: "Low-Memory Render Mode"
                                    font.bold: true
                                    color: Theme.textPrimary
                                }
                                SettingsText {
                                    width: parent.width
                                    text: "Lower RAM/CPU (~-100 MB). May reduce animation smoothness. Restart shell to apply."
                                    color: Theme.textSecondary
                                    wrapMode: Text.WordWrap
                                    maximumLineCount: 2
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: Core.lowMemoryRenderLoop ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter
                                    x: Core.lowMemoryRenderLoop ? (parent.width - width - 3) : 3
                                    color: Core.lowMemoryRenderLoop ? Theme.textOnAccent : Theme.textSecondary
                                    Behavior on x { Anim { duration: 150 } }
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setLowMemoryRenderLoop(!Core.lowMemoryRenderLoop)
                                }
                            }
                        }
                    }
                }

                // Lock / Unlock Desktop Widget Positions
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 50
                    radius: Theme.radiusSmall
                    readonly property bool locked: !Core.widgetsEditMode
                    color: locked
                           ? Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                           : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                    border.width: 1
                    border.color: locked ? Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35) : Theme.accent

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10; anchors.rightMargin: 10; spacing: 9
                        FluentIcon {
                            glyph: Core.widgetsEditMode ? "\uE785" : "\uE72E"
                            size: 14
                            color: Core.widgetsEditMode ? Theme.accent : Theme.textPrimary
                        }
                        Column {
                            Layout.fillWidth: true
                            SettingsText { text: "Lock Widget Positions"; font.bold: true; color: Theme.textPrimary }
                            SettingsText {
                                width: parent.width
                                text: Core.widgetsEditMode ? "Unlocked — drag widgets freely" : "Locked (default) — positions saved"
                                color: Core.widgetsEditMode ? Theme.accent : Theme.textSecondary
                                elide: Text.ElideRight
                            }
                        }
                        StyledRect {
                            Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                            color: (!Core.widgetsEditMode) ? Theme.accent : Theme.surfaceContainerHigh
                            Rectangle {
                                width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter
                                x: (!Core.widgetsEditMode) ? (parent.width - width - 3) : 3
                                color: (!Core.widgetsEditMode) ? Theme.textOnAccent : Theme.textSecondary
                                Behavior on x { Anim { duration: 150 } }
                            }
                        }
                    }
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setWidgetsEditMode(!Core.widgetsEditMode) }
                }

                // end-4 Clock Style + 12H/24H + Smooth Auto-Position Settings Card
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(190, clockRows.implicitHeight + 18)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)

                    ColumnLayout {
                        id: clockRows
                        anchors.fill: parent
                        anchors.margins: 9
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.fillHeight: false
                            Layout.preferredHeight: 22
                            spacing: 5
                            FluentIcon { glyph: "\uE823"; size: 12; color: Theme.accent }
                            SettingsText { text: "DESKTOP CLOCK"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                            // Global 24H / 12H (AM/PM) Toggle
                            StyledRect {
                                Layout.preferredWidth: 74 + Math.max(0, SettingsFonts.bodySize - 10) * 5; Layout.preferredHeight: 22; radius: 7
                                color: Core.timeFormat12h ? Theme.accent : Theme.surfaceContainerHigh
                                SettingsText {
                                    anchors.centerIn: parent
                                    text: Core.timeFormat12h ? "12H AM/PM" : "24H Format"
                                    font.bold: true
                                    color: Core.timeFormat12h ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setTimeFormat12h(!Core.timeFormat12h) }
                            }
                            StyledRect {
                                Layout.preferredWidth: 70 + Math.max(0, SettingsFonts.bodySize - 10) * 5; Layout.preferredHeight: 22; radius: 7
                                color: Core.clockAutoPlace ? Theme.accent : Theme.surfaceContainerHigh
                                SettingsText {
                                    anchors.centerIn: parent
                                    text: Core.clockAutoPlace ? "Auto-Place" : "Manual Pos"
                                    font.bold: true
                                    color: Core.clockAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setClockAutoPlace(!Core.clockAutoPlace) }
                            }
                        }

                        DesktopStylePicker { target: "clock" }

                        // Smooth Auto-Place Toggle + Duration + Sensitivity
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            SettingsText { text: "Smooth Glide"; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                color: Core.clockSmoothAutoPlace ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter
                                    x: Core.clockSmoothAutoPlace ? (parent.width - width - 3) : 3
                                    color: Core.clockSmoothAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.updateClockAnimConfig(!Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, Core.clockAutoPlaceEasing, Core.clockAutoPlaceSensitivityPx)
                                }
                            }
                        }

                        // Duration & Sensitivity Steppers
                        StepperGrid {
                            NumberStepper {
                                label: "Dur"; widestValue: "1200ms"
                                valueText: Core.clockAutoPlaceDurationMs + "ms"
                                onDecrease: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Math.max(150, Core.clockAutoPlaceDurationMs - 80), Core.clockAutoPlaceEasing, Core.clockAutoPlaceSensitivityPx)
                                onIncrease: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Math.min(1200, Core.clockAutoPlaceDurationMs + 80), Core.clockAutoPlaceEasing, Core.clockAutoPlaceSensitivityPx)
                            }
                            NumberStepper {
                                label: "Sens"; widestValue: "96px"
                                valueText: Core.clockAutoPlaceSensitivityPx + "px"
                                onDecrease: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, Core.clockAutoPlaceEasing, Math.max(8, Core.clockAutoPlaceSensitivityPx - 8))
                                onIncrease: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, Core.clockAutoPlaceEasing, Math.min(96, Core.clockAutoPlaceSensitivityPx + 8))
                            }
                        }

                        // Easing curve chips
                        RowLayout {
                            Layout.fillWidth: true; spacing: 4
                            Repeater {
                                model: [
                                    { id: "out_cubic", label: "Cubic" },
                                    { id: "out_quint", label: "Quint" },
                                    { id: "in_out_cubic", label: "Smooth" },
                                    { id: "out_back", label: "Spring" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 22; radius: 6
                                    readonly property bool active: Core.clockAutoPlaceEasing === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textSecondary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, modelData.id, Core.clockAutoPlaceSensitivityPx) }
                                }
                            }
                        }
                    }
                }

                // Widget Styles Showcase Card (Surface Mode + Now Playing Style + System Monitor Style!)
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(156, widgetStyleRows.implicitHeight + 20)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)

                    ColumnLayout {
                        id: widgetStyleRows
                        anchors.fill: parent; anchors.margins: 10; spacing: 7

                        SettingsText { text: "WIDGET SURFACE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "surface" }

                        SettingsText { text: "NOW PLAYING CARD STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "media" }

                        SettingsText { text: "MEDIA TITLE MOTION"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Repeater {
                                model: [
                                    { id: "scroll-hold", label: "Scroll + hold" },
                                    { id: "none", label: "None" },
                                    { id: "left", label: "Left" },
                                    { id: "right", label: "Right" },
                                    { id: "bounce", label: "Bounce" },
                                    { id: "bounce-ease", label: "Eased" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 24
                                    radius: 6
                                    readonly property bool active: root.presentationValue("media_title_animation", "scroll-hold") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.pixelSize: 9; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchPresentation("media_title_animation", modelData.id) }
                                }
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { Layout.fillWidth: true; text: "Scroll speed"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: root.presentationValue("media_title_speed", 35) + " px/s"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 22
                            from: 10; to: 150; wheelStep: 5
                            value: root.presentationValue("media_title_speed", 35)
                            enabled: root.presentationValue("media_title_animation", "scroll-hold") !== "none"
                            onValueEdited: function(val) { root.patchPresentation("media_title_speed", val) }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { Layout.fillWidth: true; text: "Hold at each end"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: root.presentationValue("media_title_hold_ms", 2500) + " ms"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 22
                            from: 250; to: 10000; wheelStep: 250
                            value: root.presentationValue("media_title_hold_ms", 2500)
                            enabled: root.presentationValue("media_title_animation", "scroll-hold") === "scroll-hold"
                            onValueEdited: function(val) { root.patchPresentation("media_title_hold_ms", val) }
                        }

                        SettingsText { text: "SYSTEM MONITOR STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "system" }
                    }
                }

                // Desktop Widgets Enable/Disable Repeater
                Repeater {
                    model: Core.desktopWidgets
                    delegate: StyledRect {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 42
                        radius: 9
                        color: modelData.enabled
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.16)
                               : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)

                        RowLayout {
                            anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10; spacing: 8
                            FluentIcon {
                                glyph: modelData.kind === "custom_qml" ? "\uE943" : (modelData.id === "builtin:clock" ? "\uE823" : (modelData.id === "builtin:system" ? "\uE9D9" : "\uEC4F"))
                                size: 13; color: modelData.enabled ? Theme.accent : Theme.textSecondary
                            }
                            SettingsText { Layout.fillWidth: true; text: modelData.name; font.bold: true; color: Theme.textPrimary; elide: Text.ElideRight }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                color: modelData.enabled ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter
                                    x: modelData.enabled ? (parent.width - width - 3) : 3
                                    color: modelData.enabled ? Theme.textOnAccent : Theme.textSecondary
                                }
                            }
                        }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setWidgetEnabled(modelData.id, !modelData.enabled) }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true; spacing: 6
                    StyledRect {
                        Layout.fillWidth: true; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                        SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Widgets Folder"; font.bold: true; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.openWidgetsDir() }
                    }
                    StyledRect {
                        Layout.preferredWidth: 74; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                        SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Reload"; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.reloadWidgets() }
                    }
                    StyledRect {
                        Layout.preferredWidth: 64; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                        SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Reset"; color: Theme.textSecondary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.resetWidgetPositions() }
                    }
                }
            }
            }
        }
        Loader { id: tab0Loader; objectName: "settingsTab0Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 0; active: root.currentTab === 0 || item !== null; sourceComponent: tab0Component }

        // =================================================================
        // TAB 1: BAR & FRAME APPEARANCE (4-EDGE MOVABLE BAR + LIVE MINI-MONITOR PREVIEW!)
        // =================================================================
        Component {
            id: tab1Component
            Flickable {
            id: tab1Flick
            clip: true
            contentWidth: width
            contentHeight: barFrameCol.implicitHeight + 12
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: barFrameCol
                width: parent.width
                spacing: 10

                // LIVE INTERACTIVE MINI-MONITOR PREVIEW (previews on hover BEFORE clicking!)
                StyledRect {
                    id: previewCard
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(196, legend.implicitHeight + 24)
                    radius: 14
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.32)

                    readonly property string effBar: root.previewBarPos.length > 0 ? root.previewBarPos : (Core.barPosition || "left")
                    readonly property string effDrawerRaw: root.previewDrawerEdge.length > 0 ? root.previewDrawerEdge : (Core.drawerEdge || "auto")
                    readonly property string effDrawer: root.resolvePreviewDrawer(effBar, effDrawerRaw)
                    readonly property string effFrame: root.previewFrameStyle.length > 0 ? root.previewFrameStyle : (Core.frameStyle || "full")
                    readonly property string effClock: root.previewClockStyle.length > 0 ? root.previewClockStyle : (Core.barClockStyle || "stacked")
                    readonly property string effWidget: root.previewWidgetStyle.length > 0 ? root.previewWidgetStyle : (Core.barWidgetStyle || "filled")
                    readonly property bool isPreviewHover: root.previewBarPos.length > 0 || root.previewDrawerEdge.length > 0 || root.previewFrameStyle.length > 0 || root.previewClockStyle.length > 0 || root.previewWidgetStyle.length > 0
                    readonly property bool effIsHoriz: effBar === "top" || effBar === "bottom"
                    readonly property bool drawerOpposite: (effBar === "left" && effDrawer === "right")
                                                           || (effBar === "right" && effDrawer === "left")
                                                           || (effBar === "top" && effDrawer === "bottom")
                                                           || (effBar === "bottom" && effDrawer === "top")
                    readonly property int barPx: Math.round(16 + ((Math.max(40, Math.min(72, Core.barWidth || 52)) - 40) / 32.0) * 10)

                    function edgeLineThickness(edgeName) {
                        if (effBar === edgeName) return barPx
                        if (effFrame === "full") return 5
                        if (effFrame === "left_only" || effFrame === "bar_drawer_no_frame") return 0
                        // Bar + Drawer smart auto-frame rule!
                        if (effDrawer === edgeName && !drawerOpposite) return 5
                        return 0
                    }

                    RowLayout {
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 14

                        // Miniature 16:9 Desktop Monitor
                        Rectangle {
                            id: miniMonitor
                            Layout.preferredWidth: Math.min(274, previewCard.width * 0.4)
                            Layout.fillHeight: true
                            radius: 12
                            clip: true
                            border.width: 2
                            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, previewCard.isPreviewHover ? 0.85 : 0.35)

                            // Wallpaper-tinted gradient backdrop
                            gradient: Gradient {
                                orientation: Gradient.Vertical
                                GradientStop { position: 0.0; color: Qt.tint(Theme.background, Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.24)) }
                                GradientStop { position: 1.0; color: Qt.tint(Theme.surfaceContainerHigh, Qt.rgba(Theme.accentSecondary.r, Theme.accentSecondary.g, Theme.accentSecondary.b, 0.22)) }
                            }

                            // Subtle decorative wallpaper orb
                            Rectangle {
                                anchors.centerIn: parent
                                width: 92; height: 92; radius: 46
                                color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.16)
                            }

                            // 4 Frame / Bar Edges
                            readonly property int lW: previewCard.edgeLineThickness("left")
                            readonly property int rW: previewCard.edgeLineThickness("right")
                            readonly property int tH: previewCard.edgeLineThickness("top")
                            readonly property int bH: previewCard.edgeLineThickness("bottom")

                            Rectangle { x: 0; y: 0; width: miniMonitor.lW; height: parent.height; color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Core.surfaceOpacity); Behavior on width { Anim { duration: 180 } } }
                            Rectangle { x: parent.width - width; y: 0; width: miniMonitor.rW; height: parent.height; color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Core.surfaceOpacity); Behavior on width { Anim { duration: 180 } } }
                            Rectangle { x: 0; y: 0; width: parent.width; height: miniMonitor.tH; color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Core.surfaceOpacity); Behavior on height { Anim { duration: 180 } } }
                            Rectangle { x: 0; y: parent.height - height; width: parent.width; height: miniMonitor.bH; color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Core.surfaceOpacity); Behavior on height { Anim { duration: 180 } } }

                            // Inner desktop rounded cutout border visual
                            Rectangle {
                                x: miniMonitor.lW
                                y: miniMonitor.tH
                                width: parent.width - miniMonitor.lW - miniMonitor.rW
                                height: parent.height - miniMonitor.tH - miniMonitor.bH
                                radius: 9
                                color: "transparent"
                                border.width: 1
                                border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.22)
                            }

                            // Mini Dashboard Drawer notch on effDrawer edge
                            Rectangle {
                                readonly property bool dHoriz: previewCard.effDrawer === "top" || previewCard.effDrawer === "bottom"
                                width: dHoriz ? 72 : 20
                                height: dHoriz ? 16 : 56
                                radius: 6
                                color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Math.max(0.88, Core.surfaceOpacity))
                                border.width: 1
                                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)
                                x: {
                                    if (previewCard.effDrawer === "left") return miniMonitor.lW > 0 ? (miniMonitor.lW - 3) : 2
                                    if (previewCard.effDrawer === "right") return parent.width - width - (miniMonitor.rW > 0 ? (miniMonitor.rW - 3) : 2)
                                    return Math.round((parent.width - width) * 0.5)
                                }
                                y: {
                                    if (previewCard.effDrawer === "top") return miniMonitor.tH > 0 ? (miniMonitor.tH - 3) : 2
                                    if (previewCard.effDrawer === "bottom") return parent.height - height - (miniMonitor.bH > 0 ? (miniMonitor.bH - 3) : 2)
                                    return Math.round((parent.height - height) * 0.5)
                                }
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: parent.dHoriz ? 24 : 3
                                    height: parent.dHoriz ? 3 : 22
                                    radius: 1.5
                                    color: Theme.accent
                                }
                            }

                            // Mini Bar Widgets Preview (reflects Bar Edge + Widget Style + Clock Style!)
                            Item {
                                x: previewCard.effBar === "right" ? (parent.width - previewCard.barPx) : 0
                                y: previewCard.effBar === "bottom" ? (parent.height - previewCard.barPx) : 0
                                width: previewCard.effIsHoriz ? parent.width : previewCard.barPx
                                height: previewCard.effIsHoriz ? previewCard.barPx : parent.height

                                readonly property int pRad: previewCard.effWidget === "capsule" ? 7 : (previewCard.effWidget === "minimal" ? 2 : 4)
                                readonly property color pBg: previewCard.effWidget === "minimal" ? "transparent" : Theme.surfaceContainerHigh
                                readonly property int pBw: previewCard.effWidget === "outlined" ? 1 : 0

                                // Top/Left X1 pill
                                Rectangle {
                                    x: previewCard.effIsHoriz ? 8 : Math.round((parent.width - width) * 0.5)
                                    y: previewCard.effIsHoriz ? Math.round((parent.height - height) * 0.5) : 10
                                    width: 12; height: 12; radius: parent.pRad
                                    color: Theme.accent
                                }

                                // Center Clock pill
                                Rectangle {
                                    anchors.centerIn: parent
                                    width: previewCard.effIsHoriz ? 28 : 13
                                    height: previewCard.effIsHoriz ? 12 : 24
                                    radius: previewCard.effClock === "pill" ? 6 : parent.pRad
                                    color: previewCard.effClock === "badge" ? Theme.accent
                                           : (previewCard.effClock === "minimal" ? "transparent" : parent.pBg)
                                    border.width: previewCard.effClock === "pill" ? 1 : parent.pBw
                                    border.color: Theme.accent
                                    Text {
                                        anchors.centerIn: parent
                                        text: previewCard.effIsHoriz ? "12:00" : "12"
                                        font.pixelSize: 6; font.bold: true
                                        color: previewCard.effClock === "badge" ? Theme.textOnAccent : Theme.textPrimary
                                    }
                                }

                                // Bottom/Right Controls + Power pills
                                Rectangle {
                                    x: previewCard.effIsHoriz ? (parent.width - 20) : Math.round((parent.width - width) * 0.5)
                                    y: previewCard.effIsHoriz ? Math.round((parent.height - height) * 0.5) : (parent.height - 20)
                                    width: 12; height: 12; radius: parent.pRad
                                    color: Theme.error
                                }
                            }
                        }

                        // Right Preview Legend & Live Status
                        ColumnLayout {
                            id: legend
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            spacing: 6

                            RowLayout {
                                Layout.fillWidth: true
                                FluentIcon { glyph: "\uE7F4"; size: 13; color: Theme.accent }
                                SettingsText {
                                    Layout.fillWidth: true
                                    text: previewCard.isPreviewHover ? "HOVER PREVIEW" : "LIVE LAYOUT PREVIEW"
                                    wrapMode: Text.WordWrap
                                    level: SettingsText.Subheader
                                    font.bold: true
                                    color: previewCard.isPreviewHover ? Theme.accent : Theme.textSecondary
                                }
                            }

                            SettingsText {
                                Layout.fillWidth: true
                                text: "Bar: " + previewCard.effBar.toUpperCase() + "  •  Drawer: " + previewCard.effDrawer.toUpperCase()
                                wrapMode: Text.WordWrap
                                font.bold: true
                                color: Theme.textPrimary
                            }

                            SettingsText {
                                Layout.fillWidth: true
                                text: {
                                    if (previewCard.effFrame === "full") return "Full 4-sided screen frame active."
                                    if (previewCard.effFrame === "left_only") return "Bar Only — screen frame borders hidden, drawer hover disabled."
                                    if (previewCard.effFrame === "bar_drawer_no_frame") return "Bar + Drawer (no frame) — screen frame borders hidden, drawer hover stays active."
                                    if (previewCard.drawerOpposite) return "Opposite drawer edge — connecting frame line automatically hidden."
                                    return "Bar + Drawer — frame border connects Bar & " + previewCard.effDrawer + " Drawer seamlessly."
                                }
                                color: Theme.textSecondary
                                wrapMode: Text.WordWrap
                            }

                            Item { Layout.fillHeight: true }

                            Flow {
                                Layout.fillWidth: true
                                spacing: 6
                                StyledRect {
                                    height: 22
                                    width: prevClockBadge.implicitWidth + 14
                                    radius: 6
                                    color: Theme.surfaceContainerHigh
                                    SettingsText { id: prevClockBadge; anchors.centerIn: parent; text: "Clock: " + previewCard.effClock; font.bold: true; color: Theme.textPrimary }
                                }
                                StyledRect {
                                    height: 22
                                    width: prevWBadge.implicitWidth + 14
                                    radius: 6
                                    color: Theme.surfaceContainerHigh
                                    SettingsText { id: prevWBadge; anchors.centerIn: parent; text: "Style: " + previewCard.effWidget; font.bold: true; color: Theme.textPrimary }
                                }
                            }
                        }
                    }
                }

                // 4-EDGE BAR POSITION + DRAWER EDGE + FRAME STYLE CARD
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(214, edgeRows.implicitHeight + 24)
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: edgeRows
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 9

                        SettingsText { text: "BAR EDGE POSITION"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            Repeater {
                                model: [
                                    { id: "left", label: "Left", glyph: "\uE76B" },
                                    { id: "right", label: "Right", glyph: "\uE76C" },
                                    { id: "top", label: "Top", glyph: "\uE70E" },
                                    { id: "bottom", label: "Bottom", glyph: "\uE70D" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 30; radius: 8
                                    readonly property bool active: (Core.barPosition || "left") === modelData.id
                                    color: active ? Theme.accent : (bpMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                                    Row {
                                        anchors.centerIn: parent; spacing: 5
                                        FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: modelData.glyph; size: 10; color: active ? Theme.textOnAccent : Theme.textSecondary }
                                        SettingsText { anchors.verticalCenter: parent.verticalCenter; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    }
                                    MouseArea {
                                        id: bpMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onEntered: root.previewBarPos = modelData.id
                                        onExited: if (root.previewBarPos === modelData.id) root.previewBarPos = ""
                                        onClicked: root.applyBarAppearance({ position: modelData.id })
                                    }
                                }
                            }
                        }

                        SettingsText { text: "DASHBOARD DRAWER EDGE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            Repeater {
                                model: [
                                    { id: "auto", label: "Auto" },
                                    { id: "top", label: "Top" },
                                    { id: "bottom", label: "Bottom" },
                                    { id: "left", label: "Left" },
                                    { id: "right", label: "Right" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 8
                                    readonly property bool sameAsBar: modelData.id !== "auto" && modelData.id === (Core.barPosition || "left")
                                    readonly property bool active: (Core.drawerEdge || "auto") === modelData.id
                                    opacity: sameAsBar ? 0.35 : 1.0
                                    color: active ? Theme.accent : (deMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea {
                                        id: deMa; anchors.fill: parent; hoverEnabled: true; enabled: !parent.sameAsBar; cursorShape: Qt.PointingHandCursor
                                        onEntered: root.previewDrawerEdge = modelData.id
                                        onExited: if (root.previewDrawerEdge === modelData.id) root.previewDrawerEdge = ""
                                        onClicked: root.applyBarAppearance({ drawer_edge: modelData.id })
                                    }
                                }
                            }
                        }

                        SettingsText { text: "SCREEN FRAME STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            Repeater {
                                model: [
                                    { id: "full", label: "Full Frame" },
                                    { id: "top_left", label: "Bar + Drawer" },
                                    { id: "bar_drawer_no_frame", label: "Bar + Drawer (no frame)" },
                                    { id: "left_only", label: "Bar Only" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 8
                                    readonly property bool active: (Core.frameStyle || "full") === modelData.id
                                    color: active ? Theme.accent : (fsMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea {
                                        id: fsMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onEntered: root.previewFrameStyle = modelData.id
                                        onExited: if (root.previewFrameStyle === modelData.id) root.previewFrameStyle = ""
                                        onClicked: Core.setFrameStyle(modelData.id)
                                    }
                                }
                            }
                        }
                    }
                }

                // Presentation changes are patches; the backend merges the other fields.
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: framePresentationCol.implicitHeight + 24
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: framePresentationCol
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.margins: 12
                        spacing: 8

                        SettingsText { text: "BAR SURFACE & EDGE SHAPE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Repeater {
                                model: [
                                    { value: "solid", label: "Solid bar" },
                                    { value: "adaptive", label: "Adaptive groups" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    readonly property bool selected: root.presentationValue("bar_style", "solid") === modelData.value
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 30
                                    radius: 8
                                    color: selected ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText {
                                        anchors.centerIn: parent
                                        text: modelData.label
                                        font.bold: parent.selected
                                        color: parent.selected ? Theme.textOnAccent : Theme.textPrimary
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.patchPresentation("bar_style", modelData.value)
                                    }
                                }
                            }
                        }
                        SettingsText {
                            Layout.fillWidth: true
                            text: "Adaptive styles the bar widget groups. Full Frame keeps its surrounding screen frame."
                            color: Theme.textSecondary
                            wrapMode: Text.WordWrap
                        }

                        Repeater {
                            model: [
                                { key: "edge_rounding", label: "Round outer edges", fallback: false },
                                { key: "islands", label: "Separate group islands", fallback: false }
                            ]
                            delegate: RowLayout {
                                id: frameToggle
                                required property var modelData
                                readonly property bool checked: !!root.presentationValue(modelData.key, modelData.fallback)
                                Layout.fillWidth: true
                                spacing: 10
                                enabled: modelData.key === "edge_rounding" ? !root.fullFrame : root.presentationValue("bar_style", "solid") === "adaptive"
                                opacity: enabled ? 1.0 : 0.45

                                SettingsText {
                                    Layout.fillWidth: true
                                    text: modelData.label
                                    font.bold: true
                                    color: Theme.textPrimary
                                    wrapMode: Text.WordWrap
                                }
                                StyledRect {
                                    Layout.preferredWidth: 38
                                    Layout.preferredHeight: 20
                                    radius: 10
                                    color: frameToggle.checked ? Theme.accent : Theme.surfaceContainerHigh
                                    Rectangle {
                                        width: 14; height: 14; radius: 7
                                        anchors.verticalCenter: parent.verticalCenter
                                        x: frameToggle.checked ? parent.width - width - 3 : 3
                                        color: frameToggle.checked ? Theme.textOnAccent : Theme.textSecondary
                                        Behavior on x { Anim { duration: 150 } }
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.patchPresentation(frameToggle.modelData.key, !frameToggle.checked)
                                    }
                                }
                            }
                        }
                        SettingsText {
                            Layout.fillWidth: true
                                    text: root.fullFrame
                                      ? "Outer edge rounding is unavailable in Full Frame. Select Bar + Drawer, Bar + Drawer (no frame) or Bar Only to adjust it."
                                      : "Outer edge rounding applies in Bar + Drawer, Bar + Drawer (no frame) and Bar Only. Group settings apply to Adaptive groups."
                            color: Theme.textSecondary
                            wrapMode: Text.WordWrap
                        }

                        Repeater {
                            model: [
                                { key: "edge_radius", label: "Outer edge radius", fallback: 14, max: 36 },
                                { key: "rail_height", label: "Adaptive rail height", fallback: 0, max: 24 },
                                { key: "island_radius", label: "Group island radius", fallback: 16, max: 36 },
                                { key: "group_padding", label: "Group padding", fallback: 8, max: 20 }
                            ]
                            delegate: ColumnLayout {
                                id: frameNumber
                                required property var modelData
                                Layout.fillWidth: true
                                spacing: 3
                                enabled: modelData.key === "edge_radius"
                                         ? !root.fullFrame && !!root.presentationValue("edge_rounding", false)
                                         : root.presentationValue("bar_style", "solid") === "adaptive"
                                opacity: enabled ? 1.0 : 0.45

                                RowLayout {
                                    Layout.fillWidth: true
                                    SettingsText { Layout.fillWidth: true; text: frameNumber.modelData.label; color: Theme.textPrimary }
                                    SettingsText { text: frameSlider.liveValue + " px"; font.bold: true; color: Theme.accent }
                                }
                                FluentSlider {
                                    id: frameSlider
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 22
                                    from: 0
                                    to: frameNumber.modelData.max
                                    wheelStep: 1
                                    value: root.presentationValue(frameNumber.modelData.key, frameNumber.modelData.fallback)
                                    onValueEdited: function(val) { root.patchPresentation(frameNumber.modelData.key, val) }
                                }
                            }
                        }
                    }
                }

                // BAR CLOCK STYLE + WIDGET STYLE + 12H/24H FORMAT CARD
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(146, barStyleRows.implicitHeight + 24)
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: barStyleRows
                        anchors.fill: parent; anchors.margins: 12; spacing: 8

                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { Layout.fillWidth: true; text: "BAR CLOCK STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                            StyledRect {
                                Layout.preferredWidth: 82 + Math.max(0, SettingsFonts.bodySize - 10) * 5; Layout.preferredHeight: 22; radius: 6
                                color: Core.timeFormat12h ? Theme.accent : Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: Core.timeFormat12h ? "12H AM/PM" : "24H Format"; font.bold: true; color: Core.timeFormat12h ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setTimeFormat12h(!Core.timeFormat12h) }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            Repeater {
                                model: [
                                    { id: "stacked", label: "Stacked" },
                                    { id: "pill", label: "Pill" },
                                    { id: "minimal", label: "Minimal" },
                                    { id: "badge", label: "Badge" },
                                    { id: "inline", label: "Inline" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 7
                                    readonly property bool active: (Core.barClockStyle || "stacked") === modelData.id
                                    color: active ? Theme.accent : (bcsMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea {
                                        id: bcsMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onEntered: root.previewClockStyle = modelData.id
                                        onExited: if (root.previewClockStyle === modelData.id) root.previewClockStyle = ""
                                        onClicked: root.applyBarAppearance({ clock_style: modelData.id })
                                    }
                                }
                            }
                        }

                        SettingsText { text: "BAR WIDGET PILL STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            Repeater {
                                model: [
                                    { id: "filled", label: "Filled" },
                                    { id: "outlined", label: "Outlined" },
                                    { id: "minimal", label: "Minimal" },
                                    { id: "capsule", label: "Capsule" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 7
                                    readonly property bool active: (Core.barWidgetStyle || "filled") === modelData.id
                                    color: active ? Theme.accent : (bwsMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea {
                                        id: bwsMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                        onEntered: root.previewWidgetStyle = modelData.id
                                        onExited: if (root.previewWidgetStyle === modelData.id) root.previewWidgetStyle = ""
                                        onClicked: root.applyBarAppearance({ widget_style: modelData.id })
                                    }
                                }
                            }
                        }

                    }
                }

                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(112, x1WidgetCard.implicitHeight + 20)
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: x1WidgetCard
                        anchors.fill: parent
                        anchors.margins: 12
                        spacing: 8
                        SettingsText { text: "X1 DASHBOARD WIDGET"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 12
                            SettingsText {
                                Layout.fillWidth: true
                                text: "Replace the X1 label with a cropped photo or animated GIF."
                                color: Theme.textSecondary
                                wrapMode: Text.WordWrap
                            }
                            X1WidgetVisual {
                                readonly property int barPillSize: Math.max(28, Math.max(40, Math.min(72, Core.barWidth || 52)) - 16)
                                Layout.alignment: Qt.AlignVCenter
                                Layout.preferredWidth: barPillSize
                                Layout.preferredHeight: barPillSize
                                width: barPillSize
                                height: barPillSize
                                imageSource: root.presentationValue("x1_media_source", "")
                                cropZoom: root.presentationValue("x1_media_zoom", 1)
                                cropX: root.presentationValue("x1_media_x", 0)
                                cropY: root.presentationValue("x1_media_y", 0)
                                widgetStyle: Core.barWidgetStyle || "filled"
                                adaptiveBar: root.presentationValue("bar_style", "solid") === "adaptive"
                                interactive: false
                                textScale: Math.max(0.8, Math.min(1.4, Core.barFontScale || 1))
                            }
                            StyledRect {
                                Layout.preferredWidth: 108
                                Layout.preferredHeight: 34
                                radius: 8
                                color: x1EditorMouse.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                                SettingsText {
                                    anchors.centerIn: parent
                                    text: "Edit Photo/GIF"
                                    color: x1EditorMouse.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: x1EditorMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: x1MediaEditor.beginEdit()
                                }
                            }
                        }
                    }
                }

                // BAR SIZING & TRANSPARENCY SLIDERS CARD (Bar Size, Text Scale, Icon Scale, Opacity)
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(210, scaleRows.implicitHeight + 24)
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: scaleRows
                        anchors.fill: parent; anchors.margins: 12; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            FluentIcon { glyph: "\uE740"; size: 12; color: Theme.accent }
                            SettingsText { Layout.fillWidth: true; text: "Bar Size (Thickness)"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: (Core.barWidth || 52) + " px"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true; Layout.preferredHeight: 22
                            from: 40; to: 72; wheelStep: 2
                            value: Core.barWidth || 52
                            onValueEdited: function(val) { root.applyBarAppearance({ width: Math.round(val) }) }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            FluentIcon { glyph: "\uE8D2"; size: 12; color: Theme.accent }
                            SettingsText { Layout.fillWidth: true; text: "Bar Text Size"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: Math.round((Core.barFontScale || 1.0) * 100) + "%"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true; Layout.preferredHeight: 22
                            from: 80; to: 140; wheelStep: 5
                            value: Math.round((Core.barFontScale || 1.0) * 100)
                            onValueEdited: function(val) { root.applyBarAppearance({ font_scale: val / 100.0 }) }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            FluentIcon { glyph: "\uE8A9"; size: 12; color: Theme.accent }
                            SettingsText { Layout.fillWidth: true; text: "Bar Icon Size"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: Math.round((Core.barIconScale || 1.0) * 100) + "%"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true; Layout.preferredHeight: 22
                            from: 80; to: 140; wheelStep: 5
                            value: Math.round((Core.barIconScale || 1.0) * 100)
                            onValueEdited: function(val) { root.applyBarAppearance({ icon_scale: val / 100.0 }) }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            FluentIcon { glyph: "\uE790"; size: 12; color: Theme.accent }
                            SettingsText { Layout.fillWidth: true; text: "Bar & Frame Opacity"; font.bold: true; color: Theme.textPrimary }
                            SettingsText { text: Math.round(Core.surfaceOpacity * 100) + "%"; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true; Layout.preferredHeight: 22
                            from: 35; to: 100; wheelStep: 5
                            value: Math.round(Core.surfaceOpacity * 100)
                            onValueEdited: function(val) { Core.setSurfaceOpacity(val / 100.0) }
                        }
                    }
                }

                // INTERACTION & HOVER BEHAVIORS CARD
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(168, interactionRows.implicitHeight + 24)
                    radius: 12
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: interactionRows
                        anchors.fill: parent; anchors.margins: 12; spacing: 8

                        // Top Synced Lyrics Pill Toggle
                        RowLayout {
                            id: lyrVisRow
                            readonly property bool lyrOn: root.isVis("show_lyrics")
                            Layout.fillWidth: true; spacing: 8
                            FluentIcon { glyph: "\uEC4F"; size: 13; color: lyrVisRow.lyrOn ? Theme.accent : Theme.textSecondary }
                            SettingsText { Layout.fillWidth: true; text: "Top Synced Lyrics Pill"; font.bold: true; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: lyrVisRow.lyrOn ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: lyrVisRow.lyrOn ? (parent.width - width - 3) : 3; color: lyrVisRow.lyrOn ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setWidgetVisibility("show_lyrics", !lyrVisRow.lyrOn) }
                            }
                        }

                        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.22) }

                        // Dashboard Drawer Hover Trigger
                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            opacity: (Core.frameStyle || "full") === "left_only" ? 0.45 : 1.0
                            FluentIcon { glyph: "\uE74A"; size: 13; color: (Core.topHoverEnabled && Core.frameStyle !== "left_only") ? Theme.accent : Theme.textSecondary }
                            SettingsText { Layout.fillWidth: true; text: Core.frameStyle === "left_only" ? "Drawer Hover Trigger (Off in Bar Only)" : "Dashboard Drawer Edge Hover Trigger"; font.bold: true; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: (Core.topHoverEnabled && Core.frameStyle !== "left_only") ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: (Core.topHoverEnabled && Core.frameStyle !== "left_only") ? (parent.width - width - 3) : 3; color: (Core.topHoverEnabled && Core.frameStyle !== "left_only") ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; enabled: Core.frameStyle !== "left_only"; cursorShape: Qt.PointingHandCursor; onClicked: Core.setTopDrawerHoverConfig(!Core.topHoverEnabled, Core.topHoverDisableMaximized) }
                            }
                        }

                        // Block Hover on Maximized / Fullscreen
                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            opacity: Core.topHoverEnabled ? 1.0 : 0.45
                            FluentIcon { glyph: "\uE740"; size: 13; color: Core.topHoverDisableMaximized ? Theme.accent : Theme.textSecondary }
                            Column {
                                Layout.fillWidth: true
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Block Hover on Maximized / Fullscreen"; font.bold: true; color: Theme.textPrimary }
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Avoid accidental opening over browser tabs or games"; color: Theme.textSecondary }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: Core.topHoverDisableMaximized ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: Core.topHoverDisableMaximized ? (parent.width - width - 3) : 3; color: Core.topHoverDisableMaximized ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; enabled: Core.topHoverEnabled; cursorShape: Qt.PointingHandCursor; onClicked: Core.setTopDrawerHoverConfig(Core.topHoverEnabled, !Core.topHoverDisableMaximized) }
                            }
                        }

                        Rectangle { Layout.fillWidth: true; Layout.preferredHeight: 1; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.22) }

                        // Bar Widget Hover Auto-Show & Auto-Close Drawer
                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            FluentIcon { glyph: "\uE8B0"; size: 13; color: Core.barHoverPopout ? Theme.accent : Theme.textSecondary }
                            Column {
                                Layout.fillWidth: true
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Bar Widget Hover Auto-Show Drawer"; font.bold: true; color: Theme.textPrimary }
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Opens Clock, Weather, Tray, Controls & Power on hover and auto-closes on leave"; color: Theme.textSecondary }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                color: Core.barHoverPopout ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: Core.barHoverPopout ? (parent.width - width - 3) : 3; color: Core.barHoverPopout ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setBarHoverPopout(!Core.barHoverPopout) }
                            }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab1Loader; objectName: "settingsTab1Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 1; active: root.currentTab === 1 || item !== null; sourceComponent: tab1Component }

        // =================================================================
        // TAB 2: SYSTEM TRAY PINNING & ORDERING
        // =================================================================
        Component {
            id: tab2Component
            ColumnLayout {
            id: tab2Page
            readonly property Flickable scrollTarget: tab2List
            spacing: 7

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.preferredHeight: 24
                Layout.maximumHeight: 24
                SettingsText {
                    Layout.fillWidth: true
                    text: "PINNED TO LEFT BAR (" + Core.pinnedTrayApps.length + ")"
                    level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary
                }
                StyledRect {
                    Layout.preferredWidth: 70; Layout.preferredHeight: 24; radius: 7; color: Theme.surfaceContainerHigh
                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Refresh"; color: Theme.textPrimary }
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshTrayIcons() }
                }
            }

            // Pinned order list (with Up/Down/Unpin controls)
            ListView {
                Layout.fillWidth: true
                Layout.preferredHeight: Math.min(150, Math.max(36, count * 38))
                clip: true
                spacing: 4
                model: Core.pinnedTrayApps

                SettingsText {
                    anchors.centerIn: parent
                    visible: parent.count === 0
                    text: "No pinned tray apps yet — pin any active icon below!"
                    color: Theme.textSecondary
                }

                delegate: StyledRect {
                    required property string modelData
                    required property int index
                    width: ListView.view.width
                    height: 34
                    radius: 8
                    color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.16)

                    RowLayout {
                        anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 6; spacing: 5
                        FluentIcon { glyph: "\uE718"; size: 11; color: Theme.accent }
                        SettingsText { Layout.fillWidth: true; text: modelData; font.bold: true; color: Theme.textPrimary; elide: Text.ElideRight }
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 6; color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE70E"; size: 9; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.movePinnedTrayApp(modelData, -1) }
                        }
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 6; color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE70D"; size: 9; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.movePinnedTrayApp(modelData, 1) }
                        }
                        StyledRect {
                            Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 6; color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE711"; size: 9; color: Theme.error }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.togglePinTrayApp(modelData) }
                        }
                    }
                }
            }

            SettingsText {
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
                text: "Tip: Hold Alt + Click any tray icon on the bar or popup to Pin / Unpin"
                color: Theme.accent
                opacity: 0.90
            }

            SettingsText {
                text: "ACTIVE WINDOWS SYSTEM TRAY ICONS"
                wrapMode: Text.WordWrap
                Layout.fillWidth: true
                level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary
            }

            ListView {
                id: tab2List
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 4
                model: Core.trayApps

                SettingsText {
                    anchors.centerIn: parent
                    visible: parent.count === 0
                    text: "No active system tray icons registered yet"
                    color: Theme.textSecondary
                }

                delegate: StyledRect {
                    required property var modelData
                    width: ListView.view.width
                    height: 38
                    radius: 8
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

                    RowLayout {
                        anchors.fill: parent; anchors.leftMargin: 9; anchors.rightMargin: 8; spacing: 8
                        Image {
                            Layout.preferredWidth: 18; Layout.preferredHeight: 18
                            sourceSize.width: 24; sourceSize.height: 24
                            smooth: true
                            cache: false
                            source: root.resolveTrayIcon(modelData)
                        }
                        Column {
                            Layout.fillWidth: true
                            SettingsText { width: parent.width; text: modelData.name; font.bold: true; color: Theme.textPrimary; elide: Text.ElideRight }
                            SettingsText { width: parent.width; text: modelData.app_key; color: Theme.textSecondary; elide: Text.ElideRight }
                        }
                        StyledRect {
                            Layout.preferredWidth: 56; Layout.preferredHeight: 24; radius: 6
                            color: modelData.pinned ? Theme.accent : Theme.surfaceContainerHigh
                            SettingsText {
                                anchors.centerIn: parent
                                text: modelData.pinned ? "Pinned" : "Pin"
                                font.bold: true
                                color: modelData.pinned ? Theme.textOnAccent : Theme.textPrimary
                            }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.togglePinTrayApp(modelData.app_key) }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab2Loader; objectName: "settingsTab2Loader"; Layout.fillWidth: true; Layout.fillHeight: true; active: root.currentTab === 2 || item !== null; visible: root.currentTab === 2; sourceComponent: tab2Component }

        // =================================================================
        // TAB 3: LYRICS ENGINE, CACHE, MANUAL .LRC, VISUAL & PER-SCRIPT FONTS
        // =================================================================
        Component {
            id: tab3Component
            Flickable {
            id: tab3Flick
            clip: true
            contentWidth: width
            contentHeight: lyricsSettingsCol.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: lyricsSettingsCol
                width: parent.width
                spacing: 7

                // Live Preview Box
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(54, lyricsPreview.implicitHeight + 8)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

                    Column {
                        id: lyricsPreview
                        anchors.centerIn: parent
                        width: parent.width - 16
                        spacing: 2
                        Text {
                            width: parent.width
                            horizontalAlignment: (root.lyrCfg.alignment === "center") ? Text.AlignHCenter : ((root.lyrCfg.alignment === "right") ? Text.AlignRight : Text.AlignLeft)
                            text: Core.lyricsCurrentLine.length > 0 ? Core.lyricsCurrentLine : "夜に駆ける • Preview Lyrics"
                            font.family: root.lyrCfg.font_japanese || "Resource Han Rounded J"
                            font.pixelSize: Math.min(20, root.lyrCfg.active_font_size || 16)
                            font.bold: true
                            color: Theme.textPrimary
                            elide: Text.ElideRight
                        }
                        SettingsText {
                            width: parent.width
                            horizontalAlignment: (root.lyrCfg.alignment === "center") ? Text.AlignHCenter : ((root.lyrCfg.alignment === "right") ? Text.AlignRight : Text.AlignLeft)
                            text: "Source: " + (Core.lyricsSource || "Waiting") + " (" + (Core.lyricsOrigin || "-") + ") • Cache: " + Core.lyricsCacheCount + " files"
                            color: Theme.accent
                            elide: Text.ElideRight
                        }
                    }
                }

                // Cache & Manual .lrc Management Card
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(112, cacheRows.implicitHeight + 18)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)

                    ColumnLayout {
                        id: cacheRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { text: "Local Disk Cache"; font.bold: true; color: Theme.textPrimary; Layout.fillWidth: true }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                readonly property bool cOn: root.lyrCfg.cache_enabled === undefined ? true : !!root.lyrCfg.cache_enabled
                                color: cOn ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter
                                    x: parent.cOn ? (parent.width - width - 3) : 3
                                    color: parent.cOn ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ cache_enabled: !parent.cOn }) }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 26; radius: 7; color: Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Refresh Song"; font.bold: true; color: Theme.textPrimary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshLyrics() }
                            }
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 26; radius: 7; color: Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Clear Cache"; color: Theme.warning }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.clearLyricsCache() }
                            }
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 26; radius: 7; color: Theme.accent
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Manual .lrc"; font.bold: true; color: Theme.textOnAccent }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.openManualLyricsDir() }
                            }
                        }

                        // Quick Import `.lrc` file path for current song
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 26; radius: 6; color: Theme.surfaceContainerHigh
                                TextInput {
                                    id: manualLrcPathInput
                                    anchors.fill: parent; anchors.leftMargin: 7; anchors.rightMargin: 7
                                    verticalAlignment: TextInput.AlignVCenter
                                    text: root.manualLyricsPathDraft
                                    onTextEdited: root.manualLyricsPathDraft = text
                                    font.family: SettingsFonts.body; font.pixelSize: SettingsFonts.bodySize; color: Theme.textPrimary; clip: true
                                    onAccepted: {
                                        if (text.trim().length > 0) {
                                            Core.importManualLyrics(text.trim())
                                            root.manualLyricsPathDraft = ""
                                        }
                                    }
                                    SettingsText {
                                        anchors.verticalCenter: parent.verticalCenter
                                        text: "Paste .lrc path to link to current song..."
                                        color: Theme.textSecondary; opacity: 0.65
                                        visible: manualLrcPathInput.text.length === 0
                                    }
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 52; Layout.preferredHeight: 26; radius: 6; color: Theme.accent
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Link"; font.bold: true; color: Theme.textOnAccent }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        if (manualLrcPathInput.text.trim().length > 0) {
                                            Core.importManualLyrics(manualLrcPathInput.text.trim())
                                            root.manualLyricsPathDraft = ""
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Lyrics Pill Layer Mode (Lock on Top / Normal Click-to-Show / Stay on Desktop!)
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(62, layerRows.implicitHeight + 16); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: layerRows
                        anchors.fill: parent; anchors.margins: 8; spacing: 5
                        SettingsText { text: "LYRICS PILL LAYER MODE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 4
                            Repeater {
                                model: [
                                    { id: "always_on_top", label: "Lock on Top" },
                                    { id: "normal", label: "Normal (Click)" },
                                    { id: "desktop", label: "Stay on Desktop" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 25; radius: 6
                                    readonly property bool active: (root.lyrCfg.layer_mode || "always_on_top") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ layer_mode: modelData.id }) }
                                }
                            }
                        }
                    }
                }

                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(154, lyricsPlacementRows.implicitHeight + 16)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: lyricsPlacementRows
                        anchors.fill: parent
                        anchors.margins: 8
                        spacing: 6
                        readonly property string lyrPos: root.presentationValue("lyrics_position", "top_left")
                        readonly property bool hasHorizOffset: lyrPos.endsWith("_left") || lyrPos.endsWith("_right")
                        readonly property bool hasVertOffset: lyrPos.startsWith("top_") || lyrPos.startsWith("bottom_")
                        readonly property bool showFullscreenHide: (root.lyrCfg.layer_mode || "always_on_top") === "always_on_top" && !!root.lyrCfg.click_through
                        readonly property var lyrOffsetsMap: root.presentationValue("lyrics_offsets", ({})) || ({})
                        readonly property var currentPosOffsets: {
                            const pair = lyrOffsetsMap[lyrPos]
                            if (pair && pair.length >= 2) return [Number(pair[0]) || 0, Number(pair[1]) || 0]
                            return [0, 0]
                        }
                        function setPosOffset(axisIdx, val) {
                            let nextMap = {}
                            const src = lyrOffsetsMap || {}
                            for (const k in src) {
                                if (src[k] && src[k].length >= 2) nextMap[k] = [Number(src[k][0]) || 0, Number(src[k][1]) || 0]
                            }
                            let cur = nextMap[lyrPos] ? [nextMap[lyrPos][0], nextMap[lyrPos][1]] : [0, 0]
                            cur[axisIdx] = Math.max(0, Math.min(600, Math.round(val)))
                            nextMap[lyrPos] = cur
                            root.patchPresentation("lyrics_offsets", nextMap)
                        }
                        SettingsText { text: "LYRICS PILL POSITION"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        GridLayout {
                            Layout.fillWidth: true
                            columns: 3
                            rowSpacing: 4
                            columnSpacing: 4
                            Repeater {
                                model: [
                                    { id: "top_left", label: "Top left" }, { id: "top_center", label: "Top center" }, { id: "top_right", label: "Top right" },
                                    { id: "center_left", label: "Middle left" }, null, { id: "center_right", label: "Middle right" },
                                    { id: "bottom_left", label: "Bottom left" }, { id: "bottom_center", label: "Bottom center" }, { id: "bottom_right", label: "Bottom right" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 28
                                    radius: 6
                                    opacity: modelData ? 1.0 : 0.0
                                    readonly property bool active: modelData && lyricsPlacementRows.lyrPos === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData ? modelData.label : ""; font.pixelSize: 11; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; enabled: !!modelData; cursorShape: Qt.PointingHandCursor; onClicked: if (modelData) root.patchPresentation("lyrics_position", modelData.id) }
                                }
                            }
                        }
                        // Per-position Dynamic Offset Slider(s): 1 slider for edge-center, 2 (Horizontal + Vertical) for corners.
                        ColumnLayout {
                            visible: lyricsPlacementRows.hasHorizOffset
                            Layout.fillWidth: true
                            spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                SettingsText {
                                    Layout.fillWidth: true
                                    text: lyricsPlacementRows.lyrPos.endsWith("_left")
                                          ? (lyricsPlacementRows.hasVertOffset ? "Horizontal offset (Right)" : "Move right")
                                          : (lyricsPlacementRows.hasVertOffset ? "Horizontal offset (Left)" : "Move left")
                                    color: Theme.textPrimary
                                }
                                SettingsText {
                                    text: Math.round(lyrOffsetXSlider.liveValue) + " px"
                                    font.bold: true
                                    color: Theme.accent
                                }
                            }
                            FluentSlider {
                                id: lyrOffsetXSlider
                                Layout.fillWidth: true
                                Layout.preferredHeight: 22
                                from: 0
                                to: 500
                                wheelStep: 5
                                value: lyricsPlacementRows.currentPosOffsets[0]
                                onValueEdited: function(val) { lyricsPlacementRows.setPosOffset(0, val) }
                            }
                        }
                        ColumnLayout {
                            visible: lyricsPlacementRows.hasVertOffset
                            Layout.fillWidth: true
                            spacing: 2
                            RowLayout {
                                Layout.fillWidth: true
                                SettingsText {
                                    Layout.fillWidth: true
                                    text: lyricsPlacementRows.lyrPos.startsWith("top_")
                                          ? (lyricsPlacementRows.hasHorizOffset ? "Vertical offset (Down)" : "Move down")
                                          : (lyricsPlacementRows.hasHorizOffset ? "Vertical offset (Up)" : "Move up")
                                    color: Theme.textPrimary
                                }
                                SettingsText {
                                    text: Math.round(lyrOffsetYSlider.liveValue) + " px"
                                    font.bold: true
                                    color: Theme.accent
                                }
                            }
                            FluentSlider {
                                id: lyrOffsetYSlider
                                Layout.fillWidth: true
                                Layout.preferredHeight: 22
                                from: 0
                                to: 500
                                wheelStep: 5
                                value: lyricsPlacementRows.currentPosOffsets[1]
                                onValueEdited: function(val) { lyricsPlacementRows.setPosOffset(1, val) }
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { Layout.fillWidth: true; text: "Avoid open drawers"; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                readonly property bool on: !!root.presentationValue("lyrics_avoid_drawers", true)
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchPresentation("lyrics_avoid_drawers", !parent.on) }
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { Layout.fillWidth: true; text: "Click through"; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                readonly property bool on: !!root.lyrCfg.click_through
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ click_through: !parent.on }) }
                            }
                        }
                        RowLayout {
                            visible: lyricsPlacementRows.showFullscreenHide
                            Layout.fillWidth: true
                            Column {
                                Layout.fillWidth: true
                                SettingsText { text: "Hide in fullscreen apps/games"; color: Theme.textPrimary }
                                SettingsText { text: "Hides on true fullscreen (not maximized windows)"; font.pixelSize: 10; color: Theme.textSecondary }
                            }
                            StyledRect {
                                Layout.preferredWidth: 38; Layout.preferredHeight: 20; radius: 10
                                readonly property bool on: !!root.lyrCfg.hide_in_fullscreen
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 14; height: 14; radius: 7; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ hide_in_fullscreen: !parent.on }) }
                            }
                        }
                    }
                }

                // Language Priority (Original Default!)
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(58, languageRows.implicitHeight + 16); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: languageRows
                        anchors.fill: parent; anchors.margins: 8; spacing: 5
                        SettingsText { text: "LANGUAGE PRIORITY"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 4
                            Repeater {
                                model: [
                                    { id: "original", label: "Original" },
                                    { id: "romanized", label: "Romanized" },
                                    { id: "translation", label: "Trans" },
                                    { id: "original_translation", label: "Orig+Tr" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 24; radius: 6
                                    readonly property bool active: (root.lyrCfg.language_mode || "original") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ language_mode: modelData.id }) }
                                }
                            }
                        }
                    }
                }

                // Visual Style & Animation Card
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(162, animationRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: animationRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6

                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            SettingsText { text: "ANIMATION"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                            Repeater {
                                model: [
                                    { id: "scroll", label: "Scroll" },
                                    { id: "fade", label: "Fade" },
                                    { id: "slide", label: "Slide" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.preferredWidth: 46 + Math.max(0, SettingsFonts.bodySize - 10) * 3; Layout.preferredHeight: 22; radius: 6
                                    readonly property bool active: (root.lyrCfg.animation_style || "scroll") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.label; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ animation_style: modelData.id }) }
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            SettingsText { text: "Karaoke Sweep"; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 34; Layout.preferredHeight: 18; radius: 9
                                readonly property bool kOn: root.lyrCfg.karaoke_enabled === undefined ? true : !!root.lyrCfg.karaoke_enabled
                                color: kOn ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter; x: parent.kOn ? (parent.width - width - 3) : 3; color: parent.kOn ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ karaoke_enabled: !parent.kOn }) }
                            }
                            SettingsText { Layout.leftMargin: 19; text: "Align:"; color: Theme.textSecondary }
                            Repeater {
                                model: [ { id: "left", l: "L" }, { id: "center", l: "C" }, { id: "right", l: "R" } ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.preferredWidth: 22; Layout.preferredHeight: 20; radius: 5
                                    readonly property bool active: (root.lyrCfg.alignment || "left") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.l; font.bold: true; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchLyrics({ alignment: modelData.id }) }
                                }
                            }
                        }

                        // Pill Size (Top Bar Widget!) + Karaoke Offset (ms)
                        StepperGrid {
                            NumberStepper {
                                label: "Pill"; widestValue: "26px"
                                valueText: (root.lyrCfg.pill_font_size || 14) + "px"
                                onDecrease: root.patchLyrics({ pill_font_size: Math.max(10, (root.lyrCfg.pill_font_size || 14) - 1) })
                                onIncrease: root.patchLyrics({ pill_font_size: Math.min(26, (root.lyrCfg.pill_font_size || 14) + 1) })
                            }
                            NumberStepper {
                                label: "Sync"; widestValue: "+2000ms"
                                valueText: ((root.lyrCfg.karaoke_offset_ms || 0) >= 0 ? "+" : "") + (root.lyrCfg.karaoke_offset_ms || 0) + "ms"
                                onDecrease: root.patchLyrics({ karaoke_offset_ms: Math.max(-2000, (root.lyrCfg.karaoke_offset_ms || 0) - 100) })
                                onIncrease: root.patchLyrics({ karaoke_offset_ms: Math.min(2000, (root.lyrCfg.karaoke_offset_ms || 0) + 100) })
                            }
                            NumberStepper {
                                label: "Tab"; widestValue: "22/28"
                                valueText: (root.lyrCfg.font_size || 13) + "/" + (root.lyrCfg.active_font_size || 16)
                                onDecrease: root.patchLyrics({ font_size: Math.max(10, (root.lyrCfg.font_size || 13) - 1), active_font_size: Math.max(12, (root.lyrCfg.active_font_size || 16) - 1) })
                                onIncrease: root.patchLyrics({ font_size: Math.min(22, (root.lyrCfg.font_size || 13) + 1), active_font_size: Math.min(28, (root.lyrCfg.active_font_size || 16) + 1) })
                            }
                            NumberStepper {
                                label: "Spc"; widestValue: "26"
                                valueText: String(root.lyrCfg.line_spacing || 12)
                                onDecrease: root.patchLyrics({ line_spacing: Math.max(4, (root.lyrCfg.line_spacing || 12) - 2) })
                                onIncrease: root.patchLyrics({ line_spacing: Math.min(26, (root.lyrCfg.line_spacing || 12) + 2) })
                            }
                            NumberStepper {
                                label: "Transition"; widestValue: "600ms"
                                valueText: (root.lyrCfg.animation_duration_ms || 240) + "ms"
                                onDecrease: root.patchLyrics({ animation_duration_ms: Math.max(100, (root.lyrCfg.animation_duration_ms || 240) - 40) })
                                onIncrease: root.patchLyrics({ animation_duration_ms: Math.min(600, (root.lyrCfg.animation_duration_ms || 240) + 40) })
                            }
                        }
                    }
                }

                // Per-Script Custom Fonts Card (Japanese / Chinese / Korean / Cyrillic / Default)
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(164, scriptRows.implicitHeight + 18)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)

                    ColumnLayout {
                        id: scriptRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 5
                        SettingsText { Layout.fillWidth: true; wrapMode: Text.WordWrap; text: "CUSTOM FONTS BY SCRIPT (ENTER TO APPLY)"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }

                        Repeater {
                            model: [
                                { key: "font_japanese", label: "Japanese", def: "Resource Han Rounded J" },
                                { key: "font_chinese", label: "Chinese", def: "Microsoft YaHei UI" },
                                { key: "font_korean", label: "Korean", def: "Malgun Gothic" },
                                { key: "font_cyrillic", label: "Cyrillic", def: "Segoe UI" },
                                { key: "font_default", label: "Default", def: "Segoe UI" }
                            ]
                            delegate: RowLayout {
                                required property var modelData
                                Layout.fillWidth: true
                                spacing: 6
                                SettingsText { Layout.preferredWidth: 58 + Math.max(0, SettingsFonts.bodySize - 10) * 5; text: modelData.label; font.bold: true; color: Theme.textSecondary }
                                StyledRect {
                                    Layout.fillWidth: true; Layout.preferredHeight: 23; radius: 6; color: Theme.surfaceContainerHigh
                                    TextInput {
                                        anchors.fill: parent; anchors.leftMargin: 7; anchors.rightMargin: 7
                                        verticalAlignment: TextInput.AlignVCenter
                                        font.family: SettingsFonts.body; font.pixelSize: SettingsFonts.bodySize; color: Theme.textPrimary; clip: true
                                        text: root.lyrCfg[modelData.key] || modelData.def
                                        onAccepted: {
                                            let p = {}
                                            p[modelData.key] = text.trim() || modelData.def
                                            root.patchLyrics(p)
                                            focus = false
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
        Loader { id: tab3Loader; objectName: "settingsTab3Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 3; active: visible; sourceComponent: tab3Component }

        // =================================================================
        // TAB 4: CRYPTO WATCHLIST MANAGER
        // =================================================================
        Component {
            id: tab4Component
            ColumnLayout {
            id: tab4Page
            readonly property Flickable scrollTarget: tab4List
            spacing: 8

            function submitCoin() {
                const query = coinInput.text.trim()
                if (query.length > 0) {
                    Core.addCryptoCoin(query)
                    coinInput.text = ""
                }
            }

            RowLayout {
                Layout.fillWidth: true; spacing: 6
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: 36; radius: 9
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.92)
                    border.width: coinInput.activeFocus ? 1.5 : 1
                    border.color: coinInput.activeFocus ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.4)

                    TextInput {
                        id: coinInput
                        objectName: "settingsCoinInput"
                        anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                        verticalAlignment: TextInput.AlignVCenter
                        font.family: SettingsFonts.body; font.pixelSize: SettingsFonts.bodySize; color: Theme.textPrimary; selectionColor: Theme.accent; clip: true
                        onAccepted: tab4Page.submitCoin()
                        SettingsText {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "Add coin (e.g. solana, eth, doge, pepe)..."
                            color: Theme.textSecondary; opacity: 0.65
                            visible: coinInput.text.length === 0
                        }
                    }
                }
                StyledRect {
                    Layout.preferredWidth: 58; Layout.preferredHeight: 36; radius: 9; color: Theme.accent
                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "+ Add"; font.bold: true; color: Theme.textOnAccent }
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: tab4Page.submitCoin() }
                }
            }

            StyledRect {
                Layout.fillWidth: true; Layout.preferredHeight: 38; radius: 9
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                RowLayout {
                    anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                    SettingsText { Layout.fillWidth: true; text: "Display Currency"; font.bold: true; color: Theme.textPrimary }
                    StyledRect {
                        Layout.preferredWidth: 64; Layout.preferredHeight: 24; radius: 7; color: Theme.accent
                        SettingsText {
                            anchors.centerIn: parent
                            text: (Core.crypto && Core.crypto.currency) ? Core.crypto.currency.toUpperCase() : "IDR"
                            font.bold: true; color: Theme.textOnAccent
                        }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.toggleCryptoCurrency() }
                    }
                }
            }

            ListView {
                id: tab4List
                Layout.fillWidth: true; Layout.fillHeight: true; clip: true; spacing: 5
                model: Core.configuredCryptoCoins
                delegate: StyledRect {
                    required property string modelData
                    width: ListView.view.width; height: 38; radius: 9
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
                    RowLayout {
                        anchors.fill: parent; anchors.leftMargin: 11; anchors.rightMargin: 8; spacing: 8
                        FluentIcon { glyph: "\uE9D2"; size: 13; color: Theme.accent }
                        SettingsText { Layout.fillWidth: true; text: modelData; font.bold: true; color: Theme.textPrimary; elide: Text.ElideRight }
                        StyledRect {
                            visible: Core.configuredCryptoCoins.length > 1
                            Layout.preferredWidth: 26; Layout.preferredHeight: 24; radius: 6
                            color: delCoinMa.containsMouse ? Theme.error : Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE711"; size: 9; color: delCoinMa.containsMouse ? Theme.background : Theme.textSecondary }
                            MouseArea { id: delCoinMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.removeCryptoCoin(modelData) }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab4Loader; objectName: "settingsTab4Loader"; Layout.fillWidth: true; Layout.fillHeight: true; active: root.currentTab === 4 || item !== null; visible: root.currentTab === 4; sourceComponent: tab4Component }

        // =================================================================
        // TAB 5: AUDIO VISUALIZER CUSTOMIZATION + LIVE PREVIEW (#5)
        // =================================================================
        Component {
            id: tab5Component
            Flickable {
            id: tab5Flick
            clip: true
            contentWidth: width
            contentHeight: vizSettingsCol.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: vizSettingsCol
                width: parent.width
                spacing: 7

                // Live Preview Box
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 74
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)
                    clip: true

                    AudioVisualizerCanvas {
                        anchors.fill: parent
                        anchors.margins: 8
                        previewMode: true
                        barsData: Core.spectrumBars
                    }
                }

                // 6 Visual Styles
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(82, vizStyleRows.implicitHeight + 16); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: vizStyleRows
                        anchors.fill: parent; anchors.margins: 8; spacing: 5
                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { text: "VISUAL STYLE"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                            StyledRect {
                                Layout.preferredWidth: 50; Layout.preferredHeight: 20; radius: 5; color: Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Reset"; color: Theme.textSecondary }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.updateVisualizerConfig({
                                        style: "rounded", bar_count: 20, max_height: 44, bar_width: 5,
                                        spacing: 3, corner_radius: 3, speed_ms: 48, sensitivity: 1.15,
                                        smoothing: 0.45, color_hex: "", secondary_color_hex: "", bg_opacity: 0.55
                                    })
                                }
                            }
                        }
                        GridLayout {
                            Layout.fillWidth: true; columns: 3; rowSpacing: 4; columnSpacing: 4
                            Repeater {
                                model: [
                                    { id: "classic", lbl: "Classic Bars" },
                                    { id: "rounded", lbl: "Rounded" },
                                    { id: "waveform", lbl: "Waveform" },
                                    { id: "circular", lbl: "Circular" },
                                    { id: "minimal", lbl: "Minimal" },
                                    { id: "gradient", lbl: "Gradient" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 22; radius: 6
                                    readonly property bool active: (root.vizCfg.style || "rounded") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.lbl; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchVisualizer({ style: modelData.id }) }
                                }
                            }
                        }
                    }
                }

                // Geometry & Dynamics Steppers
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(162, dynamicsRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: dynamicsRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6

                        StepperGrid {
                            NumberStepper {
                                label: "Bars"; widestValue: "40"
                                valueText: String(root.vizCfg.bar_count || 20)
                                onDecrease: root.patchVisualizer({ bar_count: Math.max(8, (root.vizCfg.bar_count || 20) - 2) })
                                onIncrease: root.patchVisualizer({ bar_count: Math.min(40, (root.vizCfg.bar_count || 20) + 2) })
                            }
                            NumberStepper {
                                label: "H"; widestValue: "82px"
                                valueText: (root.vizCfg.max_height || 44) + "px"
                                onDecrease: root.patchVisualizer({ max_height: Math.max(24, (root.vizCfg.max_height || 44) - 4) })
                                onIncrease: root.patchVisualizer({ max_height: Math.min(82, (root.vizCfg.max_height || 44) + 4) })
                            }
                            NumberStepper {
                                label: "Width"; widestValue: "12"
                                valueText: String(root.vizCfg.bar_width || 5)
                                onDecrease: root.patchVisualizer({ bar_width: Math.max(2, (root.vizCfg.bar_width || 5) - 1) })
                                onIncrease: root.patchVisualizer({ bar_width: Math.min(12, (root.vizCfg.bar_width || 5) + 1) })
                            }
                            NumberStepper {
                                label: "Gap"; widestValue: "10"
                                valueText: String(root.vizCfg.spacing || 3)
                                onDecrease: root.patchVisualizer({ spacing: Math.max(1, (root.vizCfg.spacing || 3) - 1) })
                                onIncrease: root.patchVisualizer({ spacing: Math.min(10, (root.vizCfg.spacing || 3) + 1) })
                            }
                            NumberStepper {
                                label: "Radius"; widestValue: "8"
                                valueText: String(root.vizCfg.corner_radius === undefined ? 3 : root.vizCfg.corner_radius)
                                onDecrease: root.patchVisualizer({ corner_radius: Math.max(0, (root.vizCfg.corner_radius === undefined ? 3 : root.vizCfg.corner_radius) - 1) })
                                onIncrease: root.patchVisualizer({ corner_radius: Math.min(8, (root.vizCfg.corner_radius === undefined ? 3 : root.vizCfg.corner_radius) + 1) })
                            }
                            NumberStepper {
                                label: "Alpha"; widestValue: "100%"
                                valueText: Math.round((root.vizCfg.bg_opacity === undefined ? 0.55 : root.vizCfg.bg_opacity) * 100) + "%"
                                onDecrease: root.patchVisualizer({ bg_opacity: Math.max(0.15, Number(((root.vizCfg.bg_opacity === undefined ? 0.55 : root.vizCfg.bg_opacity) - 0.1).toFixed(2))) })
                                onIncrease: root.patchVisualizer({ bg_opacity: Math.min(1.0, Number(((root.vizCfg.bg_opacity === undefined ? 0.55 : root.vizCfg.bg_opacity) + 0.1).toFixed(2))) })
                            }
                            NumberStepper {
                                label: "Sens"; widestValue: "2.5x"
                                valueText: Number(root.vizCfg.sensitivity || 1.15).toFixed(1) + "x"
                                onDecrease: root.patchVisualizer({ sensitivity: Math.max(0.4, Number(((root.vizCfg.sensitivity || 1.15) - 0.15).toFixed(2))) })
                                onIncrease: root.patchVisualizer({ sensitivity: Math.min(2.5, Number(((root.vizCfg.sensitivity || 1.15) + 0.15).toFixed(2))) })
                            }
                            NumberStepper {
                                label: "Smooth"; widestValue: "90%"
                                valueText: Math.round((root.vizCfg.smoothing || 0.45) * 100) + "%"
                                onDecrease: root.patchVisualizer({ smoothing: Math.max(0.1, Number(((root.vizCfg.smoothing || 0.45) - 0.1).toFixed(2))) })
                                onIncrease: root.patchVisualizer({ smoothing: Math.min(0.85, Number(((root.vizCfg.smoothing || 0.45) + 0.1).toFixed(2))) })
                            }
                        }

                        // Color Presets (Theme Accent / Neon Cyan / Sakura / Gold)
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            SettingsText { text: "Color:"; color: Theme.textSecondary }
                            Repeater {
                                model: [
                                    { lbl: "Auto", c1: "", c2: "" },
                                    { lbl: "Cyan", c1: "#64D2FF", c2: "#A8C7FA" },
                                    { lbl: "Sakura", c1: "#F38BA8", c2: "#CBA6F7" },
                                    { lbl: "Mint", c1: "#A6E3A1", c2: "#94E2D5" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 22; radius: 6
                                    readonly property bool active: (root.vizCfg.color_hex || "") === modelData.c1
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.lbl; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchVisualizer({ color_hex: modelData.c1, secondary_color_hex: modelData.c2 }) }
                                }
                            }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab5Loader; objectName: "settingsTab5Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 5; active: root.currentTab === 5 || item !== null; sourceComponent: tab5Component }

        // =================================================================
        // TAB 6: GLOBAL HOTKEYS & MODE-2 WIN-KEY INTEGRATION (#6)
        // =================================================================
        Component {
            id: tab6Component
            Flickable {
            id: tab6Flick
            clip: true
            contentWidth: width
            contentHeight: hkSettingsCol.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: hkSettingsCol
                width: parent.width
                spacing: 7

                // Master Enable + Mode-2 Win-Key Takeover + Single Win Target + Gaming Safe Policy
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(162, hotkeyRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: hotkeyRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 7

                        RowLayout {
                            Layout.fillWidth: true
                            SettingsText { text: "Enable Global Hotkeys"; font.bold: true; color: Theme.textPrimary; Layout.fillWidth: true }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                readonly property bool on: root.hkCfg.enabled === undefined ? true : !!root.hkCfg.enabled
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchHotkeys({ enabled: !parent.on }) }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Column {
                                Layout.fillWidth: true
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Win-Key Takeover (Mode 2 Only)"; font.bold: true; color: Theme.textPrimary }
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Win+A/B/N/S & bare Win (Win+Shift+S preserved!)"; color: Theme.textSecondary }
                            }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                readonly property bool on: !!root.hkCfg.win_key_takeover_in_replacement
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchHotkeys({ win_key_takeover_in_replacement: !parent.on }) }
                            }
                        }

                        // Configurable Target for Single Win-Key Tap (Top Drawer / Launchpad / App Search)
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            opacity: !!root.hkCfg.win_key_takeover_in_replacement ? 1.0 : 0.45
                            SettingsText { text: "Single Win Key Opens:"; font.bold: true; color: Theme.textSecondary }
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Repeater {
                                    model: [
                                        { id: "home", label: "Top Drawer" },
                                        { id: "launchpad", label: "Launchpad" },
                                        { id: "launcher", label: "App Search" }
                                    ]
                                    delegate: StyledRect {
                                        required property var modelData
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 24
                                        radius: 7
                                        readonly property bool sel: (root.hkCfg.win_key_action || "home") === modelData.id
                                        color: sel ? Theme.accent : Theme.surfaceContainerHigh
                                        SettingsText {
                                            anchors.centerIn: parent
                                            text: modelData.label
                                            font.bold: sel
                                            color: sel ? Theme.textOnAccent : Theme.textPrimary
                                        }
                                        MouseArea {
                                            anchors.fill: parent
                                            cursorShape: Qt.PointingHandCursor
                                            onClicked: root.patchHotkeys({ win_key_action: modelData.id })
                                        }
                                    }
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Column {
                                Layout.fillWidth: true
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Pause Win Takeover in D3D Fullscreen Games"; color: Theme.textPrimary }
                                SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: "Videos stay active; turn OFF to also use Win key inside D3D games"; color: Theme.textSecondary }
                            }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                readonly property bool on: root.hkCfg.disable_in_games === undefined ? true : !!root.hkCfg.disable_in_games
                                color: on ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle { width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter; x: parent.on ? (parent.width - width - 3) : 3; color: parent.on ? Theme.textOnAccent : Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchHotkeys({ disable_in_games: !parent.on }) }
                            }
                        }
                    }
                }

                // Editable Shortcut Rows (Press Enter to apply live!)
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(250, shortcutRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: shortcutRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6
                        SettingsText { text: "SHORTCUTS (PRESS ENTER TO APPLY)"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }

                        Repeater {
                            model: root.globalShortcutItems
                            delegate: RowLayout {
                                required property var modelData
                                readonly property var st: root.hotkeyStatusFor(modelData.action)
                                Layout.fillWidth: true
                                spacing: 6
                                Column {
                                    Layout.preferredWidth: 104 + Math.max(0, SettingsFonts.bodySize - 10) * 9
                                    SettingsText { width: parent.width; wrapMode: Text.WordWrap; text: modelData.label; font.bold: true; color: Theme.textPrimary }
                                    SettingsText {
                                        text: st ? st.note : ""
                                        color: (st && st.active) ? Theme.positive : Theme.warning
                                        elide: Text.ElideRight
                                        width: parent.width
                                    }
                                }
                                StyledRect {
                                    Layout.fillWidth: true; Layout.preferredHeight: 26; radius: 6; color: Theme.surfaceContainerHigh
                                    TextInput {
                                        anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8
                                        verticalAlignment: TextInput.AlignVCenter
                                        font.family: SettingsFonts.body; font.pixelSize: SettingsFonts.bodySize; font.bold: true; color: Theme.textPrimary; clip: true
                                        text: root.hkCfg[modelData.key] || modelData.def
                                        onActiveFocusChanged: {
                                            if (activeFocus)
                                                text = root.hkCfg[modelData.key] || modelData.def
                                        }
                                        onAccepted: {
                                            let p = {}
                                            p[modelData.key] = text.trim() || modelData.def
                                            root.patchHotkeys(p)
                                            focus = false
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
        Loader { id: tab6Loader; objectName: "settingsTab6Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 6; active: root.currentTab === 6 || item !== null; sourceComponent: tab6Component }

        // =================================================================
        // TAB 7: WALLPAPER SWITCHER & TRANSITIONS (#7)
        // =================================================================
        Component {
            id: tab7Component
            Flickable {
            id: tab7Flick
            clip: true
            contentWidth: width
            contentHeight: wpSettingsCol.implicitHeight
            boundsBehavior: Flickable.StopAtBounds

            ColumnLayout {
                id: wpSettingsCol
                width: parent.width
                spacing: 7

                // Folder Selector + Quick Switch Buttons
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(112, folderRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: folderRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6
                        SettingsText { text: "WALLPAPER FOLDER"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 6; color: Theme.surfaceContainerHigh
                                SettingsText {
                                    anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8
                                    verticalAlignment: Text.AlignVCenter
                                    text: (Core.wallpapers && Core.wallpapers.folder) ? Core.wallpapers.folder : "Not set"
                                    color: Theme.textPrimary; elide: Text.ElideMiddle
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 64 + Math.max(0, SettingsFonts.bodySize - 10) * 5; Layout.preferredHeight: 28; radius: 6; color: Theme.accent
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Browse"; font.bold: true; color: Theme.textOnAccent }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        const dir = WinSurface.pickFolderDialog("Select Wallpaper Folder")
                                        if (dir && dir.length > 0) Core.setWallpaperFolder(dir)
                                    }
                                }
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 5
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 7; color: Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Prev"; color: Theme.textPrimary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.cycleWallpaper(-1) }
                            }
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 7; color: Theme.accent
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Random"; font.bold: true; color: Theme.textOnAccent }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.randomWallpaper() }
                            }
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 28; radius: 7; color: Theme.surfaceContainerHigh
                                SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: "Next"; color: Theme.textPrimary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.cycleWallpaper(1) }
                            }
                        }
                    }
                }

                // Transition Animation Style & Duration (Full YASB + GPU Shader Modes!)
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(162, transitionRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: transitionRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 6
                        SettingsText { text: "TRANSITION ANIMATION (GPU SHADER)"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        GridLayout {
                            Layout.fillWidth: true
                            columns: 3
                            columnSpacing: 4
                            rowSpacing: 4
                            Repeater {
                                model: [
                                    { id: "crossfade", lbl: "Crossfade" },
                                    { id: "fade", lbl: "Fade" },
                                    { id: "slide", lbl: "Slide" },
                                    { id: "slide_top", lbl: "Slide Top" },
                                    { id: "zoom", lbl: "Zoom" },
                                    { id: "circle", lbl: "Circle" },
                                    { id: "diamond", lbl: "Diamond" },
                                    { id: "split", lbl: "Split" },
                                    { id: "none", lbl: "Off" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 24; radius: 6
                                    readonly property bool active: (root.wpCfg.transition_style || "crossfade") === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.lbl; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchWallpaper({ transition_style: modelData.id }) }
                                }
                            }
                        }
                        StepperGrid {
                            NumberStepper {
                                label: "Duration"; widestValue: "1200ms"
                                valueText: (root.wpCfg.transition_duration_ms || 480) + "ms"
                                onDecrease: root.patchWallpaper({ transition_duration_ms: Math.max(180, (root.wpCfg.transition_duration_ms || 480) - 80) })
                                onIncrease: root.patchWallpaper({ transition_duration_ms: Math.min(1200, (root.wpCfg.transition_duration_ms || 480) + 80) })
                            }
                        }
                    }
                }

                // Auto-Rotate Interval
                StyledRect {
                    Layout.fillWidth: true; Layout.preferredHeight: Math.max(62, rotateRows.implicitHeight + 18); radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    ColumnLayout {
                        id: rotateRows
                        anchors.fill: parent; anchors.margins: 9; spacing: 5
                        SettingsText { text: "AUTO-ROTATE INTERVAL"; level: SettingsText.Subheader; font.bold: true; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 4
                            Repeater {
                                model: [
                                    { m: 0, lbl: "Off" },
                                    { m: 5, lbl: "5m" },
                                    { m: 15, lbl: "15m" },
                                    { m: 30, lbl: "30m" },
                                    { m: 60, lbl: "1h" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true; Layout.preferredHeight: 24; radius: 6
                                    readonly property bool active: (root.wpCfg.auto_interval_mins || 0) === modelData.m
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    SettingsText { anchors.centerIn: parent; width: parent.width - 6; horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight; text: modelData.lbl; font.bold: active; color: active ? Theme.textOnAccent : Theme.textPrimary }
                                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.patchWallpaper({ auto_interval_mins: modelData.m }) }
                                }
                            }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab7Loader; objectName: "settingsTab7Loader"; Layout.fillWidth: true; Layout.fillHeight: true; visible: root.currentTab === 7; active: root.currentTab === 7 || item !== null; sourceComponent: tab7Component }

        // =================================================================
        // TAB 8: DEDICATED SPACIOUS BAR LAYOUT WIDGET ORGANIZER
        // =================================================================
        Component {
            id: tab8Component
            ColumnLayout {
            id: tab8Page
            readonly property Flickable scrollTarget: tab8List
            spacing: 8

            readonly property bool barIsHoriz: (Core.barPosition === "top" || Core.barPosition === "bottom")

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.preferredHeight: Math.max(30, layoutHeading.implicitHeight)
                SettingsText {
                    id: layoutHeading
                    Layout.fillWidth: true
                    text: parent.parent.barIsHoriz
                          ? "HORIZONTAL BAR WIDGETS (LEFT / CENTER / RIGHT)"
                          : "VERTICAL BAR WIDGETS (TOP / CENTER / BOTTOM)"
                    wrapMode: Text.WordWrap
                    level: SettingsText.Subheader
                    font.bold: true
                    color: Theme.textSecondary
                }
                StyledRect {
                    Layout.preferredWidth: 96 + Math.max(0, SettingsFonts.bodySize - 10) * 5; Layout.preferredHeight: 28; radius: 8; color: Theme.surfaceContainerHigh
                    Row {
                        anchors.centerIn: parent; spacing: 5
                        FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE72C"; size: 11; color: Theme.textSecondary }
                        SettingsText { anchors.verticalCenter: parent.verticalCenter; text: "Reset Layout"; font.bold: true; color: Theme.textPrimary }
                    }
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.resetBarLayout() }
                }
            }

            ListView {
                id: tab8List
                objectName: "barLayoutEditor"
                property int dropIndex: -1
                onModelChanged: dropIndex = -1

                function reorderBarWidget(from, to) {
                    const rows = root.orderedBarLayout
                    if (from === to || !rows[from] || !rows[to]) return
                    Core.reorderBarWidget(rows[from].id, rows[to].id)
                }
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                spacing: 6
                boundsBehavior: Flickable.StopAtBounds
                model: root.orderedBarLayout

                delegate: StyledRect {
                    id: layoutRow
                    required property int index
                    readonly property bool dropTarget: tab8List.dropIndex === index
                    required property var modelData
                    width: ListView.view.width
                    height: 46
                    radius: 10
                    readonly property bool isOn: !!modelData.visible
                    readonly property bool hMode: (Core.barPosition === "top" || Core.barPosition === "bottom")
                    color: isOn
                           ? Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)
                           : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.42)
                    border.width: dropTarget ? 2 : 1
                    border.color: dropTarget ? Theme.accent : isOn ? Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28) : "transparent"
                    opacity: barGrip.pressed ? 0.65 : 1

                    RowLayout {
                        anchors.fill: parent; anchors.leftMargin: 12; anchors.rightMargin: 10; spacing: 6

                        MouseArea {
                            id: barGrip
                            Layout.preferredWidth: 30
                            Layout.fillHeight: true
                            preventStealing: true
                            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: "\uE700"
                                size: 14
                                color: layoutRow.isOn ? Theme.accent : Theme.textSecondary
                            }
                            function targetAt(mouse) {
                                const p = mapToItem(tab8List, mouse.x, mouse.y)
                                if (!tab8List.contains(p)) return -1
                                return tab8List.indexAt(p.x + tab8List.contentX, p.y + tab8List.contentY)
                            }
                            onPositionChanged: mouse => tab8List.dropIndex = targetAt(mouse)
                            onCanceled: tab8List.dropIndex = -1
                            onReleased: mouse => {
                                tab8List.dropIndex = -1
                                tab8List.reorderBarWidget(layoutRow.index, targetAt(mouse))
                            }
                        }

                        SettingsText {
                            Layout.fillWidth: true
                            text: root.barWidgetLabel(layoutRow.modelData.id)
                            font.bold: true
                            color: layoutRow.isOn ? Theme.textPrimary : Theme.textSecondary
                            elide: Text.ElideRight
                        }

                        Repeater {
                            model: [
                                { id: "top", lblV: "Top", lblH: "Left" },
                                { id: "center", lblV: "Center", lblH: "Center" },
                                { id: "bottom", lblV: "Bottom", lblH: "Right" }
                            ]
                            delegate: StyledRect {
                                required property var modelData
                                readonly property bool active: layoutRow.modelData.section === modelData.id
                                Layout.preferredWidth: Math.max(52, positionLabel.implicitWidth + 14)
                                Layout.preferredHeight: 26; radius: 7
                                color: active ? Theme.accent : Theme.surfaceContainerHigh
                                SettingsText {
                                    id: positionLabel
                                    anchors.centerIn: parent
                                    text: layoutRow.hMode ? modelData.lblH : modelData.lblV
                                    font.bold: active
                                    color: active ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setBarWidgetSection(layoutRow.modelData.id, modelData.id)
                                }
                            }
                        }

                        StyledRect {
                            Layout.preferredWidth: 28; Layout.preferredHeight: 26; radius: 7; color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE70E"; size: 10; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.moveBarWidget(layoutRow.modelData.id, -1) }
                        }
                        StyledRect {
                            Layout.preferredWidth: 28; Layout.preferredHeight: 26; radius: 7; color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE70D"; size: 10; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.moveBarWidget(layoutRow.modelData.id, 1) }
                        }

                        StyledRect {
                            Layout.preferredWidth: 32; Layout.preferredHeight: 26; radius: 7
                            color: layoutRow.isOn ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.25) : Theme.surfaceContainerHigh
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: layoutRow.isOn ? "\uE7B3" : "\uED1A"
                                size: 12
                                color: layoutRow.isOn ? Theme.accent : Theme.textSecondary
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: Core.setWidgetVisibility("show_" + layoutRow.modelData.id, !layoutRow.isOn)
                            }
                        }
                    }
                }
            }
            }
        }
        Loader { id: tab8Loader; objectName: "settingsTab8Loader"; Layout.fillWidth: true; Layout.fillHeight: true; active: root.currentTab === 8 || item !== null; visible: root.currentTab === 8; sourceComponent: tab8Component }

        Loader {
            id: tab9Loader
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: root.currentTab === 9
            visible: active
            source: "PresentationSettingsView.qml"
        }
        Loader {
            id: typographyLoader
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: root.currentTab === 10
            visible: active
            source: "SettingsTypographyView.qml"
        }
        Loader {
            id: internetUsageLoader
            objectName: "settingsInternetUsageLoader"
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: root.currentTab === 12
            visible: active
            source: "InternetUsageView.qml"
        }
        Component {
            id: cheatSheetComponent
            Flickable {
                id: cheatSheetFlick
                clip: true
                contentWidth: width
                contentHeight: cheatSheetColumn.implicitHeight
                boundsBehavior: Flickable.StopAtBounds

                ColumnLayout {
                    id: cheatSheetColumn
                    width: parent.width
                    spacing: 8

                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: globalShortcuts.implicitHeight + 18
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                        ColumnLayout {
                            id: globalShortcuts
                            anchors.fill: parent
                            anchors.margins: 9
                            spacing: 4
                            SettingsText {
                                text: "GLOBAL SHORTCUTS"
                                level: SettingsText.Subheader
                                font.bold: true
                                color: Theme.textSecondary
                            }
                            Repeater {
                                model: root.globalShortcutItems
                                delegate: RowLayout {
                                    required property var modelData
                                    readonly property var status: root.hotkeyStatusFor(modelData.action)
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 25
                                    SettingsText {
                                        Layout.fillWidth: true
                                        text: modelData.label
                                        color: Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                    SettingsText {
                                        Layout.preferredWidth: 190
                                        text: status ? status.shortcut : (root.hkCfg[modelData.key] || modelData.def)
                                        font.bold: true
                                        color: Theme.accent
                                        horizontalAlignment: Text.AlignRight
                                    }
                                    SettingsText {
                                        Layout.preferredWidth: 145
                                        text: status ? status.note : (root.hkCfg.enabled === false ? "Disabled" : "Loading")
                                        color: status && status.active ? Theme.positive : Theme.warning
                                        horizontalAlignment: Text.AlignRight
                                        elide: Text.ElideRight
                                    }
                                }
                            }
                        }
                    }

                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: localShortcuts.implicitHeight + 18
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                        ColumnLayout {
                            id: localShortcuts
                            anchors.fill: parent
                            anchors.margins: 9
                            spacing: 5
                            SettingsText {
                                text: "KEYBOARD NAVIGATION"
                                level: SettingsText.Subheader
                                font.bold: true
                                color: Theme.textSecondary
                            }
                            Repeater {
                                model: [
                                    { keys: "↑ / ↓, Enter", feature: "Choose a desktop in the move-app picker" },
                                    { keys: "↑ / ↓, Enter, Esc", feature: "Navigate, launch, or close Launcher" },
                                    { keys: "/ + Space", feature: "Enter Everything file-search mode in Launcher" },
                                    { keys: "Backspace", feature: "Exit Everything mode when its search field is empty" },
                                    { keys: "Arrows, Tab / Shift+Tab, Enter, Esc", feature: "Navigate, launch, or close Launchpad" },
                                    { keys: "↑ / ↓, Enter / Space", feature: "Navigate and activate focused Control Center controls" },
                                    { keys: "Enter / Return", feature: "Submit a focused form or apply a hotkey" },
                                    { keys: "Esc", feature: "Close a drawer or Settings, or cancel desktop rename" },
                                    { keys: "Win / Win+A / Win+B / Win+N / Win+S", feature: "Mode 2 Win-key integration when enabled; Win+Shift+S remains available" }
                                ]
                                delegate: RowLayout {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 25
                                    SettingsText {
                                        Layout.preferredWidth: 230
                                        text: modelData.keys
                                        font.bold: true
                                        color: Theme.accent
                                    }
                                    SettingsText {
                                        Layout.fillWidth: true
                                        text: modelData.feature
                                        color: Theme.textPrimary
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }
                        }
                    }

                    StyledRect {
                        Layout.fillWidth: true
                        Layout.preferredHeight: windowsShortcuts.implicitHeight + 18
                        radius: Theme.radiusSmall
                        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                        ColumnLayout {
                            id: windowsShortcuts
                            anchors.fill: parent
                            anchors.margins: 9
                            spacing: 5
                            SettingsText {
                                text: "WINDOWS VIRTUAL DESKTOPS"
                                level: SettingsText.Subheader
                                font.bold: true
                                color: Theme.textSecondary
                            }
                            Repeater {
                                model: [
                                    { keys: "Win+Ctrl+D", feature: "Create a new virtual desktop" },
                                    { keys: "Win+Ctrl+← / →", feature: "Switch to the previous or next virtual desktop" },
                                    { keys: "Win+Ctrl+F4", feature: "Close the current virtual desktop" },
                                    { keys: "Win+D", feature: "Show or hide the desktop" },
                                    { keys: "Win+Tab", feature: "Open Task View" }
                                ]
                                delegate: RowLayout {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 25
                                    SettingsText {
                                        Layout.preferredWidth: 230
                                        text: modelData.keys
                                        font.bold: true
                                        color: Theme.accent
                                    }
                                    SettingsText {
                                        Layout.fillWidth: true
                                        text: modelData.feature
                                        color: Theme.textPrimary
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Loader {
            id: cheatSheetLoader
            objectName: "settingsCheatSheetLoader"
            Layout.fillWidth: true
            Layout.fillHeight: true
            active: root.currentTab === 11
            visible: active
            sourceComponent: cheatSheetComponent
        }
    }

    // Unified Vertical Scroll Rail with Clickable Up / Down Buttons + Draggable Thumb (auto-tracks active tab!)
    FluentScrollRail {
        id: settingsScrollRail
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.right: parent.right
        target: root.activeScrollTarget
    }

    X1MediaEditor { id: x1MediaEditor }
}
