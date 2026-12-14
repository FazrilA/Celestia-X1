import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Native Windows Storage & Disk Drives Popout (YASB Disk parity):
// - Shows all fixed & removable Windows volumes with label, used/total/free GB, and threshold-colored bar
// - Click any drive row to open directly in File Explorer
// - Click the bar badge button to set which drive letter displays on the Left Bar Disk pill
Item {
    id: root

    signal closeRequested()

    function usageColor(pct) {
        if (pct >= 88) return Theme.error
        if (pct >= 70) return Theme.warning
        return Theme.accent
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 6
            boundsBehavior: Flickable.StopAtBounds
            model: Core.disks

            Text {
                anchors.centerIn: parent
                visible: parent.count === 0
                text: "No disk drives detected"
                font.pixelSize: 11
                color: Theme.textSecondary
            }

            delegate: StyledRect {
                id: driveRow
                required property var modelData
                width: ListView.view.width
                height: 60
                radius: Theme.radiusSmall
                readonly property bool isPrimary: (Core.primaryDiskDrive || "C").toUpperCase() === modelData.letter.toUpperCase()
                readonly property color barCol: root.usageColor(modelData.used_percent)

                color: drvMa.containsMouse
                       ? Theme.surfaceContainerHigh
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                border.width: isPrimary ? 1 : 0
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                MouseArea {
                    id: drvMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        Core.openDrivePath(modelData.letter)
                        root.closeRequested()
                    }
                }

                ColumnLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    anchors.topMargin: 8
                    anchors.bottomMargin: 8
                    spacing: 5

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 7

                        StyledRect {
                            Layout.preferredWidth: 26
                            Layout.preferredHeight: 22
                            radius: 6
                            color: Qt.rgba(driveRow.barCol.r, driveRow.barCol.g, driveRow.barCol.b, 0.22)
                            Text {
                                anchors.centerIn: parent
                                text: modelData.letter + ":"
                                font.pixelSize: 10
                                font.bold: true
                                color: driveRow.barCol
                            }
                        }

                        Column {
                            Layout.fillWidth: true
                            spacing: 0
                            Text {
                                width: parent.width
                                text: (modelData.label && modelData.label.length > 0)
                                      ? modelData.label
                                      : (modelData.removable ? "Removable Drive" : "Local Disk")
                                font.pixelSize: 11
                                font.bold: true
                                color: Theme.textPrimary
                                elide: Text.ElideRight
                            }
                            Text {
                                width: parent.width
                                text: modelData.used_gb.toFixed(1) + " / " + modelData.total_gb.toFixed(1) + " GB  •  " + modelData.free_gb.toFixed(1) + " GB free"
                                font.pixelSize: 9
                                color: Theme.textSecondary
                                elide: Text.ElideRight
                            }
                        }

                        Text {
                            text: modelData.used_percent + "%"
                            font.pixelSize: 11
                            font.bold: true
                            color: driveRow.barCol
                        }

                        StyledRect {
                            Layout.preferredWidth: 24
                            Layout.preferredHeight: 22
                            radius: 6
                            color: driveRow.isPrimary ? Theme.accent : (pinDrvMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surface)
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: "\uE718"
                                size: 10
                                color: driveRow.isPrimary ? Theme.textOnAccent : Theme.textSecondary
                            }
                            MouseArea {
                                id: pinDrvMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: Core.setPrimaryDiskDrive(modelData.letter)
                            }
                        }
                    }

                    // Clean rounded capacity bar
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 5
                        radius: 2.5
                        color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)
                        clip: true

                        Rectangle {
                            width: parent.width * Math.max(0.02, Math.min(1.0, modelData.used_percent / 100.0))
                            height: parent.height
                            radius: 2.5
                            color: driveRow.barCol
                            Behavior on width { Anim { duration: 240 } }
                        }
                    }
                }
            }
        }

        Text {
            Layout.fillWidth: true
            text: "Click a drive to open in Explorer • Pin icon chooses bar drive"
            font.pixelSize: 9
            color: Theme.textSecondary
            opacity: 0.78
            elide: Text.ElideRight
        }
    }
}
