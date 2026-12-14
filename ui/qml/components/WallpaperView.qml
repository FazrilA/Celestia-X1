import QtQuick
import QtQuick.Layouts
import CelestiaUI

// YASB-like Wallpaper Switcher Gallery Popout:
// - Displays thumbnails from the configured wallpaper folder
// - Prev / Random / Next / Browse Folder / Refresh actions
// - Selecting any wallpaper triggers smooth Transition Overlay + single Material You color update!
Item {
    id: root

    signal closeRequested()

    readonly property var wp: Core.wallpapers || ({})
    readonly property var wpItems: wp.items || []
    readonly property string curPath: wp.current_path || ""

    function shortFileName(p) {
        if (!p) return ""
        const parts = p.replace(/\\/g, "/").split("/")
        return parts[parts.length - 1] || p
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // Quick Action Row: Prev / Random / Next / Browse Folder / Refresh
        RowLayout {
            Layout.fillWidth: true
            spacing: 5

            StyledRect {
                Layout.preferredWidth: 32; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                FluentIcon { anchors.centerIn: parent; glyph: "\uE76B"; size: 11; color: Theme.textPrimary }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.cycleWallpaper(-1) }
            }
            StyledRect {
                Layout.fillWidth: true; Layout.preferredHeight: 30; radius: 8; color: Theme.accent
                Row {
                    anchors.centerIn: parent; spacing: 5
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE8B1"; size: 11; color: Theme.textOnAccent }
                    Text { anchors.verticalCenter: parent.verticalCenter; text: "Random"; font.pixelSize: 11; font.bold: true; color: Theme.textOnAccent }
                }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.randomWallpaper() }
            }
            StyledRect {
                Layout.preferredWidth: 32; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                FluentIcon { anchors.centerIn: parent; glyph: "\uE76C"; size: 11; color: Theme.textPrimary }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.cycleWallpaper(1) }
            }
            StyledRect {
                Layout.preferredWidth: 32; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                FluentIcon { anchors.centerIn: parent; glyph: "\uE8B7"; size: 12; color: Theme.textPrimary }
                MouseArea {
                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        const dir = WinSurface.pickFolderDialog("Select Wallpaper Folder")
                        if (dir && dir.length > 0) Core.setWallpaperFolder(dir)
                    }
                }
            }
            StyledRect {
                Layout.preferredWidth: 32; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                FluentIcon { anchors.centerIn: parent; glyph: "\uE72C"; size: 11; color: Theme.textPrimary }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshWallpapers() }
            }
        }

        Text {
            Layout.fillWidth: true
            text: (root.wp.folder || "No folder set") + " (" + root.wpItems.length + ")"
            font.pixelSize: 9
            color: Theme.textSecondary
            elide: Text.ElideMiddle
        }

        GridView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            cellWidth: Math.floor(width / 2)
            cellHeight: 96
            boundsBehavior: Flickable.StopAtBounds
            model: root.wpItems

            Column {
                anchors.centerIn: parent
                visible: parent.count === 0
                spacing: 6
                FluentIcon { anchors.horizontalCenter: parent.horizontalCenter; glyph: "\uEB9F"; size: 22; color: Theme.textSecondary; opacity: 0.6 }
                Text { anchors.horizontalCenter: parent.horizontalCenter; text: "No wallpapers found in folder"; font.pixelSize: 11; color: Theme.textSecondary }
            }

            delegate: Item {
                required property string modelData
                width: GridView.view.cellWidth
                height: GridView.view.cellHeight
                readonly property bool isActive: modelData.toLowerCase() === root.curPath.toLowerCase()

                StyledRect {
                    anchors.fill: parent
                    anchors.margins: 4
                    radius: 10
                    color: Theme.surfaceContainer
                    border.width: isActive ? 2 : (wpTileMa.containsMouse ? 1 : 0)
                    border.color: Theme.accent
                    clip: true

                    Image {
                        anchors.fill: parent
                        fillMode: Image.PreserveAspectCrop
                        sourceSize.width: 240
                        sourceSize.height: 150
                        smooth: true
                        asynchronous: true
                        cache: false
                        source: WinSurface.toFileUrl(modelData)
                    }

                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: 22
                        color: Qt.rgba(0, 0, 0, 0.56)

                        Text {
                            anchors.fill: parent
                            anchors.leftMargin: 6
                            anchors.rightMargin: 6
                            verticalAlignment: Text.AlignVCenter
                            text: root.shortFileName(modelData)
                            font.pixelSize: 9
                            font.bold: isActive
                            color: "#FFFFFF"
                            elide: Text.ElideRight
                        }
                    }

                    MouseArea {
                        id: wpTileMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Core.selectWallpaper(modelData)
                    }
                }
            }
        }
    }
}
