import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import CelestiaUI

// Phase 4 + end-4 Clock: Desktop Widgets & 2-Tier Custom Widget SDK Manager.
Item {
    id: root

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // Edit Mode Toggle + Reset Positions Row
        RowLayout {
            Layout.fillWidth: true
            spacing: 7

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 36
                radius: Theme.radiusSmall
                color: Core.widgetsEditMode
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.88)

                Row {
                    anchors.centerIn: parent
                    spacing: 7
                    FluentIcon {
                        glyph: Core.widgetsEditMode ? "\uE73E" : "\uE70F"
                        size: 13
                        color: Core.widgetsEditMode ? Theme.textOnAccent : Theme.textPrimary
                    }
                    Text {
                        text: Core.widgetsEditMode ? "Done Editing Layout" : "Edit / Drag Widgets"
                        font.pixelSize: 12
                        font.bold: true
                        color: Core.widgetsEditMode ? Theme.textOnAccent : Theme.textPrimary
                    }
                }

                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.setWidgetsEditMode(!Core.widgetsEditMode)
                }
            }

            StyledRect {
                Layout.preferredWidth: 66
                Layout.preferredHeight: 36
                radius: Theme.radiusSmall
                color: resetMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                Row {
                    anchors.centerIn: parent
                    spacing: 4
                    FluentIcon { glyph: "\uE777"; size: 11; color: Theme.textPrimary }
                    Text { text: "Reset"; font.pixelSize: 11; color: Theme.textPrimary }
                }
                MouseArea {
                    id: resetMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.resetWidgetPositions()
                }
            }
        }

        component StylesHeader: StyledRect {
            width: ListView.view.width
            height: styles.implicitHeight + 18
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

            ColumnLayout {
                id: styles
                anchors.fill: parent
                anchors.margins: 9
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    FluentIcon { glyph: "\uE823"; size: 12; color: Theme.accent }
                    Text {
                        text: "DESKTOP CLOCK"
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.textSecondary
                        Layout.fillWidth: true
                    }

                    // Smart Auto-Place on Wallpaper negative space toggle
                    StyledRect {
                        Layout.preferredWidth: autoPlaceRow.implicitWidth + 14
                        Layout.preferredHeight: 22
                        radius: 7
                        color: Core.clockAutoPlace ? Theme.accent : Theme.surfaceContainerHigh
                        Row {
                            id: autoPlaceRow
                            anchors.centerIn: parent
                            spacing: 4
                            FluentIcon {
                                glyph: "\uE945"
                                size: 10
                                color: Core.clockAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                            }
                            Text {
                                text: Core.clockAutoPlace ? "Smart Auto" : "Manual Pos"
                                font.pixelSize: 9
                                font.bold: true
                                color: Core.clockAutoPlace ? Theme.textOnAccent : Theme.textSecondary
                            }
                        }
                        MouseArea {
                            anchors.fill: parent
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.setClockAutoPlace(!Core.clockAutoPlace)
                        }
                    }
                }

                DesktopStylePicker { target: "clock"; labelSize: 11 }
                Text { text: "WIDGET SURFACE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                DesktopStylePicker { target: "surface"; labelSize: 11 }
                Text { text: "NOW PLAYING CARD STYLE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                DesktopStylePicker { target: "media"; labelSize: 11 }
                Text { text: "SYSTEM MONITOR STYLE"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                DesktopStylePicker { target: "system"; labelSize: 11 }
            }
        }

        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 6
            model: Core.desktopWidgets
            boundsBehavior: Flickable.StopAtBounds
            Controls.ScrollBar.vertical: Controls.ScrollBar { width: 4 }
            header: StylesHeader {}

            delegate: StyledRect {
                required property var modelData
                width: ListView.view.width
                height: 48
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

                    // Toggle Switch Pill
                    StyledRect {
                        Layout.preferredWidth: 40
                        Layout.preferredHeight: 20
                        radius: 10
                        color: modelData.enabled ? Theme.accent : Theme.surfaceContainerHigh

                        Rectangle {
                            width: 14
                            height: 14
                            radius: 7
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

        // Custom Widget SDK Actions Row
        RowLayout {
            Layout.fillWidth: true
            spacing: 7

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 34
                radius: Theme.radiusSmall
                color: openDirMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                Row {
                    anchors.centerIn: parent; spacing: 6
                    FluentIcon { glyph: "\uE8B7"; size: 12; color: Theme.accent }
                    Text { text: "Open Widgets Folder"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                }
                MouseArea {
                    id: openDirMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: Core.openWidgetsDir()
                }
            }

            StyledRect {
                Layout.preferredWidth: 104
                Layout.preferredHeight: 34
                radius: Theme.radiusSmall
                color: reloadWMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                Row {
                    anchors.centerIn: parent; spacing: 5
                    FluentIcon { glyph: "\uE72C"; size: 11; color: reloadWMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                    Text { text: "Hot Reload"; font.pixelSize: 11; font.bold: true; color: reloadWMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                }
                MouseArea {
                    id: reloadWMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: Core.reloadWidgets()
                }
            }
        }
    }
}
