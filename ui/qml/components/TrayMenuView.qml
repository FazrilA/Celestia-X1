import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Native Windows System Tray Popout (ONLY genuine Windows Notification Area icons!).
// - Renders live dynamic HICON PNGs (e.g. Discord speaking/muted voice status!) with exe icon fallback
// - Right-click keeps the tray popout open while the app owns its context menu
// - Hold Alt + Left-Click (or click Pin button / Middle-Click) to Pin directly onto the Left Vertical Bar
// - Hover any icon to see its full native tooltip in the footer
Item {
    id: root

    signal closeRequested()
    signal contextMenuOpening(int pid)
    property string hoveredTooltip: ""

    // Stable in-place ListModel so scrolling NEVER resets to top or blinks on Core.stateChanged()!
    ListModel { id: trayModel }

    function resolveTrayIcon(item) {
        if (item.icon_path && item.icon_path.length > 0) {
            return WinSurface.toFileUrl(item.icon_path)
        }
        if (item.exe_path && item.exe_path.length > 0) {
            return "image://appicon/" + encodeURIComponent(item.exe_path)
        }
        return ""
    }

    function syncTrayModel() {
        const all = Core.trayApps || []
        let list = []
        for (let i = 0; i < all.length; i++) {
            if (!all[i].pinned) list.push(all[i])
        }
        while (trayModel.count > list.length) {
            trayModel.remove(trayModel.count - 1)
        }
        for (let i = 0; i < list.length; i++) {
            const it = list[i]
            const iconSrc = resolveTrayIcon(it)
            const row = {
                itemId: String(it.id || ""),
                appPid: it.pid || 0,
                appKey: String(it.app_key || ""),
                appName: String(it.name || ""),
                tooltipText: String(it.tooltip || ""),
                iconSrc: iconSrc
            }
            if (i < trayModel.count) {
                const cur = trayModel.get(i)
                if (cur.itemId !== row.itemId) trayModel.setProperty(i, "itemId", row.itemId)
                if (cur.appPid !== row.appPid) trayModel.setProperty(i, "appPid", row.appPid)
                if (cur.appKey !== row.appKey) trayModel.setProperty(i, "appKey", row.appKey)
                if (cur.appName !== row.appName) trayModel.setProperty(i, "appName", row.appName)
                if (cur.tooltipText !== row.tooltipText) trayModel.setProperty(i, "tooltipText", row.tooltipText)
                if (cur.iconSrc !== row.iconSrc) trayModel.setProperty(i, "iconSrc", row.iconSrc)
            } else {
                trayModel.append(row)
            }
        }
    }

    Component.onCompleted: syncTrayModel()
    Connections {
        target: Core
        function onTrayAppsChanged() { root.syncTrayModel() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        GridView {
            id: trayGrid
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            cellWidth: Math.floor(width / 3)
            cellHeight: 76
            model: trayModel

            Column {
                anchors.centerIn: parent
                visible: parent.count === 0
                spacing: 6
                FluentIcon {
                    anchors.horizontalCenter: parent.horizontalCenter
                    glyph: "\uE73E"
                    size: 18
                    color: Theme.accent
                    opacity: 0.75
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: (Core.trayApps && Core.trayApps.length > 0)
                          ? "All tray icons are pinned to the bar"
                          : "No hidden system tray icons"
                    font.pixelSize: 11
                    color: Theme.textSecondary
                }
            }

            delegate: Item {
                required property string itemId
                required property int appPid
                required property string appKey
                required property string appName
                required property string tooltipText
                required property string iconSrc

                width: GridView.view.cellWidth
                height: GridView.view.cellHeight

                StyledRect {
                    anchors.fill: parent
                    anchors.margins: 4
                    radius: 11
                    color: trayItemMa.containsMouse || pinBtnMa.containsMouse
                           ? Theme.surfaceContainerHigh
                           : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.80)
                    border.width: trayItemMa.containsMouse ? 1 : 0
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.50)

                    Column {
                        anchors.centerIn: parent
                        width: parent.width - 10
                        spacing: 5

                        Item {
                            anchors.horizontalCenter: parent.horizontalCenter
                            width: 28
                            height: 28

                            Image {
                                id: trayImg
                                anchors.centerIn: parent
                                width: 22
                                height: 22
                                sourceSize.width: 32
                                sourceSize.height: 32
                                smooth: true
                                cache: false
                                asynchronous: true
                                source: iconSrc
                                visible: status === Image.Ready
                            }
                            FluentIcon {
                                anchors.centerIn: parent
                                visible: trayImg.status !== Image.Ready
                                glyph: "\uE737"
                                size: 17
                                color: Theme.accent
                            }
                        }

                        Text {
                            width: parent.width
                            horizontalAlignment: Text.AlignHCenter
                            text: appName
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textPrimary
                            elide: Text.ElideRight
                        }
                    }

                    MouseArea {
                        id: trayItemMa
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
                        cursorShape: Qt.PointingHandCursor
                        onEntered: {
                            root.hoveredTooltip = (tooltipText && tooltipText.length > 0)
                                                  ? tooltipText
                                                  : appName
                        }
                        onExited: {
                            if (root.hoveredTooltip === tooltipText || root.hoveredTooltip === appName) {
                                root.hoveredTooltip = ""
                            }
                        }
                        onClicked: function(mouse) {
                            if (mouse.button === Qt.RightButton) {
                                WinSurface.cancelNativeMenu()
                                root.contextMenuOpening(appPid)
                                Core.trayIconAction(itemId, "right")
                            } else if (mouse.button === Qt.MiddleButton || (mouse.button === Qt.LeftButton && (mouse.modifiers & Qt.AltModifier))) {
                                Core.togglePinTrayApp(appKey)
                            } else {
                                root.closeRequested()
                                Core.trayIconAction(itemId, "left")
                            }
                        }
                        onDoubleClicked: function(mouse) {
                            if (mouse.button === Qt.LeftButton && !(mouse.modifiers & Qt.AltModifier)) {
                                root.closeRequested()
                                Core.trayIconAction(itemId, "double")
                            }
                        }
                    }

                    // Pin to Left Bar corner button (visible on hover)
                    StyledRect {
                        visible: trayItemMa.containsMouse || pinBtnMa.containsMouse
                        anchors.top: parent.top
                        anchors.right: parent.right
                        anchors.margins: 4
                        width: 20
                        height: 20
                        radius: 6
                        color: pinBtnMa.containsMouse ? Theme.accent : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.90)

                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE718"
                            size: 10
                            color: pinBtnMa.containsMouse ? Theme.textOnAccent : Theme.textSecondary
                        }

                        MouseArea {
                            id: pinBtnMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.togglePinTrayApp(appKey)
                        }
                    }
                }
            }
        }

        // Dynamic Hover Tooltip / Hint Footer + Refresh Action
        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            Text {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.preferredWidth: 0
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
                maximumLineCount: 4
                clip: true
                text: root.hoveredTooltip.length > 0
                      ? root.hoveredTooltip.trim()
                      : "Right-click: menu • Alt+Click: pin to bar"
                font.pixelSize: root.hoveredTooltip.length > 0 ? 10 : 9
                font.bold: root.hoveredTooltip.length > 0
                color: root.hoveredTooltip.length > 0 ? Theme.textPrimary : Theme.textSecondary
                opacity: root.hoveredTooltip.length > 0 ? 0.96 : 0.78
                elide: Text.ElideRight
            }

            StyledRect {
                Layout.minimumWidth: 26
                Layout.preferredWidth: 26
                Layout.preferredHeight: 24
                radius: 7
                color: refTrayMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                FluentIcon {
                    anchors.centerIn: parent
                    glyph: "\uE72C"
                    size: 11
                    color: refTrayMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                }
                MouseArea {
                    id: refTrayMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.refreshTrayIcons()
                }
            }
        }
    }
}
