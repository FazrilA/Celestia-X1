import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Native Windows 11 Power Menu Drawer: Sleep, Lock, Restart, Shutdown (+ Safe Exit Celestia-X1).
// Restart & Shutdown require a clean second confirmation tap to prevent accidental clicks.
Item {
    id: root

    signal closeRequested()
    property string pendingConfirm: "" // "" | "restart" | "shutdown"

    Timer {
        id: confirmResetTimer
        interval: 4500
        onTriggered: root.pendingConfirm = ""
    }

    function triggerOrConfirm(action) {
        if (action === "lock" || action === "sleep") {
            root.pendingConfirm = ""
            root.closeRequested()
            Core.powerAction(action)
            return
        }
        if (root.pendingConfirm === action) {
            root.pendingConfirm = ""
            confirmResetTimer.stop()
            root.closeRequested()
            Core.powerAction(action)
        } else {
            root.pendingConfirm = action
            confirmResetTimer.restart()
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 10

        // 2x2 Power Action Tiles (Sleep, Lock, Restart, Shutdown)
        GridLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            columns: 2
            uniformCellWidths: true
            rowSpacing: 8
            columnSpacing: 8

            // Sleep
            StyledRect {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 62
                radius: Theme.radiusSmall
                color: sleepMa.containsMouse
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                border.width: 1
                border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                Column {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        glyph: "\uE708"
                        size: 20
                        color: sleepMa.containsMouse ? Theme.textOnAccent : Theme.accent
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: "Sleep"
                        font.pixelSize: 12
                        font.bold: true
                        color: sleepMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                    }
                }
                MouseArea {
                    id: sleepMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.triggerOrConfirm("sleep")
                }
            }

            // Lock
            StyledRect {
                objectName: "lockButton"
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 62
                radius: Theme.radiusSmall
                color: lockMa.containsMouse
                       ? Theme.accent
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
                border.width: 1
                border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                Column {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        glyph: "\uE72E"
                        size: 20
                        color: lockMa.containsMouse ? Theme.textOnAccent : Theme.accentSecondary
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: "Lock"
                        font.pixelSize: 12
                        font.bold: true
                        color: lockMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                    }
                }
                MouseArea {
                    id: lockMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.triggerOrConfirm("lock")
                }
            }

            // Restart
            StyledRect {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 62
                radius: Theme.radiusSmall
                color: root.pendingConfirm === "restart"
                       ? Theme.warning
                       : (restartMa.containsMouse
                          ? Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.25)
                          : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88))
                border.width: 1
                border.color: root.pendingConfirm === "restart"
                              ? Theme.warning
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                Column {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        glyph: "\uE777"
                        size: 20
                        color: root.pendingConfirm === "restart" ? Theme.background : Theme.warning
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: root.pendingConfirm === "restart" ? "Confirm?" : "Restart"
                        font.pixelSize: 12
                        font.bold: true
                        color: root.pendingConfirm === "restart" ? Theme.background : Theme.textPrimary
                    }
                }
                MouseArea {
                    id: restartMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.triggerOrConfirm("restart")
                }
            }

            // Shutdown
            StyledRect {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.minimumHeight: 62
                radius: Theme.radiusSmall
                color: root.pendingConfirm === "shutdown"
                       ? Theme.error
                       : (shutdownMa.containsMouse
                          ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.25)
                          : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88))
                border.width: 1
                border.color: root.pendingConfirm === "shutdown"
                              ? Theme.error
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                Column {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.horizontalCenter: parent.horizontalCenter
                        glyph: "\uE7E8"
                        size: 20
                        color: root.pendingConfirm === "shutdown" ? Theme.background : Theme.error
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: root.pendingConfirm === "shutdown" ? "Confirm?" : "Shutdown"
                        font.pixelSize: 12
                        font.bold: true
                        color: root.pendingConfirm === "shutdown" ? Theme.background : Theme.textPrimary
                    }
                }
                MouseArea {
                    id: shutdownMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.triggerOrConfirm("shutdown")
                }
            }
        }

        // Shell Controls Row: Restart Shell + Exit Shell (fixed 34px height, aligned icons)
        RowLayout {
            Layout.fillWidth: true
            uniformCellSizes: true
            Layout.fillHeight: false
            Layout.minimumHeight: 34
            Layout.preferredHeight: 34
            Layout.maximumHeight: 34
            spacing: 8

            StyledRect {
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.radiusSmall
                color: restartShellMa.containsMouse
                       ? Theme.surfaceContainerHigh
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72)
                border.width: 1
                border.color: restartShellMa.containsMouse
                              ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25)

                Row {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: "\uE72C"
                        size: 12
                        color: restartShellMa.containsMouse ? Theme.accent : Theme.textSecondary
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: "Restart Shell"
                        font.pixelSize: 11
                        font.weight: Font.Medium
                        color: restartShellMa.containsMouse ? Theme.textPrimary : Theme.textSecondary
                    }
                }
                MouseArea {
                    id: restartShellMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        root.closeRequested()
                        Core.restartShell()
                    }
                }
            }

            StyledRect {
                objectName: "exitShellButton"
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: Theme.radiusSmall
                color: exitMa.containsMouse
                       ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.20)
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72)
                border.width: 1
                border.color: exitMa.containsMouse
                              ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.55)
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25)

                Row {
                    anchors.centerIn: parent
                    spacing: 6
                    FluentIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        glyph: "\uE7E8"
                        size: 12
                        color: exitMa.containsMouse ? Theme.error : Theme.textSecondary
                    }
                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        text: "Exit Shell"
                        font.pixelSize: 11
                        font.weight: Font.Medium
                        color: exitMa.containsMouse ? Theme.error : Theme.textSecondary
                    }
                }
                MouseArea {
                    id: exitMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.quitShell()
                }
            }
        }
    }
}
