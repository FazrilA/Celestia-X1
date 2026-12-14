import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Native Windows 11 Notification Center Feed (Full YASB Parity!):
// - Reads real Action Center notifications (Discord, Telegram, Snipping Tool, Windows, etc.)
// - Renders app avatars/logos AND rich hero/inline images (e.g. Snipping Tool screenshots!)
// - Click any notification to invoke its native COM Toast Activator (jumps directly into Discord!)
// - Individual dismiss (×), Clear All, Refresh, DND toggle, and 1-click Privacy Access setup
Item {
    id: root

    signal closeRequested()

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        RowLayout {
            Layout.fillWidth: true
            spacing: 5
            Text {
                Layout.fillWidth: true
                text: "Notifications (" + (Core.notifications ? Core.notifications.length : 0) + ")"
                font.pixelSize: 12
                font.bold: true
                color: Theme.textPrimary
            }

            StyledRect {
                Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 7
                color: refNotifMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                FluentIcon { anchors.centerIn: parent; glyph: "\uE72C"; size: 11; color: refNotifMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                MouseArea { id: refNotifMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshNotifications() }
            }

            StyledRect {
                Layout.preferredWidth: 64; Layout.preferredHeight: 26; radius: 7
                color: Core.dndEnabled ? Theme.warning : Theme.surfaceContainerHigh
                Row {
                    anchors.centerIn: parent; spacing: 4
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE7ED"; size: 10; color: Core.dndEnabled ? Theme.background : Theme.textPrimary }
                    Text { anchors.verticalCenter: parent.verticalCenter; text: "DND"; font.pixelSize: 10; font.bold: true; color: Core.dndEnabled ? Theme.background : Theme.textPrimary }
                }
                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.toggleDnd() }
            }

            StyledRect {
                Layout.preferredWidth: 64; Layout.preferredHeight: 26; radius: 7
                color: clrNotifMa.containsMouse ? Theme.error : Theme.surfaceContainerHigh
                Row {
                    anchors.centerIn: parent; spacing: 4
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE74D"; size: 10; color: clrNotifMa.containsMouse ? Theme.background : Theme.textPrimary }
                    Text { anchors.verticalCenter: parent.verticalCenter; text: "Clear"; font.pixelSize: 10; font.bold: true; color: clrNotifMa.containsMouse ? Theme.background : Theme.textPrimary }
                }
                MouseArea { id: clrNotifMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: feed.dismiss(null) }
            }
        }

        // Permission prompt when Windows Notification Access is disabled in Privacy Settings
        StyledRect {
            visible: !Core.notificationsAccessAllowed
            Layout.fillWidth: true
            Layout.preferredHeight: 68
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.16)
            border.width: 1
            border.color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.55)

            RowLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 8
                FluentIcon { glyph: "\uE7BA"; size: 16; color: Theme.warning }
                Column {
                    Layout.fillWidth: true
                    spacing: 2
                    Text { text: "Notification Access Turned Off"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                    Text { width: parent.width; text: "Enable Notification Access in Windows Privacy Settings to sync Discord & Snipping Tool."; font.pixelSize: 9; color: Theme.textSecondary; wrapMode: Text.WordWrap }
                }
                StyledRect {
                    Layout.preferredWidth: 60; Layout.preferredHeight: 26; radius: 7; color: Theme.accent
                    Text { anchors.centerIn: parent; text: "Enable"; font.pixelSize: 10; font.bold: true; color: Theme.textOnAccent }
                    MouseArea {
                        anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            Core.openSystemSettings("ms-settings:privacy-notifications")
                            root.closeRequested()
                        }
                    }
                }
            }
        }

        ListView {
            id: feed
            objectName: "notificationFeed"
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 7
            boundsBehavior: Flickable.StopAtBounds
            model: []
            readonly property string effect: (Core.presentationConfig || {}).notification_dismiss_animation || "slide"
            property var removing: []
            function dismiss(id) {
                const ids = model.map(row => row.id).filter(key => (id === null || key === id) && !removing.includes(key))
                if (!ids.length) return
                removing = removing.concat(ids)
                if (effect !== "off") finishMotion.restart()
                recovery.restart()
                if (id === null) Core.clearNotifications()
                else Core.dismissNotification(id)
                if (!finishMotion.running) syncFeed()
            }
            Timer { id: finishMotion; interval: 160; onTriggered: feed.syncFeed() }
            // Recover when a failed command leaves the Core snapshot unchanged.
            Timer { id: recovery; interval: 3000; onTriggered: { feed.removing = []; feed.syncFeed() } }

            Component.onCompleted: syncFeed()
            Connections {
                target: Core
                function onNotificationsChanged() { feed.syncFeed() }
            }

            function syncFeed() {
                if (finishMotion.running) return
                const rows = Core.notifications || []
                if (removing.length) {
                    removing = removing.filter(id => rows.some(row => row.id === id))
                    if (!removing.length) recovery.stop()
                }
                const next = removing.length ? rows.filter(row => !removing.includes(row.id)) : rows

                // Card heights vary, so anchor to a visible ID instead of estimated contentHeight.
                const bottom = atYEnd && !atYBeginning
                let first = indexAt(1, contentY)
                if (first < 0) first = indexAt(1, contentY + spacing)
                const card = first >= 0 ? itemAtIndex(first) : null
                const offset = card ? contentY - card.y : 0
                const anchor = card ? next.findIndex(row => row.id === card.modelData.id) : -1
                model = next
                forceLayout()
                if (!count) return
                if (bottom) {
                    positionViewAtEnd()
                } else if (first > 0 || offset > 0) {
                    const index = anchor >= 0 ? anchor : Math.min(first, count - 1)
                    positionViewAtIndex(index, ListView.Beginning)
                    const item = itemAtIndex(index)
                    if (item && anchor >= 0 && !atYEnd)
                        contentY = Math.max(originY, Math.min(item.y + offset, originY + contentHeight - height))
                }
            }

            Column {
                anchors.centerIn: parent
                visible: parent.count === 0 && Core.notificationsAccessAllowed
                spacing: 6
                FluentIcon { anchors.horizontalCenter: parent.horizontalCenter; glyph: "\uEA8F"; size: 22; color: Theme.textSecondary; opacity: 0.6 }
                Text { anchors.horizontalCenter: parent.horizontalCenter; text: "No new notifications"; font.pixelSize: 12; color: Theme.textSecondary }
            }

            delegate: StyledRect {
                id: notifCard
                required property var modelData
                readonly property bool dismissing: feed.removing.includes(modelData.id)
                enabled: !dismissing
                opacity: dismissing ? 0 : 1
                scale: dismissing && feed.effect === "scale" ? 0.75 : 1
                transform: Translate {
                    x: notifCard.dismissing && feed.effect === "slide" ? notifCard.width : 0
                    Behavior on x { NumberAnimation { duration: 150; easing.type: Easing.InQuad } }
                }
                Behavior on opacity { enabled: feed.effect !== "off"; NumberAnimation { duration: 150 } }
                Behavior on scale { NumberAnimation { duration: 150; easing.type: Easing.InQuad } }
                width: ListView.view.width
                height: notifCol.implicitHeight + 18
                radius: Theme.radiusSmall
                color: cardMa.containsMouse
                       ? Theme.surfaceContainerHigh
                       : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
                border.width: 1
                border.color: cardMa.containsMouse
                              ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)
                              : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30)

                MouseArea {
                    id: cardMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        Core.activateNotification(modelData.id)
                        root.closeRequested()
                    }
                }

                ColumnLayout {
                    id: notifCol
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 9
                    spacing: 5

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 7

                        // Optional App Logo / Sender Avatar (true GPU rounded corners!)
                        StyledRect {
                            visible: modelData.logo_path && modelData.logo_path.length > 0
                            Layout.preferredWidth: 28
                            Layout.preferredHeight: 28
                            radius: modelData.logo_circle ? 14 : 8
                            color: Theme.surface

                            RoundedImage {
                                anchors.fill: parent
                                radius: modelData.logo_circle ? 14 : 8
                                source: (modelData.logo_path && modelData.logo_path.length > 0)
                                        ? WinSurface.toFileUrl(modelData.logo_path)
                                        : ""
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 1
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                Text {
                                    text: (modelData.app || "Windows").toUpperCase()
                                    font.pixelSize: 9
                                    font.bold: true
                                    color: Theme.accent
                                    Layout.fillWidth: true
                                    elide: Text.ElideRight
                                }
                                Text {
                                    text: modelData.time_hm || ""
                                    font.pixelSize: 9
                                    color: Theme.textSecondary
                                }
                            }
                            Text {
                                Layout.fillWidth: true
                                text: modelData.title || ""
                                font.pixelSize: 12
                                font.bold: true
                                color: Theme.textPrimary
                                wrapMode: Text.WordWrap
                                maximumLineCount: 2
                                elide: Text.ElideRight
                            }
                        }

                        // Individual Dismiss Button
                        StyledRect {
                            Layout.preferredWidth: 22
                            Layout.preferredHeight: 22
                            Layout.alignment: Qt.AlignTop
                            radius: 6
                            color: disMa.containsMouse ? Theme.error : "transparent"
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: "\uE711"
                                size: 9
                                color: disMa.containsMouse ? Theme.background : Theme.textSecondary
                            }
                            MouseArea {
                                id: disMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: feed.dismiss(modelData.id)
                            }
                        }
                    }

                    Text {
                        visible: modelData.body && modelData.body.length > 0
                        Layout.fillWidth: true
                        text: modelData.body || ""
                        font.pixelSize: 11
                        color: Theme.textSecondary
                        wrapMode: Text.WordWrap
                        maximumLineCount: 4
                        elide: Text.ElideRight
                    }

                    // Rich Hero / Inline Image Preview (e.g. Snipping Tool screenshot with crisp rounded corners!)
                    StyledRect {
                        visible: modelData.image_path && modelData.image_path.length > 0
                        Layout.fillWidth: true
                        Layout.preferredHeight: 132
                        radius: 10
                        color: Theme.surface

                        RoundedImage {
                            anchors.fill: parent
                            radius: 10
                            source: (modelData.image_path && modelData.image_path.length > 0)
                                    ? WinSurface.toFileUrl(modelData.image_path)
                                    : ""
                        }
                    }

                    // Native Inline Quick Reply Bar (Discord, Telegram, WhatsApp & community apps!)
                    RowLayout {
                        visible: !!(modelData.reply_input_id && modelData.reply_input_id.length > 0)
                        Layout.fillWidth: true
                        spacing: 6

                        StyledRect {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 28
                            radius: 8
                            color: Theme.surface
                            border.width: cardReplyInput.activeFocus ? 1.5 : 1
                            border.color: cardReplyInput.activeFocus ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                            TextInput {
                                id: cardReplyInput
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                verticalAlignment: TextInput.AlignVCenter
                                font.pixelSize: 11
                                color: Theme.textPrimary
                                selectionColor: Theme.accent
                                clip: true
                                onAccepted: {
                                    const txt = text.trim()
                                    if (txt.length > 0) {
                                        Core.replyNotification(modelData.id, modelData.reply_input_id || "", txt, modelData.reply_action_args || "")
                                        text = ""
                                    }
                                }
                                Text {
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: modelData.reply_placeholder || "Send Message"
                                    font.pixelSize: 10
                                    color: Theme.textSecondary
                                    opacity: 0.65
                                    visible: cardReplyInput.text.length === 0
                                }
                            }
                        }

                        StyledRect {
                            Layout.preferredWidth: cardSendLbl.implicitWidth + 14
                            Layout.preferredHeight: 28
                            radius: 8
                            readonly property bool canSend: cardReplyInput.text.trim().length > 0
                            color: canSend ? Theme.accent : Theme.surfaceContainerHigh
                            Text {
                                id: cardSendLbl
                                anchors.centerIn: parent
                                text: modelData.reply_action_label || "Send"
                                font.pixelSize: 10
                                font.bold: true
                                color: parent.canSend ? Theme.textOnAccent : Theme.textSecondary
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    const txt = cardReplyInput.text.trim()
                                    if (txt.length > 0) {
                                        Core.replyNotification(modelData.id, modelData.reply_input_id || "", txt, modelData.reply_action_args || "")
                                        cardReplyInput.text = ""
                                    }
                                }
                            }
                        }
                    }

                    // Native Toast Action Buttons (e.g. Mark As Read, Reactions)
                    RowLayout {
                        visible: !!(modelData.actions && modelData.actions.length > 0)
                        Layout.fillWidth: true
                        spacing: 5

                        Repeater {
                            model: modelData.actions || []
                            delegate: StyledRect {
                                required property var modelData
                                Layout.fillWidth: true
                                Layout.preferredHeight: 24
                                radius: 7
                                color: cActMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                                Text {
                                    anchors.centerIn: parent
                                    width: parent.width - 8
                                    horizontalAlignment: Text.AlignHCenter
                                    text: modelData.label || ""
                                    font.pixelSize: 9
                                    font.bold: true
                                    color: cActMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                    elide: Text.ElideRight
                                }
                                MouseArea {
                                    id: cActMa
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: Core.actionNotification(
                                        notifCard.modelData.id,
                                        modelData.arguments || "",
                                        modelData.activation_type || "background"
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
