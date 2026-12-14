import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Right-Click Virtual Desktop Context Popout: Rename & Delete Desktop.
Item {
    id: root

    property int desktopIndex: 1
    property string desktopName: "Desktop 1"
    signal closeRequested()

    onDesktopNameChanged: {
        nameInput.text = desktopName
    }

    function submitRename() {
        const trimmed = nameInput.text.trim()
        if (trimmed.length > 0) {
            Core.renameDesktop(desktopIndex, trimmed)
            root.closeRequested()
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 10

        Text {
            text: "RENAME DESKTOP #" + root.desktopIndex
            font.pixelSize: 10
            font.bold: true
            color: Theme.textSecondary
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 34
                radius: 8
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.9)
                border.width: 1
                border.color: nameInput.activeFocus ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.45)

                TextInput {
                    id: nameInput
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    verticalAlignment: TextInput.AlignVCenter
                    color: Theme.textPrimary
                    selectionColor: Theme.accent
                    selectedTextColor: Theme.textOnAccent
                    font.pixelSize: 12
                    clip: true
                    text: root.desktopName
                    Keys.onReturnPressed: root.submitRename()
                    Keys.onEnterPressed: root.submitRename()
                    Keys.onEscapePressed: root.closeRequested()
                }
            }

            StyledRect {
                Layout.preferredWidth: 56
                Layout.preferredHeight: 34
                radius: 8
                color: Theme.accent
                Text {
                    anchors.centerIn: parent
                    text: "Save"
                    font.pixelSize: 11
                    font.bold: true
                    color: Theme.textOnAccent
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.submitRename()
                }
            }
        }

        Rectangle {
            Layout.fillWidth: true
            height: 1
            color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.3)
        }

        // Delete Desktop button (safely disabled if only 1 desktop exists)
        StyledRect {
            readonly property bool canDelete: Core.desktops && Core.desktops.length > 1
            Layout.fillWidth: true
            Layout.preferredHeight: 36
            radius: 9
            opacity: canDelete ? 1.0 : 0.45
            color: (canDelete && delMa.containsMouse)
                   ? Theme.error
                   : Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.18)
            border.width: 1
            border.color: Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.55)

            Row {
                anchors.centerIn: parent
                spacing: 6
                FluentIcon {
                    glyph: "\uE74D"
                    size: 13
                    color: (parent.parent.canDelete && delMa.containsMouse) ? Theme.background : Theme.error
                }
                Text {
                    text: parent.parent.canDelete ? "Delete Desktop" : "Cannot Delete Last Desktop"
                    font.pixelSize: 12
                    font.bold: true
                    color: (parent.parent.canDelete && delMa.containsMouse) ? Theme.background : Theme.error
                }
            }

            MouseArea {
                id: delMa
                anchors.fill: parent
                hoverEnabled: true
                enabled: parent.canDelete
                cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
                onClicked: {
                    Core.deleteDesktop(root.desktopIndex)
                    root.closeRequested()
                }
            }
        }
    }
}
