import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Left Bar Right-Click Context Menu: Task Manager, Windows Settings, and Reload Config.
Item {
    id: root

    signal closeRequested()
    signal openWidgetsManagerRequested()
    signal openSettingsRequested()

    ColumnLayout {
        anchors.fill: parent
        spacing: 6

        // 1. Task Manager (Primary quick action!)
        StyledRect {
            objectName: "taskManagerButton"
            Layout.fillWidth: true
            Layout.preferredHeight: 36
            radius: 9
            color: tmMa.containsMouse
                   ? Theme.accent
                   : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 9
                FluentIcon { glyph: "\uE9D9"; size: 14; color: tmMa.containsMouse ? Theme.textOnAccent : Theme.accent }
                Text {
                    Layout.fillWidth: true
                    text: "Task Manager"
                    font.pixelSize: 12
                    font.bold: true
                    color: tmMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                }
            }
            MouseArea {
                id: tmMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    root.closeRequested()
                    Core.launchApp("taskmgr.exe")
                }
            }
        }

        // 1a. Shell Settings (Widgets Show/Hide, Lock Positions, Crypto Watchlist, Clock Styles!)
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            radius: 9
            color: shSetMa.containsMouse
                   ? Theme.accent
                   : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 9
                FluentIcon { glyph: "\uE713"; size: 13; color: shSetMa.containsMouse ? Theme.textOnAccent : Theme.accent }
                Text { Layout.fillWidth: true; text: "Shell Settings"; font.pixelSize: 12; font.bold: true; color: shSetMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
            }
            MouseArea {
                id: shSetMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.openSettingsRequested()
            }
        }

        // 1b. Desktop Widgets & Custom Plugins Manager
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            radius: 9
            color: widMa.containsMouse
                   ? Theme.surfaceContainerHigh
                   : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 9
                FluentIcon { glyph: "\uF0E2"; size: 13; color: Theme.accentSecondary }
                Text { Layout.fillWidth: true; text: "Desktop Widgets"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
            }
            MouseArea {
                id: widMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.openWidgetsManagerRequested()
            }
        }

        // 2. Windows Settings
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            radius: 9
            color: setMa.containsMouse
                   ? Theme.surfaceContainerHigh
                   : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 9
                FluentIcon { glyph: "\uE713"; size: 13; color: Theme.textPrimary }
                Text { Layout.fillWidth: true; text: "Windows Settings"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
            }
            MouseArea {
                id: setMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    root.closeRequested()
                    Core.openSystemSettings("ms-settings:")
                }
            }
        }

        // 3. Reload Config
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 34
            radius: 9
            color: relMa.containsMouse
                   ? Theme.surfaceContainerHigh
                   : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 9
                FluentIcon { glyph: "\uE72C"; size: 13; color: Theme.textPrimary }
                Text { Layout.fillWidth: true; text: "Reload Config"; font.pixelSize: 12; font.bold: true; color: Theme.textPrimary }
            }
            MouseArea {
                id: relMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    root.closeRequested()
                    Core.reloadConfig()
                }
            }
        }

    }
}
