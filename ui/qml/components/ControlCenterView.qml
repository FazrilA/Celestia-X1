import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import CelestiaUI
import "Bluetooth.js" as Bluetooth

// Complete Native Windows 11 Control Center View:
// - Split Tiles: Wi-Fi (connected SSID + inline networks) & Bluetooth (connected device name + inline devices)
// - Mobile Hotspot & Battery Power Profile Switcher (Power Saver / Balanced / Performance)
// - DND & Dark/Light Quick Toggles
// - Master Volume FluentSlider + Expandable Audio Output Device Switcher
// - Microphone FluentSlider + Expandable Audio Input Device Switcher
// - Native COM WMI Display Brightness FluentSlider
// - WASAPI Per-App Audio Mixer
Item {
    id: root

    // "" | "wifi" | "bluetooth" | "quick_edit" | "power_plans" | "output" | "input"
    property string expandedPanel: ""
    readonly property var connectedDevices: Core.bluetoothDevices.filter(d => d.connected)
    readonly property string primaryBattery: Core.bluetoothEnabled && connectedDevices.length
        ? Bluetooth.battery(connectedDevices[0]) : ""
    readonly property var quickControlNames: ({wifi: "Wi-Fi", bluetooth: "Bluetooth", hotspot: "Hotspot",
        power_mode: "Power Mode", dnd: "Do Not Disturb", theme: "Appearance",
        night_light: "Night Light", magnifier: "Magnifier"})
    readonly property var quickControlIds: ["wifi", "bluetooth", "hotspot", "power_mode", "dnd", "theme", "night_light", "magnifier"]
    readonly property var quickControlOrder: {
        const saved = Core.presentationConfig.quick_controls_order || []
        const out = []
        for (let i = 0; i < saved.length; ++i) {
            if (quickControlIds.indexOf(saved[i]) >= 0 && out.indexOf(saved[i]) < 0) out.push(saved[i])
        }
        for (let i = 0; i < quickControlIds.length; ++i) {
            if (out.indexOf(quickControlIds[i]) < 0) out.push(quickControlIds[i])
        }
        return out
    }
    readonly property var hiddenQuickControls: {
        const saved = Core.presentationConfig.quick_controls_hidden || []
        return quickControlIds.filter(id => saved.indexOf(id) >= 0)
    }
    readonly property var visibleQuickControls: quickControlOrder.filter(id => hiddenQuickControls.indexOf(id) < 0)

    Timer {
        running: root.visible && root.Window.window && root.Window.window.visible
                 && (root.expandedPanel === "bluetooth" || (root.expandedPanel === "" && bluetoothTile.visible))
        interval: root.expandedPanel === "bluetooth" ? 5000 : 15000
        repeat: true
        onTriggered: Core.refreshBluetooth()
    }

    function controlPosition(id) {
        const index = visibleQuickControls.indexOf(id)
        return index < 0 ? 0 : index
    }

    function saveQuickControls(order, hidden) {
        Core.updatePresentationConfig({quick_controls_order: order, quick_controls_hidden: hidden})
    }

    function moveQuickControl(source, target) {
        if (source === target) return
        const order = quickControlOrder.slice()
        const from = order.indexOf(source), to = order.indexOf(target)
        if (from < 0 || to < 0) return
        order.splice(from, 1)
        order.splice(to, 0, source)
        saveQuickControls(order, hiddenQuickControls.slice())
    }

    function toggleQuickControl(id) {
        if (!quickControlIds.includes(id)) return
        const hidden = hiddenQuickControls.slice()
        const index = hidden.indexOf(id)
        if (index < 0) hidden.push(id)
        else hidden.splice(index, 1)
        saveQuickControls(quickControlOrder.slice(), hidden)
    }

    function resetQuickControls() {
        saveQuickControls(quickControlIds.slice(), [])
    }

    component EditButton: StyledRect {
        required property string label
        property string caption: label
        signal clicked()
        Layout.preferredWidth: Math.max(28, buttonText.implicitWidth + 16)
        Layout.preferredHeight: 26
        radius: 7
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: label
        Accessible.onPressAction: clicked()
        Keys.onSpacePressed: clicked()
        Keys.onReturnPressed: clicked()
        color: action.containsMouse || activeFocus ? Theme.accent : Theme.surfaceContainerHigh
        Text {
            id: buttonText
            anchors.centerIn: parent
            text: parent.caption
            font.pixelSize: 11
            font.bold: true
            color: action.containsMouse || parent.activeFocus ? Theme.textOnAccent : Theme.textPrimary
        }
        MouseArea {
            id: action
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: parent.clicked()
        }
    }

    // The popout header can host this beside its Quick Controls title.
    readonly property Component headerAccessory: Component {
        RowLayout {
            spacing: 5
            FluentIcon {
                visible: Core.hasBattery
                glyph: root.batteryGlyph(Core.batteryPercent, Core.batteryCharging)
                size: 14
                color: Core.batteryCharging ? Theme.success
                    : (Core.batteryPercent <= 20 ? Theme.error : Theme.textPrimary)
            }
            Text {
                visible: Core.hasBattery
                text: Math.max(0, Math.min(100, Core.batteryPercent)) + "%"
                font.pixelSize: 11
                font.bold: true
                color: Theme.textPrimary
            }
            Text {
                visible: Core.hasBattery
                text: Core.batteryCharging ? "Charging" : "Discharging"
                font.pixelSize: 10
                color: Theme.textSecondary
            }
            EditButton {
                label: root.expandedPanel === "quick_edit" ? "Done" : "Customize Quick Controls"
                caption: root.expandedPanel === "quick_edit" ? "Done" : "Edit"
                onClicked: root.expandedPanel = root.expandedPanel === "quick_edit" ? "" : "quick_edit"
            }
        }
    }

    function batteryGlyph(pct, charging) {
        if (charging) {
            if (pct >= 90) return "\uEBB5"
            if (pct >= 70) return "\uEBB3"
            if (pct >= 50) return "\uEBB0"
            if (pct >= 25) return "\uEBAD"
            return "\uEBAB"
        }
        if (pct >= 90) return "\uE83F"
        if (pct >= 70) return "\uE85A"
        if (pct >= 50) return "\uE856"
        if (pct >= 25) return "\uE853"
        return "\uE850"
    }

    function wifiSignalGlyph(pct) {
        if (pct >= 75) return "\uE701"
        if (pct >= 50) return "\uE874"
        if (pct >= 25) return "\uE873"
        return "\uE872"
    }

    function btKindGlyph(kind) {
        if (kind === "audio") return "\uE7F6"
        if (kind === "mouse") return "\uE962"
        if (kind === "keyboard") return "\uE92E"
        if (kind === "phone") return "\uE8EA"
        if (kind === "gamepad") return "\uE7FC"
        return "\uE702"
    }

    function powerProfileLabel(prof) {
        if (prof === "power_saver") return "Power Saver"
        if (prof === "performance") return "Performance"
        return "Balanced"
    }

    function powerProfileGlyph(prof) {
        if (prof === "power_saver") return "\uEBC0"
        if (prof === "performance") return "\uEC4A"
        return "\uEC48"
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 7

        // =============================================================
        // Keep the original three-row viewport above the expanded panels.
        // =============================================================
        Flickable {
            id: tiles
            objectName: "quickTiles"
            visible: root.expandedPanel !== "quick_edit" && root.visibleQuickControls.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(contentHeight, 134, Math.max(44, root.height * 0.32))
            Layout.minimumHeight: 44
            contentWidth: width
            contentHeight: tileGrid.implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            flickableDirection: Flickable.VerticalFlick
            Controls.ScrollBar.vertical: Controls.ScrollBar { width: 4 }
            activeFocusOnTab: true
            Keys.onDownPressed: contentY = Math.min(Math.max(0, contentHeight - height), contentY + 44)
            Keys.onUpPressed: contentY = Math.max(0, contentY - 44)

          GridLayout {
            id: tileGrid
            width: tiles.width
            uniformCellWidths: true
            columns: 2
            columnSpacing: 7
            rowSpacing: 7

            // 1. Wi-Fi Split Tile (shows connected SSID!)
            StyledRect {
                objectName: "wifiTile"
                visible: root.hiddenQuickControls.indexOf("wifi") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("wifi") / 2)
                Layout.column: root.controlPosition("wifi") % 2
                Layout.preferredHeight: 44
                radius: Theme.radiusSmall
                color: Core.wifiEnabled
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)
                border.width: root.expandedPanel === "wifi" ? 1.5 : 0
                border.color: Theme.textPrimary

                RowLayout {
                    anchors.fill: parent
                    spacing: 0

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 4
                            spacing: 8
                            FluentIcon {
                                glyph: Core.wifiEnabled ? "\uE701" : "\uF384"
                                size: 14
                                color: Core.wifiEnabled ? Theme.textOnAccent : Theme.textPrimary
                            }
                            Column {
                                Layout.fillWidth: true
                                spacing: 0
                                Text {
                                    text: "Wi-Fi"
                                    font.pixelSize: 11
                                    font.bold: true
                                    color: Core.wifiEnabled ? Theme.textOnAccent : Theme.textPrimary
                                }
                                Text {
                                    width: parent.width
                                    textFormat: Text.PlainText
                                    text: !Core.wifiEnabled
                                          ? "Off"
                                          : (Core.wifiConnectedSsid.length > 0 ? Core.wifiConnectedSsid : "Available")
                                    font.pixelSize: 10
                                    color: Core.wifiEnabled
                                           ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.86)
                                           : Theme.textSecondary
                                    elide: Text.ElideRight
                                }
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.toggleWifi()
                        }
                    }

                    Rectangle {
                        Layout.preferredWidth: 1
                        Layout.preferredHeight: 22
                        color: Core.wifiEnabled
                               ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.28)
                               : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.5)
                    }

                    Item {
                        Layout.preferredWidth: 32
                        Layout.fillHeight: true
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: root.expandedPanel === "wifi" ? "\uE70E" : "\uE76C"
                            size: 11
                            color: Core.wifiEnabled ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (root.expandedPanel === "wifi") {
                                    root.expandedPanel = ""
                                } else {
                                    root.expandedPanel = "wifi"
                                    if (Core.wifiEnabled && !Core.wifiBusy && !Core.wifiStatus)
                                        Core.refreshWifi()
                                }
                            }
                        }
                    }
                }
            }

            // 2. Bluetooth Split Tile (shows connected device name when connected!)
            StyledRect {
                id: bluetoothTile
                objectName: "bluetoothTile"
                Accessible.description: !Core.bluetoothEnabled ? "Bluetooth off"
                    : root.connectedDevices.map(Bluetooth.tooltip).join("\n") || "Bluetooth on"
                visible: root.hiddenQuickControls.indexOf("bluetooth") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("bluetooth") / 2)
                Layout.column: root.controlPosition("bluetooth") % 2
                Layout.preferredHeight: 44
                radius: Theme.radiusSmall
                color: Core.bluetoothEnabled
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)
                border.width: root.expandedPanel === "bluetooth" ? 1.5 : 0
                border.color: Theme.textPrimary

                RowLayout {
                    anchors.fill: parent
                    spacing: 0

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 4
                            spacing: 8
                            FluentIcon {
                                glyph: "\uE702"
                                size: 14
                                color: Core.bluetoothEnabled ? Theme.textOnAccent : Theme.textPrimary
                            }
                            Column {
                                Layout.fillWidth: true
                                spacing: 0
                                Row {
                                    spacing: 5
                                    Text {
                                        text: "Bluetooth"
                                        font.pixelSize: 11
                                        font.bold: true
                                        color: Core.bluetoothEnabled ? Theme.textOnAccent : Theme.textPrimary
                                    }
                                    Text { text: root.primaryBattery; font.pixelSize: 10; color: Theme.textOnAccent }
                                }
                                Text {
                                    width: parent.width
                                    text: !Core.bluetoothSupported
                                          ? "Unavailable"
                                          : (!Core.bluetoothEnabled
                                             ? "Off"
                                             : (root.connectedDevices.length > 0
                                                ? root.connectedDevices[0].name
                                                : (Core.bluetoothDevices.filter(d => d.remembered).length + " paired")))
                                    textFormat: Text.PlainText
                                    font.pixelSize: 10
                                    color: Core.bluetoothEnabled
                                           ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.86)
                                           : Theme.textSecondary
                                    elide: Text.ElideRight
                                }
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            enabled: Core.bluetoothSupported
                            onClicked: Core.toggleBluetooth()
                        }
                    }

                    Rectangle {
                        Layout.preferredWidth: 1
                        Layout.preferredHeight: 22
                        color: Core.bluetoothEnabled
                               ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.28)
                               : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.5)
                    }

                    Item {
                        Layout.preferredWidth: 32
                        Layout.fillHeight: true
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: root.expandedPanel === "bluetooth" ? "\uE70E" : "\uE76C"
                            size: 11
                            color: Core.bluetoothEnabled ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (root.expandedPanel === "bluetooth") {
                                    root.expandedPanel = ""
                                } else {
                                    root.expandedPanel = "bluetooth"
                                    if (Core.bluetoothEnabled) Core.scanBluetooth()
                                    else Core.refreshBluetooth()
                                }
                            }
                        }
                    }
                }
            }

            // 3. Mobile Hotspot
            StyledRect {
                objectName: "hotspotTile"
                activeFocusOnTab: true
                border.width: activeFocus ? 1 : 0
                border.color: Theme.accent
                Accessible.role: Accessible.Button
                Accessible.name: "Hotspot"
                Accessible.description: "Hold to open Mobile Hotspot settings"
                Accessible.checkable: true
                Accessible.checked: Core.hotspotEnabled
                Accessible.onPressAction: Core.toggleHotspot()
                Keys.onReturnPressed: (event) => { if (!event.isAutoRepeat) Core.toggleHotspot() }
                Keys.onSpacePressed: (event) => { if (!event.isAutoRepeat) Core.toggleHotspot() }
                visible: root.hiddenQuickControls.indexOf("hotspot") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("hotspot") / 2)
                Layout.column: root.controlPosition("hotspot") % 2
                Layout.preferredHeight: 40
                radius: Theme.radiusSmall
                color: Core.hotspotEnabled
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.86)

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    FluentIcon {
                        glyph: "\uE88A"
                        size: 14
                        color: Core.hotspotEnabled ? Theme.textOnAccent : Theme.textPrimary
                    }
                    Column {
                        Layout.fillWidth: true
                        spacing: 0
                        Text {
                            text: "Hotspot"
                            font.pixelSize: 11
                            font.bold: true
                            color: Core.hotspotEnabled ? Theme.textOnAccent : Theme.textPrimary
                        }
                        Text {
                            text: Core.hotspotEnabled ? "Sharing" : (Core.hotspotSupported ? "Off" : "No Internet")
                            font.pixelSize: 9
                            color: Core.hotspotEnabled
                                   ? Qt.rgba(Theme.textOnAccent.r, Theme.textOnAccent.g, Theme.textOnAccent.b, 0.85)
                                   : Theme.textSecondary
                        }
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    property bool held: false
                    onPressed: held = false
                    onPressAndHold: {
                        held = true
                        Core.launchApp("ms-settings:network-mobilehotspot")
                    }
                    onClicked: if (!held) Core.toggleHotspot()
                }
            }

            // 4. Battery / Power Mode Split Tile (Left: Cycle Win11 Mode, Right Chevron: Expand Custom powercfg Plans!)
            StyledRect {
                objectName: "powerModeTile"
                visible: root.hiddenQuickControls.indexOf("power_mode") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("power_mode") / 2)
                Layout.column: root.controlPosition("power_mode") % 2
                Layout.preferredHeight: 40
                radius: Theme.radiusSmall
                color: Core.powerProfile === "performance"
                       ? Theme.warning
                       : (Core.powerProfile === "power_saver"
                          ? Theme.success
                          : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.86))
                border.width: root.expandedPanel === "power_plans" ? 1.5 : 0
                border.color: Theme.textPrimary

                RowLayout {
                    anchors.fill: parent
                    spacing: 0

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 4
                            spacing: 8
                            FluentIcon {
                                glyph: root.powerProfileGlyph(Core.powerProfile)
                                size: 14
                                color: Core.powerProfile === "balanced" ? Theme.textPrimary : Theme.background
                            }
                            Column {
                                Layout.fillWidth: true
                                spacing: 0
                                Text {
                                    text: "Power Mode"
                                    font.pixelSize: 11
                                    font.bold: true
                                    color: Core.powerProfile === "balanced" ? Theme.textPrimary : Theme.background
                                }
                                Text {
                                    width: parent.width
                                    text: Core.activePowerPlanName.length > 0
                                          ? Core.activePowerPlanName
                                          : root.powerProfileLabel(Core.powerProfile)
                                    font.pixelSize: 9
                                    font.bold: Core.powerProfile !== "balanced"
                                    color: Core.powerProfile === "balanced" ? Theme.textSecondary : Theme.background
                                    elide: Text.ElideRight
                                }
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.cyclePowerProfile()
                        }
                    }

                    Rectangle {
                        Layout.preferredWidth: 1
                        Layout.preferredHeight: 20
                        color: Core.powerProfile === "balanced"
                               ? Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.5)
                               : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.3)
                    }

                    Item {
                        Layout.preferredWidth: 32
                        Layout.fillHeight: true
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: root.expandedPanel === "power_plans" ? "\uE70E" : "\uE76C"
                            size: 11
                            color: Core.powerProfile === "balanced" ? Theme.textPrimary : Theme.background
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: root.expandedPanel = (root.expandedPanel === "power_plans" ? "" : "power_plans")
                        }
                    }
                }
            }

            // 5. Do Not Disturb Tile (Left-aligned to match upper tiles!)
            StyledRect {
                objectName: "dndTile"
                visible: root.hiddenQuickControls.indexOf("dnd") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("dnd") / 2)
                Layout.column: root.controlPosition("dnd") % 2
                Layout.preferredHeight: 36
                radius: Theme.radiusSmall
                color: Core.dndEnabled
                       ? Theme.warning
                       : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.84)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    FluentIcon { glyph: "\uE7ED"; size: 14; color: Core.dndEnabled ? Theme.background : Theme.textPrimary }
                    Text {
                        Layout.fillWidth: true
                        text: Core.dndEnabled ? "DND On" : "Do Not Disturb"
                        font.pixelSize: 11
                        font.bold: true
                        color: Core.dndEnabled ? Theme.background : Theme.textPrimary
                        elide: Text.ElideRight
                    }
                }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.toggleDnd() }
            }

            // 6. Dark / Light Mode Tile (Left-aligned to match upper tiles!)
            StyledRect {
                objectName: "themeTile"
                visible: root.hiddenQuickControls.indexOf("theme") < 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition("theme") / 2)
                Layout.column: root.controlPosition("theme") % 2
                Layout.preferredHeight: 36
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.84)
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    FluentIcon { glyph: Theme.darkMode ? "\uE708" : "\uE706"; size: 14; color: Theme.textPrimary }
                    Text {
                        Layout.fillWidth: true
                        text: Theme.darkMode ? "Dark Mode" : "Light Mode"
                        font.pixelSize: 11
                        font.bold: true
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                    }
                }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.setDarkMode(!Theme.darkMode) }
            }

            component ShortcutTile: StyledRect {
                required property string controlId
                signal activate()
                readonly property bool isNightLight: controlId === "night_light"
                readonly property bool checked: isNightLight && Core.nightLightEnabled === true
                required property string symbol
                objectName: controlId + "Tile"
                visible: root.visibleQuickControls.indexOf(controlId) >= 0
                Layout.fillWidth: true
                Layout.row: Math.floor(root.controlPosition(controlId) / 2)
                Layout.column: root.controlPosition(controlId) % 2
                Layout.preferredHeight: 36
                radius: Theme.radiusSmall
                color: checked ? Theme.accent : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.84)
                border.width: activeFocus ? 1 : 0
                border.color: Theme.accent
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: root.quickControlNames[controlId]
                Accessible.checkable: isNightLight
                Accessible.checked: checked
                Accessible.onPressAction: activate()
                Keys.onReturnPressed: (event) => { if (!event.isAutoRepeat) activate() }
                Keys.onSpacePressed: (event) => { if (!event.isAutoRepeat) activate() }
                onActiveFocusChanged: if (activeFocus) tiles.contentY = Math.max(0, Math.min(y, Math.max(tiles.contentY, y + height - tiles.height)))
                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8
                    FluentIcon { glyph: symbol; size: 14; color: checked ? Theme.textOnAccent : Theme.textPrimary }
                    Text {
                        Layout.fillWidth: true
                        text: root.quickControlNames[controlId]
                        font.pixelSize: 11
                        font.bold: true
                        color: checked ? Theme.textOnAccent : Theme.textPrimary
                        elide: Text.ElideRight
                    }
                    FluentIcon { visible: !isNightLight; glyph: "\uE8A7"; size: 10; color: Theme.textSecondary }
                }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: parent.activate() }
            }
            ShortcutTile { controlId: "night_light"; symbol: "\uE708"; onActivate: Core.toggleNightLight() }
            ShortcutTile { controlId: "magnifier"; symbol: "\uE8A3"; onActivate: Core.activateMagnifier() }
          }
        }

        // =============================================================
        // INLINE PANEL: QUICK CONTROL ORDER AND VISIBILITY
        // =============================================================
        StyledRect {
            visible: root.expandedPanel === "quick_edit"
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 7

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uE713"; size: 13; color: Theme.accent }
                    Column {
                        Layout.fillWidth: true
                        spacing: 0
                        Text { text: "CUSTOMIZE QUICK CONTROLS"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                        Text { text: "Drag a handle or use the arrow buttons"; font.pixelSize: 11; color: Theme.textSecondary }
                    }
                    EditButton { label: "Reset"; onClicked: root.resetQuickControls() }
                }

                ListView {
                    id: quickControlEditor
                    objectName: "quickControlEditor"
                    property int dropIndex: -1
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 5
                    model: visible ? root.quickControlOrder.length : 0

                    delegate: StyledRect {
                        id: editRow
                        required property int index
                        readonly property string controlId: root.quickControlOrder[index]
                        readonly property string title: root.quickControlNames[controlId] || ""
                        readonly property bool isHidden: root.hiddenQuickControls.indexOf(controlId) >= 0
                        width: quickControlEditor.width
                        height: 40
                        radius: 8
                        color: grip.pressed ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.24) : "transparent"
                        border.width: quickControlEditor.dropIndex === index ? 2 : 0
                        border.color: Theme.accent

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 9
                            anchors.rightMargin: 8
                            spacing: 8
                            MouseArea {
                                id: grip
                                Layout.preferredWidth: 30
                                Layout.fillHeight: true
                                preventStealing: true
                                cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                                FluentIcon { anchors.centerIn: parent; glyph: "\uE700"; size: 14; color: Theme.textSecondary }
                                onPositionChanged: mouse => {
                                    const p = mapToItem(quickControlEditor.contentItem, mouse.x, mouse.y)
                                    quickControlEditor.dropIndex = quickControlEditor.indexAt(p.x, p.y)
                                }
                                onCanceled: quickControlEditor.dropIndex = -1
                                onReleased: {
                                    const target = quickControlEditor.dropIndex
                                    quickControlEditor.dropIndex = -1
                                    if (target >= 0) root.moveQuickControl(editRow.controlId, root.quickControlOrder[target])
                                }
                            }
                            Text {
                                Layout.fillWidth: true
                                text: editRow.title
                                font.pixelSize: 12
                                font.bold: !editRow.isHidden
                                color: editRow.isHidden ? Theme.textSecondary : Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            EditButton {
                                caption: "\u2191"; label: "Move " + editRow.title + " up"
                                enabled: editRow.index > 0; opacity: enabled ? 1 : 0.35
                                onClicked: root.moveQuickControl(editRow.controlId, root.quickControlOrder[editRow.index - 1])
                            }
                            EditButton {
                                caption: "\u2193"; label: "Move " + editRow.title + " down"
                                enabled: editRow.index + 1 < quickControlEditor.count; opacity: enabled ? 1 : 0.35
                                onClicked: root.moveQuickControl(editRow.controlId, root.quickControlOrder[editRow.index + 1])
                            }
                            EditButton {
                                caption: editRow.isHidden ? "Restore" : "Hide"
                                label: caption + " " + editRow.title
                                Layout.preferredWidth: 64
                                onClicked: root.toggleQuickControl(editRow.controlId)
                            }
                        }
                    }
                }
            }
        }

        // =============================================================
        // INLINE EXPANDABLE PANEL: WI-FI NETWORKS
        // =============================================================
        StyledRect {
            id: wifiPanel
            objectName: "wifiPanel"
            visible: root.expandedPanel === "wifi"
            property bool manual: false
            property bool hiddenNetwork: false
            readonly property string inputError: manual ? Core.wifiInputError(ssidInput.text, wifiKey.text) : ""
            function editNetwork(ssid, hidden) {
                wifiKey.text = ""
                openNetwork.checked = false
                hiddenNetwork = hidden
                ssidInput.text = ssid
                manual = true
                if (hidden) ssidInput.forceActiveFocus()
                else wifiKey.forceActiveFocus()
            }
            function back() {
                manual = false
                wifiKey.text = ""
                ssidInput.text = ""
                openNetwork.checked = false
            }
            onVisibleChanged: if (!visible) back()
            Connections {
                target: Core
                function onStateChanged() {
                    if (wifiPanel.manual && (!Core.wifiEnabled || (!Core.wifiBusy && Core.wifiConnectedSsid === ssidInput.text && ssidInput.text.length)))
                        wifiPanel.back()
                }
            }
            component WifiButton: Controls.Button {
                id: wifiButton
                implicitHeight: 26
                font.pixelSize: 11
                opacity: enabled ? 1 : 0.55
                background: StyledRect {
                    radius: 6
                    color: wifiButton.down || wifiButton.checked ? Theme.accent : Theme.surfaceContainerHigh
                    border.width: wifiButton.visualFocus ? 1 : 0
                    border.color: Theme.accent
                }
                contentItem: Text {
                    text: wifiButton.text
                    font: wifiButton.font
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    color: wifiButton.down || wifiButton.checked ? Theme.textOnAccent : Theme.textPrimary
                }
            }
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uE701"; size: 13; color: Theme.accent }
                    Text { text: "WI-FI NETWORKS"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true; elide: Text.ElideRight }
                    WifiButton {
                        objectName: "wifiManualToggle"
                        text: wifiPanel.manual ? "Back" : "Hidden network"
                        enabled: Core.wifiEnabled && (wifiPanel.manual || !Core.wifiBusy)
                        onClicked: wifiPanel.manual ? wifiPanel.back() : wifiPanel.editNetwork("", true)
                    }
                    EditButton {
                        objectName: "wifiSettings"
                        label: "Wi-Fi settings"; caption: "\u2022\u2022\u2022"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: Core.launchApp("ms-settings:network-wifi")
                    }
                    EditButton {
                        objectName: "wifiRefresh"
                        label: "Refresh networks"; caption: "\u21BB"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: if (Core.wifiEnabled && !Core.wifiBusy) Core.refreshWifi()
                    }
                    EditButton {
                        objectName: "wifiClose"
                        label: "Close Wi-Fi"; caption: "\u00D7"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: root.expandedPanel = ""
                    }
                }

                Text {
                    Layout.fillWidth: true
                    visible: text.length > 0
                    textFormat: Text.PlainText
                    text: Core.wifiStatus || ""
                    wrapMode: Text.Wrap
                    color: Theme.textPrimary
                    font.pixelSize: 11
                }

                ColumnLayout {
                    visible: wifiPanel.manual
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Controls.TextField {
                        id: ssidInput
                        objectName: "wifiManualSsid"
                        readOnly: !wifiPanel.hiddenNetwork || Core.wifiBusy
                        Layout.fillWidth: true
                        placeholderText: "Network name (SSID)"
                        Accessible.name: placeholderText
                        color: Theme.textPrimary
                        placeholderTextColor: Theme.textSecondary
                        background: StyledRect { radius: 6; color: Theme.surfaceContainerHigh; border.width: ssidInput.activeFocus ? 1 : 0; border.color: Theme.accent }
                        onAccepted: {
                            if (!openNetwork.checked && !wifiKey.text.length) wifiKey.forceActiveFocus()
                            else if (manualConnect.enabled) manualConnect.click()
                        }
                    }
                    Controls.TextField {
                        id: wifiKey
                        objectName: "wifiPassword"
                        Layout.fillWidth: true
                        visible: !openNetwork.checked
                        enabled: !Core.wifiBusy
                        rightPadding: 32
                        echoMode: revealKey.checked ? TextInput.Normal : TextInput.Password
                        onVisibleChanged: if (!visible) revealKey.checked = false
                        onTextChanged: if (!text.length) revealKey.checked = false
                        Controls.ToolButton {
                            id: revealKey
                            objectName: "wifiReveal"
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            width: 30
                            height: parent.height
                            checkable: true
                            focusPolicy: Qt.TabFocus
                            Accessible.name: checked ? "Hide password" : "Show password"
                            background: null
                            contentItem: Item {
                                FluentIcon {
                                    anchors.centerIn: parent
                                    glyph: "\uE890"
                                    size: 15
                                    color: revealKey.hovered || revealKey.visualFocus ? Theme.accent : Theme.textPrimary
                                    Rectangle {
                                        anchors.centerIn: parent
                                        objectName: "wifiSlash"
                                        visible: !revealKey.checked
                                        width: 18; height: 1.5; rotation: 45
                                        color: parent.color
                                    }
                                }
                            }
                        }
                        passwordMaskDelay: 0
                        inputMethodHints: Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText
                        placeholderText: "Wi-Fi password"
                        Accessible.name: placeholderText
                        color: Theme.textPrimary
                        placeholderTextColor: Theme.textSecondary
                        background: StyledRect { radius: 6; color: Theme.surfaceContainerHigh; border.width: wifiKey.activeFocus ? 1 : 0; border.color: Theme.accent }
                        onAccepted: if (manualConnect.enabled) manualConnect.click()
                    }
                    RowLayout {
                        WifiButton {
                            id: openNetwork
                            objectName: "wifiOpenMode"
                            visible: wifiPanel.hiddenNetwork
                            enabled: !Core.wifiBusy
                            onCheckedChanged: wifiKey.text = ""
                            checkable: true
                            text: checked ? "Open (no security)" : "Secured"
                            Accessible.name: "Security mode: " + text
                        }
                        Item { Layout.fillWidth: true }
                        WifiButton {
                            id: manualConnect
                            objectName: "wifiManualConnect"
                            text: "Connect"
                            enabled: Core.wifiEnabled && !Core.wifiBusy && !wifiPanel.inputError && (wifiPanel.hiddenNetwork || wifiKey.text.length > 0)
                            onClicked: {
                                if (wifiKey.text.length) {
                                    Core.joinPersonalWifi(ssidInput.text, wifiPanel.hiddenNetwork, wifiKey.text)
                                    wifiKey.text = ""
                                } else Core.connectWifi(ssidInput.text, true, openNetwork.checked)
                            }
                        }
                    }
                    Text {
                        Layout.fillWidth: true
                        wrapMode: Text.Wrap
                        text: wifiPanel.inputError || (openNetwork.checked ? "Use only for an unsecured network."
                            : wifiPanel.hiddenNetwork ? "WPA2 Personal if undetected. Leave blank to use a saved profile."
                            : "WPA2/WPA3 Personal. Windows saves the password after connection.")
                        color: Theme.textSecondary
                        font.pixelSize: 11
                    }
                    Item { Layout.fillHeight: true }
                }

                ListView {
                    visible: !wifiPanel.manual
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 5
                    model: Core.wifiNetworks

                    Text {
                        anchors.centerIn: parent
                        visible: parent.count === 0 && !Core.wifiStatus
                        text: Core.wifiEnabled ? "No networks found" : "Wi-Fi is turned off"
                        font.pixelSize: 12
                        color: Theme.textSecondary
                    }

                    delegate: StyledRect {
                        required property var modelData
                        width: ListView.view.width
                        height: 36
                        radius: 8
                        color: modelData.connected
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                               : (wifiRowMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                        border.width: modelData.connected ? 1 : 0
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                        RowLayout {
                            anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8; spacing: 8
                            FluentIcon {
                                glyph: root.wifiSignalGlyph(modelData.signal_percent)
                                size: 14
                                color: modelData.connected ? Theme.accent : Theme.textPrimary
                            }
                            Column {
                                Layout.fillWidth: true; spacing: 0
                                Text { width: parent.width; textFormat: Text.PlainText; text: modelData.ssid; font.pixelSize: 12; font.bold: modelData.connected; color: Theme.textPrimary; elide: Text.ElideRight }
                                Text {
                                    text: modelData.connected
                                          ? ("Connected • " + modelData.signal_percent + "%")
                                          : ((modelData.has_profile ? "Saved" : (modelData.secured ? "Secured" : "Open")) + " • " + modelData.signal_percent + "%")
                                    font.pixelSize: 9
                                    color: modelData.connected ? Theme.accent : Theme.textSecondary
                                }
                            }
                            FluentIcon { visible: modelData.secured; glyph: "\uE72E"; size: 10; color: Theme.textSecondary }
                            StyledRect {
                                Layout.preferredWidth: modelData.connected ? 68 : 58; Layout.preferredHeight: 24; radius: 6
                                color: modelData.connected ? Theme.surfaceContainerHigh : Theme.accent
                                Text { anchors.centerIn: parent; text: modelData.connected ? "Disconnect" : "Connect"; font.pixelSize: 10; font.bold: true; color: modelData.connected ? Theme.textPrimary : Theme.textOnAccent }
                            }
                        }
                        MouseArea {
                            id: wifiRowMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            enabled: Core.wifiEnabled && !Core.wifiBusy
                            onClicked: {
                                if (modelData.connected) Core.disconnectWifi()
                                else if (modelData.secured && !modelData.has_profile) wifiPanel.editNetwork(modelData.ssid, false)
                                else Core.connectWifi(modelData.ssid, false, !modelData.secured)
                            }
                        }
                    }
                }
            }
        }

        // =============================================================
        // INLINE EXPANDABLE PANEL: BLUETOOTH DEVICES
        // =============================================================
        StyledRect {
            visible: root.expandedPanel === "bluetooth"
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uE702"; size: 13; color: Theme.accent }
                    Text {
                        text: Core.bluetoothEnabled && !Core.bluetoothDevices.some(d => d.connected == null)
                              ? "Bluetooth  \u00b7  " + root.connectedDevices.length + " connected" : "Bluetooth"
                        font.pixelSize: 11; font.bold: true; color: Theme.textPrimary; Layout.fillWidth: true
                    }
                    EditButton {
                        objectName: "bluetoothSettings"
                        label: "Bluetooth settings"; caption: "\u2022\u2022\u2022"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: Core.launchApp("ms-settings:bluetooth")
                    }
                    EditButton {
                        objectName: "bluetoothRefresh"
                        label: "Scan for Bluetooth devices"; caption: "\u21BB"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: Core.bluetoothEnabled ? Core.scanBluetooth() : Core.refreshBluetooth()
                    }
                    EditButton {
                        objectName: "bluetoothClose"
                        label: "Close Bluetooth"; caption: "\u00D7"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: root.expandedPanel = ""
                    }
                }

                Text {
                    Layout.fillWidth: true; visible: text.length > 0
                    text: Core.bluetoothMessage; textFormat: Text.PlainText
                    color: Theme.textSecondary; font.pixelSize: 11; wrapMode: Text.Wrap
                }
                ListView {
                    id: btList
                    objectName: "bluetoothList"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 5
                    readonly property var owned: Core.bluetoothDevices.filter(d => !Bluetooth.nearby(d))
                    readonly property var nearby: Core.bluetoothDevices.filter(Bluetooth.nearby)
                    model: root.expandedPanel === "bluetooth" && Core.bluetoothEnabled ? owned : []
                    header: Text {
                        height: Core.bluetoothEnabled ? 23 : 0; visible: height > 0
                        text: "Your Devices" + (btList.owned.length ? "" : "  (none)")
                        font.bold: true; font.pixelSize: 12; color: Theme.textPrimary
                    }
                    footer: Column {
                        width: btList.width; visible: Core.bluetoothEnabled; spacing: 5
                        Text {
                            height: 24; verticalAlignment: Text.AlignVCenter
                            text: "New Devices" + (btList.nearby.length || Core.bluetoothBusy ? "" : "  (none found)")
                            font.bold: true; font.pixelSize: 12; color: Theme.textPrimary
                        }
                        Repeater {
                            model: btList.visible && Core.bluetoothEnabled ? btList.nearby : []
                            delegate: RowLayout {
                                required property var modelData
                                width: btList.width; height: 42
                                FluentIcon { glyph: "\uE702"; size: 14 }
                                Text {
                                    Layout.fillWidth: true; Layout.minimumWidth: 0
                                    text: modelData.name; textFormat: Text.PlainText; elide: Text.ElideRight
                                    font.pixelSize: 12; color: Theme.textPrimary
                                }
                                EditButton {
                                    objectName: "bluetoothPair"; label: "Pair " + modelData.name; caption: "Pair"
                                    enabled: !Core.bluetoothBusy; opacity: enabled ? 1 : 0.5
                                    onClicked: Core.pairBluetooth(modelData.address)
                                }
                            }
                        }
                    }

                    Text {
                        anchors.centerIn: parent
                        visible: !Core.bluetoothEnabled
                        text: !Core.bluetoothSupported ? "Bluetooth unavailable" : Core.bluetoothEnabled ? "No devices found" : "Bluetooth is turned off"
                        font.pixelSize: 12
                        color: Theme.textSecondary
                    }

                    delegate: StyledRect {
                        id: btRow
                        required property var modelData
                        readonly property string battery: Bluetooth.battery(modelData)
                        readonly property string statusText: Bluetooth.status(modelData)
                        width: ListView.view ? ListView.view.width : 0
                        height: 48
                        radius: 8
                        color: modelData.connected
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                               : (btRowMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                        border.width: modelData.connected ? 1 : 0
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                        RowLayout {
                            anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8; spacing: 8
                            FluentIcon {
                                glyph: root.btKindGlyph(modelData.kind); size: 14; color: modelData.connected ? Theme.accent : Theme.textPrimary
                            }
                            Column {
                                Layout.fillWidth: true; Layout.minimumWidth: 0; spacing: 0
                                Text { width: parent.width; text: modelData.name; textFormat: Text.PlainText; font.pixelSize: 12; font.bold: modelData.connected === true; color: Theme.textPrimary; elide: Text.ElideRight }
                                Text { width: parent.width; text: btRow.statusText; font.pixelSize: 10; color: modelData.connected ? Theme.positive : Theme.textSecondary; elide: Text.ElideRight }
                            }
                            RowLayout {
                                visible: btRow.battery.length > 0
                                spacing: 4
                                Text { text: btRow.battery; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                                FluentIcon {
                                    glyph: root.batteryGlyph(modelData.battery_percent, false)
                                    size: 14; color: modelData.battery_percent <= 20 ? Theme.error : Theme.textPrimary
                                }
                            }
                            StyledRect {
                                objectName: "audioAction"
                                enabled: !Core.bluetoothBusy
                                opacity: enabled ? 1 : 0.5
                                visible: modelData.can_toggle === true && modelData.connected != null
                                Layout.preferredWidth: 74; Layout.preferredHeight: 28; radius: 6
                                color: modelData.connected ? Theme.surfaceContainerHigh : Theme.accent
                                Text { id: btAction; anchors.centerIn: parent; text: modelData.connected ? "Disconnect" : "Connect"; font.pixelSize: 10; font.bold: true; color: modelData.connected ? Theme.textPrimary : Theme.textOnAccent }
                                Accessible.role: Accessible.Button
                                Accessible.name: btAction.text + " " + modelData.name
                                function requestConnection() {
                                    if (enabled && visible && Core.bluetoothEnabled) Core.connectBluetooth(modelData.address, !modelData.connected)
                                }
                                Accessible.onPressAction: requestConnection()
                                activeFocusOnTab: visible
                                border.width: activeFocus ? 1 : 0
                                border.color: Theme.textPrimary
                                Keys.onSpacePressed: requestConnection()
                                Keys.onReturnPressed: requestConnection()
                                MouseArea {
                                    id: btRowMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: parent.requestConnection()
                                }
                            }
                        }
                    }
                }
            }
        }

        // =============================================================
        // INLINE EXPANDABLE PANEL: CUSTOM POWERCFG POWER PLANS
        // =============================================================
        StyledRect {
            visible: root.expandedPanel === "power_plans"
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uEC48"; size: 13; color: Theme.accent }
                    Text { text: "POWER PROFILES (POWERCFG)"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
                    EditButton {
                        objectName: "powerModeClose"
                        label: "Close Power Mode"; caption: "\u00D7"
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24
                        onClicked: root.expandedPanel = ""
                    }
                }

                ListView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: 5
                    model: Core.powerPlans

                    Text {
                        anchors.centerIn: parent
                        visible: parent.count === 0
                        text: "No power plans found"
                        font.pixelSize: 12
                        color: Theme.textSecondary
                    }

                    delegate: StyledRect {
                        required property var modelData
                        width: ListView.view.width
                        height: 36
                        radius: 8
                        color: modelData.active
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                               : (planMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                        border.width: modelData.active ? 1 : 0
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                        RowLayout {
                            anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10; spacing: 8
                            FluentIcon { glyph: "\uE945"; size: 14; color: modelData.active ? Theme.accent : Theme.textPrimary }
                            Text {
                                Layout.fillWidth: true
                                text: modelData.name
                                font.pixelSize: 12
                                font.bold: modelData.active
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            FluentIcon { visible: modelData.active; glyph: "\uE73E"; size: 12; color: Theme.accent }
                        }

                        MouseArea {
                            id: planMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.setPowerPlan(modelData.guid)
                        }
                    }
                }
            }
        }

        // =============================================================
        // SLIDERS (VOLUME + OUTPUT EXPAND, MIC + INPUT EXPAND, BRIGHTNESS) & APP MIXER
        // =============================================================
        ColumnLayout {
            visible: root.expandedPanel === "" || root.expandedPanel === "input" || root.expandedPanel === "output"
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 7

            // Master Volume Slider + Expand Output Devices button beside %
            StyledRect {
                visible: root.expandedPanel !== "output"
                Layout.fillWidth: true
                Layout.preferredHeight: 40
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

                WheelHandler {
                    onWheel: function(event) { volSlider.nudgeByWheel(event.angleDelta.y) }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    spacing: 6

                    StyledRect {
                        Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 7
                        color: muteMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: Core.muted ? "\uE74F" : (Core.volumePercent > 50 ? "\uE767" : "\uE994")
                            size: 14
                            color: Core.muted ? Theme.error : Theme.textPrimary
                        }
                        MouseArea { id: muteMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.toggleMute() }
                    }

                    FluentSlider {
                        id: volSlider
                        Layout.fillWidth: true
                        Layout.preferredHeight: 30
                        from: 0; to: 100; wheelStep: 5
                        value: Core.volumePercent
                        muted: Core.muted
                        fillColor: Theme.accent
                        handleWheelDirectly: false
                        onValueEdited: function(v) { Core.setVolume(v) }
                    }

                    Text {
                        text: Core.muted ? "Mute" : (volSlider.liveValue + "%")
                        font.pixelSize: 11
                        font.bold: true
                        color: Core.muted ? Theme.error : Theme.textPrimary
                        Layout.preferredWidth: 32
                        horizontalAlignment: Text.AlignRight
                    }

                    // Expand Audio Output Devices button
                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 6
                        color: outExpMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE76C"
                            size: 10
                            color: outExpMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: outExpMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: root.expandedPanel = "output"
                        }
                    }
                }
            }

            // Replace the selected slider in place, keeping the close button over its chevron.
            StyledRect {
                visible: root.expandedPanel === "output" || root.expandedPanel === "input"
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                border.width: 1
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6
                        FluentIcon {
                            Layout.preferredWidth: 26
                            glyph: root.expandedPanel === "input" ? "\uE720" : "\uE7F5"
                            size: 14
                            color: Theme.accent
                        }
                        Text {
                            text: root.expandedPanel === "input" ? "AUDIO INPUT DEVICES (MIC)" : "AUDIO OUTPUT DEVICES"
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textSecondary
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                        }
                        StyledRect {
                            Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 6
                            color: Theme.surfaceContainerHigh
                            FluentIcon { anchors.centerIn: parent; glyph: "\uE711"; size: 10; color: Theme.textSecondary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: root.expandedPanel = "" }
                        }
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        spacing: 5
                        model: root.expandedPanel === "input" ? Core.inputDevices : Core.outputDevices

                        Text {
                            anchors.centerIn: parent
                            visible: parent.count === 0
                            text: root.expandedPanel === "input" ? "No active microphones found" : "No active output devices found"
                            font.pixelSize: 12
                            color: Theme.textSecondary
                        }

                        delegate: StyledRect {
                            required property var modelData
                            width: ListView.view.width
                            height: 36
                            radius: 8
                            color: modelData.is_default
                                   ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                                   : (devMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                            border.width: modelData.is_default ? 1 : 0
                            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                            RowLayout {
                                anchors.fill: parent; anchors.rightMargin: 10; spacing: 6
                                FluentIcon {
                                    Layout.preferredWidth: 26
                                    glyph: root.expandedPanel === "input" ? "\uE720" : "\uE7F5"
                                    size: 14
                                    color: modelData.is_default ? Theme.accent : Theme.textPrimary
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: modelData.name
                                    font.pixelSize: 12
                                    font.bold: modelData.is_default
                                    color: Theme.textPrimary
                                    elide: Text.ElideRight
                                }
                                FluentIcon {
                                    visible: modelData.is_default
                                    glyph: "\uE73E"
                                    size: 12
                                    color: Theme.accent
                                }
                            }

                            MouseArea {
                                id: devMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: Core.setDefaultAudioDevice(modelData.id, root.expandedPanel === "input")
                            }
                        }
                    }
                }
            }

            // Microphone Slider + Expand Input Devices button beside %
            StyledRect {
                visible: root.expandedPanel === "" && Core.hasMic
                Layout.fillWidth: true
                Layout.preferredHeight: 40
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

                WheelHandler {
                    onWheel: function(event) { micSlider.nudgeByWheel(event.angleDelta.y) }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 8
                    spacing: 6

                    StyledRect {
                        Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 7
                        color: micMuteMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: (Core.micMuted || micSlider.liveValue <= 0) ? "\uF781" : "\uE720"
                            size: 14
                            color: (Core.micMuted || micSlider.liveValue <= 0) ? Theme.error : Theme.textPrimary
                        }
                        MouseArea { id: micMuteMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.toggleMicMute() }
                    }

                    FluentSlider {
                        id: micSlider
                        Layout.fillWidth: true
                        Layout.preferredHeight: 30
                        from: 0; to: 100; wheelStep: 5
                        value: Core.micVolumePercent
                        muted: Core.micMuted || Core.micVolumePercent <= 0
                        fillColor: Theme.accent
                        handleWheelDirectly: false
                        onValueEdited: function(v) { Core.setMicVolume(v) }
                    }

                    Text {
                        text: (Core.micMuted || micSlider.liveValue <= 0) ? "Mute" : (micSlider.liveValue + "%")
                        font.pixelSize: 11
                        font.bold: true
                        color: (Core.micMuted || micSlider.liveValue <= 0) ? Theme.error : Theme.textPrimary
                        Layout.preferredWidth: 32
                        horizontalAlignment: Text.AlignRight
                    }

                    // Expand Audio Input (Mic) Devices button
                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 6
                        color: inExpMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE76C"
                            size: 10
                            color: inExpMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: inExpMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                            onClicked: root.expandedPanel = "input"
                        }
                    }
                }
            }

            // Display Brightness Slider Card (Native COM WMI, zero blink!)
            StyledRect {
                objectName: "brightnessCard"
                visible: Core.brightnessSupported && root.expandedPanel === ""
                Layout.fillWidth: true
                Layout.preferredHeight: 40
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

                WheelHandler {
                    onWheel: function(event) { brightSlider.nudgeByWheel(event.angleDelta.y) }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 12
                    spacing: 6

                    Item {
                        Layout.preferredWidth: 26; Layout.preferredHeight: 26
                        BrightnessIcon { objectName: "brightnessIcon"; anchors.centerIn: parent; percent: brightSlider.liveValue }
                    }

                    FluentSlider {
                        id: brightSlider
                        Layout.fillWidth: true
                        Layout.preferredHeight: 30
                        from: 0; to: 100; wheelStep: 5
                        value: Core.brightnessPercent
                        fillColor: Theme.accentSecondary
                        handleWheelDirectly: false
                        onValueEdited: function(v) { Core.setBrightness(v) }
                    }

                    Text {
                        text: brightSlider.liveValue + "%"
                        font.pixelSize: 11
                        font.bold: true
                        color: Theme.textPrimary
                        Layout.preferredWidth: 32
                        horizontalAlignment: Text.AlignRight
                    }
                }
            }

            // Per-App Audio Mixer Card
            StyledRect {
                visible: root.expandedPanel === ""
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)
                border.width: 1
                border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 9
                    spacing: 4

                    Row {
                        spacing: 6
                        FluentIcon { glyph: "\uE9E9"; size: 12; color: Theme.accent }
                        Text { text: "APP VOLUME MIXER"; font.pixelSize: 10; font.weight: Font.DemiBold; color: Theme.textSecondary }
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        spacing: 3
                        model: Core.audioSessions

                        Text {
                            anchors.centerIn: parent
                            visible: parent.count === 0
                            text: "No active audio apps running"
                            font.pixelSize: 12
                            color: Theme.textSecondary
                        }

                        delegate: RowLayout {
                            required property var modelData
                            width: ListView.view.width
                            height: 30
                            spacing: 7

                            StyledRect {
                                Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 7
                                color: modelData.muted
                                       ? Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.45)
                                       : (appMuteMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                                border.width: modelData.muted ? 1 : 0
                                border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                                Image {
                                    id: mixerAppIcon
                                    anchors.centerIn: parent
                                    width: 18
                                    height: 18
                                    sourceSize.width: 24
                                    sourceSize.height: 24
                                    smooth: true
                                    asynchronous: true
                                    source: (modelData.exe_path && modelData.exe_path.length > 0)
                                            ? ("image://appicon/" + encodeURIComponent(modelData.exe_path))
                                            : ""
                                    visible: status === Image.Ready
                                    opacity: modelData.muted ? 0.25 : 1.0
                                }

                                // Greyed-out monochrome veil + mute slash when muted
                                Rectangle {
                                    visible: modelData.muted && mixerAppIcon.status === Image.Ready
                                    anchors.centerIn: parent
                                    width: 18
                                    height: 18
                                    radius: 4
                                    color: Qt.rgba(0.45, 0.46, 0.50, 0.45)
                                }

                                Rectangle {
                                    visible: modelData.muted
                                    anchors.centerIn: parent
                                    width: 20
                                    height: 2
                                    radius: 1
                                    rotation: -45
                                    color: Theme.error
                                }

                                FluentIcon {
                                    anchors.centerIn: parent
                                    visible: mixerAppIcon.status !== Image.Ready
                                    glyph: modelData.muted ? "\uE74F" : "\uE994"
                                    size: 13
                                    color: modelData.muted ? Theme.textSecondary : Theme.textPrimary
                                    opacity: modelData.muted ? 0.4 : 1.0
                                }

                                MouseArea {
                                    id: appMuteMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.toggleAppMute(modelData.pid)
                                }
                            }

                            Text {
                                Layout.preferredWidth: 82
                                text: modelData.name
                                font.pixelSize: 11
                                font.weight: Font.Medium
                                color: modelData.muted ? Theme.textSecondary : Theme.textPrimary
                                opacity: modelData.muted ? 0.55 : 1.0
                                elide: Text.ElideRight
                            }

                            FluentSlider {
                                id: appSlider
                                Layout.fillWidth: true
                                Layout.preferredHeight: 26
                                trackHeight: 5
                                from: 0; to: 100; wheelStep: 5
                                value: modelData.volume_percent
                                muted: modelData.muted
                                fillColor: Theme.accent
                                onValueEdited: function(v) { Core.setAppVolume(modelData.pid, v) }
                            }

                            Text {
                                Layout.preferredWidth: 30
                                horizontalAlignment: Text.AlignRight
                                text: modelData.muted ? "M" : (appSlider.liveValue + "%")
                                font.pixelSize: 10
                                font.bold: true
                                color: modelData.muted ? Theme.error : Theme.textSecondary
                            }
                        }
                    }
                }
            }
        }
    }
}
