import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import CelestiaUI

// Desktop Widgets & Custom Widget SDK Drawer — synced with Settings -> Desktop & Clock (excluding Startup/Gaming/Low-Mem).
Item {
    id: root

    function presentationValue(key, fallback) {
        const cfg = Core.presentationConfig || ({})
        return cfg[key] === undefined ? fallback : cfg[key]
    }

    function patchPresentation(key, value) {
        let patch = {}
        patch[key] = value
        Core.updatePresentationConfig(patch)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        Flickable {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: width
            contentHeight: contentCol.implicitHeight + 6
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: Controls.ScrollBar { width: 4 }

            ColumnLayout {
                id: contentCol
                width: parent.width - 6
                spacing: 8

                // 1. Lock / Unlock Desktop Widget Positions (synced with Settings -> Desktop & Clock)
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
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 9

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
                            Layout.preferredWidth: 38
                            Layout.preferredHeight: 20
                            radius: 10
                            color: (!Core.widgetsEditMode) ? Theme.accent : Theme.surfaceContainerHigh
                            Rectangle {
                                width: 14; height: 14; radius: 7
                                anchors.verticalCenter: parent.verticalCenter
                                x: (!Core.widgetsEditMode) ? (parent.width - width - 3) : 3
                                color: (!Core.widgetsEditMode) ? Theme.textOnAccent : Theme.textSecondary
                                Behavior on x { Anim { duration: 150 } }
                            }
                        }
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Core.setWidgetsEditMode(!Core.widgetsEditMode)
                    }
                }

                // 2. DESKTOP CLOCK Card (12H/24H + Auto-Place + Styles + Smooth Glide + Dur/Sens + Easing)
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: Math.max(190, clockRows.implicitHeight + 18)
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: clockRows
                        anchors.fill: parent
                        anchors.margins: 9
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 22
                            spacing: 5
                            FluentIcon { glyph: "\uE823"; size: 12; color: Theme.accent }
                            Text {
                                text: "DESKTOP CLOCK"
                                font.pixelSize: 10
                                font.bold: true
                                color: Theme.textSecondary
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                            }
                            StyledRect {
                                Layout.preferredWidth: tfLabel.implicitWidth + 14
                                Layout.preferredHeight: 22
                                radius: 7
                                color: Core.timeFormat12h ? Theme.accent : Theme.surfaceContainerHigh
                                Text {
                                    id: tfLabel
                                    anchors.centerIn: parent
                                    text: Core.timeFormat12h ? "12H AM/PM" : "24H Format"
                                    font.pixelSize: 9
                                    font.bold: true
                                    color: Core.timeFormat12h ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setTimeFormat12h(!Core.timeFormat12h)
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: apLabel.implicitWidth + 14
                                Layout.preferredHeight: 22
                                radius: 7
                                color: Core.clockAutoPlace ? Theme.accent : Theme.surfaceContainerHigh
                                Text {
                                    id: apLabel
                                    anchors.centerIn: parent
                                    text: Core.clockAutoPlace ? "Auto-Place" : "Manual Pos"
                                    font.pixelSize: 9
                                    font.bold: true
                                    color: Core.clockAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.setClockAutoPlace(!Core.clockAutoPlace)
                                }
                            }
                        }

                        DesktopStylePicker { target: "clock"; labelSize: 10 }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Text { text: "Smooth Glide"; font.pixelSize: 11; color: Theme.textPrimary }
                            StyledRect {
                                Layout.preferredWidth: 36; Layout.preferredHeight: 18; radius: 9
                                color: Core.clockSmoothAutoPlace ? Theme.accent : Theme.surfaceContainerHigh
                                Rectangle {
                                    width: 12; height: 12; radius: 6; anchors.verticalCenter: parent.verticalCenter
                                    x: Core.clockSmoothAutoPlace ? (parent.width - width - 3) : 3
                                    color: Core.clockSmoothAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                                    Behavior on x { Anim { duration: 150 } }
                                }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.updateClockAnimConfig(
                                        !Core.clockSmoothAutoPlace,
                                        Core.clockAutoPlaceDurationMs,
                                        Core.clockAutoPlaceEasing,
                                        Core.clockAutoPlaceSensitivityPx
                                    )
                                }
                            }
                            Item { Layout.fillWidth: true }
                        }

                        // Duration & Sensitivity compact steppers (matching Settings -> Desktop & Clock)
                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Text { text: "Dur:"; font.pixelSize: 10; color: Theme.textSecondary }
                                Text { text: Core.clockAutoPlaceDurationMs + "ms"; font.pixelSize: 10; font.bold: true; color: Theme.accent; Layout.fillWidth: true }
                                StyledRect {
                                    Layout.preferredWidth: 22; Layout.preferredHeight: 20; radius: 5; color: Theme.surfaceContainerHigh
                                    Text { anchors.centerIn: parent; text: "-"; font.bold: true; color: Theme.textPrimary }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Math.max(150, Core.clockAutoPlaceDurationMs - 80), Core.clockAutoPlaceEasing, Core.clockAutoPlaceSensitivityPx)
                                    }
                                }
                                StyledRect {
                                    Layout.preferredWidth: 22; Layout.preferredHeight: 20; radius: 5; color: Theme.surfaceContainerHigh
                                    Text { anchors.centerIn: parent; text: "+"; font.bold: true; color: Theme.textPrimary }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Math.min(1200, Core.clockAutoPlaceDurationMs + 80), Core.clockAutoPlaceEasing, Core.clockAutoPlaceSensitivityPx)
                                    }
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 4
                                Text { text: "Sens:"; font.pixelSize: 10; color: Theme.textSecondary }
                                Text { text: Core.clockAutoPlaceSensitivityPx + "px"; font.pixelSize: 10; font.bold: true; color: Theme.accent; Layout.fillWidth: true }
                                StyledRect {
                                    Layout.preferredWidth: 22; Layout.preferredHeight: 20; radius: 5; color: Theme.surfaceContainerHigh
                                    Text { anchors.centerIn: parent; text: "-"; font.bold: true; color: Theme.textPrimary }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, Core.clockAutoPlaceEasing, Math.max(8, Core.clockAutoPlaceSensitivityPx - 8))
                                    }
                                }
                                StyledRect {
                                    Layout.preferredWidth: 22; Layout.preferredHeight: 20; radius: 5; color: Theme.surfaceContainerHigh
                                    Text { anchors.centerIn: parent; text: "+"; font.bold: true; color: Theme.textPrimary }
                                    MouseArea {
                                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.updateClockAnimConfig(Core.clockSmoothAutoPlace, Core.clockAutoPlaceDurationMs, Core.clockAutoPlaceEasing, Math.min(96, Core.clockAutoPlaceSensitivityPx + 8))
                                    }
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Repeater {
                                model: [
                                    { id: "out_cubic", label: "Cubic" },
                                    { id: "out_quint", label: "Quint" },
                                    { id: "in_out_cubic", label: "Smooth" },
                                    { id: "out_back", label: "Spring" }
                                ]
                                delegate: StyledRect {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 22
                                    radius: 6
                                    readonly property bool active: Core.clockAutoPlaceEasing === modelData.id
                                    color: active ? Theme.accent : Theme.surfaceContainerHigh
                                    Text {
                                        anchors.centerIn: parent
                                        text: modelData.label
                                        font.pixelSize: 10
                                        font.bold: active
                                        color: active ? Theme.textOnAccent : Theme.textSecondary
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.updateClockAnimConfig(
                                            Core.clockSmoothAutoPlace,
                                            Core.clockAutoPlaceDurationMs,
                                            modelData.id,
                                            Core.clockAutoPlaceSensitivityPx
                                        )
                                    }
                                }
                            }
                        }
                    }
                }

                // 3. Widget Styles Showcase Card (Surface + Now Playing + Media Title Motion + System Monitor)
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: widgetStyleRows.implicitHeight + 20
                    radius: Theme.radiusSmall
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    ColumnLayout {
                        id: widgetStyleRows
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 7

                        Text { text: "WIDGET SURFACE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "surface"; labelSize: 10 }

                        Text { text: "NOW PLAYING CARD STYLE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "media"; labelSize: 10 }

                        Text { text: "MEDIA TITLE MOTION"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                        GridLayout {
                            Layout.fillWidth: true
                            columns: 3
                            columnSpacing: 4
                            rowSpacing: 4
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
                                    Text {
                                        anchors.centerIn: parent
                                        width: parent.width - 6
                                        horizontalAlignment: Text.AlignHCenter
                                        elide: Text.ElideRight
                                        text: modelData.label
                                        font.pixelSize: 9
                                        font.bold: active
                                        color: active ? Theme.textOnAccent : Theme.textPrimary
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: root.patchPresentation("media_title_animation", modelData.id)
                                    }
                                }
                            }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Text { Layout.fillWidth: true; text: "Scroll speed"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                            Text { text: root.presentationValue("media_title_speed", 35) + " px/s"; font.pixelSize: 10; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 20
                            from: 10; to: 150; wheelStep: 5
                            value: root.presentationValue("media_title_speed", 35)
                            enabled: root.presentationValue("media_title_animation", "scroll-hold") !== "none"
                            onValueEdited: function(val) { root.patchPresentation("media_title_speed", val) }
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            Text { Layout.fillWidth: true; text: "Hold at each end"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                            Text { text: root.presentationValue("media_title_hold_ms", 2500) + " ms"; font.pixelSize: 10; font.bold: true; color: Theme.accent }
                        }
                        FluentSlider {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 20
                            from: 250; to: 10000; wheelStep: 250
                            value: root.presentationValue("media_title_hold_ms", 2500)
                            enabled: root.presentationValue("media_title_animation", "scroll-hold") === "scroll-hold"
                            onValueEdited: function(val) { root.patchPresentation("media_title_hold_ms", val) }
                        }

                        Text { text: "SYSTEM MONITOR STYLE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                        DesktopStylePicker { target: "system"; labelSize: 10 }
                    }
                }

                // 4. Desktop Widgets Enable/Disable Cards (clean 8px gap from styles card above)
                Repeater {
                    model: Core.desktopWidgets
                    delegate: StyledRect {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 48
                        radius: Theme.radiusSmall
                        color: modelData.enabled
                               ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.16)
                               : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
                        border.width: 1
                        border.color: modelData.enabled
                                      ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.5)
                                      : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.3)

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 10
                            spacing: 9

                            StyledRect {
                                Layout.preferredWidth: 30
                                Layout.preferredHeight: 30
                                radius: 9
                                color: modelData.enabled ? Theme.accent : Theme.surfaceContainerHigh
                                FluentIcon {
                                    anchors.centerIn: parent
                                    glyph: modelData.kind === "custom_qml"
                                           ? "\uE943"
                                           : (modelData.id === "builtin:clock"
                                              ? "\uE823"
                                              : (modelData.id === "builtin:system" ? "\uE9D9" : "\uEC4F"))
                                    size: 13
                                    color: modelData.enabled ? Theme.textOnAccent : Theme.textPrimary
                                }
                            }

                            Column {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    width: parent.width
                                    text: modelData.name
                                    font.pixelSize: 12
                                    font.bold: true
                                    color: Theme.textPrimary
                                    elide: Text.ElideRight
                                }
                                Text {
                                    width: parent.width
                                    text: modelData.kind === "custom_qml"
                                          ? ("Custom QML" + (modelData.has_provider ? " • Tier-2 Provider" : ""))
                                          : ("Built-in • " + modelData.width + "×" + modelData.height)
                                    font.pixelSize: 10
                                    color: Theme.textSecondary
                                    elide: Text.ElideRight
                                }
                            }

                            StyledRect {
                                Layout.preferredWidth: 40
                                Layout.preferredHeight: 20
                                radius: 10
                                color: modelData.enabled ? Theme.accent : Theme.surfaceContainerHigh

                                Rectangle {
                                    width: 14; height: 14; radius: 7
                                    anchors.verticalCenter: parent.verticalCenter
                                    x: modelData.enabled ? (parent.width - width - 3) : 3
                                    color: modelData.enabled ? Theme.textOnAccent : Theme.textSecondary
                                    Behavior on x { Anim { duration: 150 } }
                                }
                            }
                        }

                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.setWidgetEnabled(modelData.id, !modelData.enabled)
                        }
                    }
                }
            }
        }

        // 5. Bottom Actions Row (Widgets Folder / Reload / Reset — matching Settings -> Desktop & Clock)
        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 32
                radius: Theme.radiusSmall
                color: openDirMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                Row {
                    anchors.centerIn: parent
                    spacing: 5
                    FluentIcon { glyph: "\uE8B7"; size: 12; color: Theme.accent }
                    Text { text: "Widgets Folder"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                }
                MouseArea {
                    id: openDirMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: Core.openWidgetsDir()
                }
            }

            StyledRect {
                Layout.preferredWidth: 74
                Layout.preferredHeight: 32
                radius: Theme.radiusSmall
                color: reloadWMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                Row {
                    anchors.centerIn: parent
                    spacing: 4
                    FluentIcon { glyph: "\uE72C"; size: 11; color: reloadWMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                    Text { text: "Reload"; font.pixelSize: 11; font.bold: true; color: reloadWMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                }
                MouseArea {
                    id: reloadWMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: Core.reloadWidgets()
                }
            }

            StyledRect {
                Layout.preferredWidth: 64
                Layout.preferredHeight: 32
                radius: Theme.radiusSmall
                color: resetMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                Row {
                    anchors.centerIn: parent
                    spacing: 4
                    FluentIcon { glyph: "\uE777"; size: 11; color: Theme.textSecondary }
                    Text { text: "Reset"; font.pixelSize: 11; color: Theme.textSecondary }
                }
                MouseArea {
                    id: resetMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: Core.resetWidgetPositions()
                }
            }
        }
    }
}
