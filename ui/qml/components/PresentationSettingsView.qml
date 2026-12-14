import QtQuick
import QtQuick.Layouts
import CelestiaUI

Flickable {
    id: root

    readonly property var config: Core.presentationConfig || ({})

    clip: true
    contentWidth: width
    contentHeight: settingsColumn.implicitHeight + 12
    boundsBehavior: Flickable.StopAtBounds

    function setting(key, fallback) {
        const value = config[key]
        return value === undefined ? fallback : value
    }

    function patchSetting(key, value) {
        let patch = {}
        patch[key] = value
        Core.updatePresentationConfig(patch)
    }

    component SettingsCard: StyledRect {
        id: card
        default property alias settings: cardColumn.data
        property string title

        Layout.fillWidth: true
        Layout.preferredHeight: cardColumn.implicitHeight + 24
        radius: 12
        color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
        border.width: 1
        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

        ColumnLayout {
            id: cardColumn
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 12
            spacing: 9

            SettingsText {
                Layout.fillWidth: true
                text: card.title
                level: SettingsText.Subheader
                font.bold: true
                color: Theme.textPrimary
                wrapMode: Text.WordWrap
            }
        }
    }

    component ChoiceButtons: Flow {
        id: choices
        property var options: []
        property string value
        signal edited(string newValue)

        Layout.fillWidth: true
        spacing: 5

        Repeater {
            model: choices.options
            delegate: StyledRect {
                id: choice
                required property var modelData
                readonly property bool selected: choices.value === modelData.value
                width: Math.max(66, optionText.implicitWidth + 22)
                height: 29
                radius: 7
                color: selected ? Theme.accent : (choiceMouse.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                border.width: 1
                border.color: selected ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.20)

                SettingsText {
                    id: optionText
                    anchors.centerIn: parent
                    text: choice.modelData.label
                    font.bold: choice.selected
                    color: choice.selected ? Theme.textOnAccent : Theme.textPrimary
                }
                MouseArea {
                    id: choiceMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: choices.edited(choice.modelData.value)
                }
            }
        }
    }

    component PositionGrid: GridLayout {
        id: positions
        property string value
        signal edited(string newValue)

        Layout.fillWidth: true
        columns: 3
        columnSpacing: 5
        rowSpacing: 5

        // Explicit cells leave the center empty without offering a center anchor.
        Repeater {
            model: [
                { value: "top_left", label: "Top left", row: 0, col: 0 },
                { value: "top_center", label: "Top center", row: 0, col: 1 },
                { value: "top_right", label: "Top right", row: 0, col: 2 },
                { value: "center_left", label: "Center left", row: 1, col: 0 },
                { value: "center_right", label: "Center right", row: 1, col: 2 },
                { value: "bottom_left", label: "Bottom left", row: 2, col: 0 },
                { value: "bottom_center", label: "Bottom center", row: 2, col: 1 },
                { value: "bottom_right", label: "Bottom right", row: 2, col: 2 }
            ]
            delegate: StyledRect {
                id: position
                required property var modelData
                readonly property bool selected: positions.value === modelData.value
                Layout.row: modelData.row
                Layout.column: modelData.col
                Layout.fillWidth: true
                Layout.preferredHeight: 32
                radius: 8
                color: selected ? Theme.accent : (positionMouse.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.35))
                border.width: 1
                border.color: selected ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.20)

                SettingsText {
                    anchors.centerIn: parent
                    width: parent.width - 8
                    text: position.modelData.label
                    horizontalAlignment: Text.AlignHCenter
                    font.bold: position.selected
                    color: position.selected ? Theme.textOnAccent : Theme.textPrimary
                    elide: Text.ElideRight
                }
                MouseArea {
                    id: positionMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: positions.edited(position.modelData.value)
                }
            }
        }
    }

    component ToggleSetting: RowLayout {
        id: toggle
        property string label
        property bool checked
        signal edited(bool newValue)

        Layout.fillWidth: true
        spacing: 10

        SettingsText {
            Layout.fillWidth: true
            text: toggle.label
            color: Theme.textPrimary
            wrapMode: Text.WordWrap
        }
        StyledRect {
            Layout.preferredWidth: 38
            Layout.preferredHeight: 20
            radius: 10
            color: toggle.checked ? Theme.accent : Theme.surfaceContainerHigh
            Rectangle {
                width: 14; height: 14; radius: 7
                anchors.verticalCenter: parent.verticalCenter
                x: toggle.checked ? parent.width - width - 3 : 3
                color: toggle.checked ? Theme.textOnAccent : Theme.textSecondary
                Behavior on x { Anim { duration: 150 } }
            }
            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: toggle.edited(!toggle.checked)
            }
        }
    }

    component NumberSetting: ColumnLayout {
        id: number
        property string label
        property string unit
        property int value
        property int minimum
        property int maximum
        property int step: 1
        signal edited(int newValue)

        Layout.fillWidth: true
        spacing: 3
        opacity: enabled ? 1.0 : 0.45

        RowLayout {
            Layout.fillWidth: true
            SettingsText { Layout.fillWidth: true; text: number.label; color: Theme.textPrimary; wrapMode: Text.WordWrap }
            SettingsText { text: numberSlider.liveValue + " " + number.unit; font.bold: true; color: Theme.accent }
        }
        FluentSlider {
            id: numberSlider
            Layout.fillWidth: true
            Layout.preferredHeight: 24
            from: number.minimum
            to: number.maximum
            wheelStep: number.step
            value: number.value
            onValueEdited: function(val) { number.edited(val) }
        }
    }

    ColumnLayout {
        id: settingsColumn
        width: root.width
        spacing: 10

        SettingsText {
            Layout.fillWidth: true
            text: "Choose where popups appear and how launchers and media titles behave."
            color: Theme.textSecondary
            wrapMode: Text.WordWrap
        }

        Repeater {
            model: [
                { title: "NOTIFICATIONS", positionKey: "notification_position", avoidKey: "notification_avoid_drawers", defaultPosition: "top_right", notification: true },
                { title: "LYRICS PILL", positionKey: "lyrics_position", avoidKey: "lyrics_avoid_drawers", defaultPosition: "top_left", notification: false }
            ]
            delegate: SettingsCard {
                id: popupCard
                required property var modelData
                title: modelData.title

                PositionGrid {
                    value: root.setting(popupCard.modelData.positionKey, popupCard.modelData.defaultPosition)
                    onEdited: function(val) { root.patchSetting(popupCard.modelData.positionKey, val) }
                }
                ToggleSetting {
                    label: "Avoid open drawers"
                    checked: !!root.setting(popupCard.modelData.avoidKey, true)
                    onEdited: function(val) { root.patchSetting(popupCard.modelData.avoidKey, val) }
                }
                SettingsText {
                    Layout.fillWidth: true
                    text: "Move clear of open drawers while keeping the selected anchor as the preferred position."
                    color: Theme.textSecondary
                    wrapMode: Text.WordWrap
                }
                SettingsText {
                    visible: popupCard.modelData.notification
                    text: "APPEARANCE ANIMATION"
                    level: SettingsText.Subheader
                    font.bold: true
                    color: Theme.textSecondary
                }
                ChoiceButtons {
                    visible: popupCard.modelData.notification
                    value: root.setting("notification_animation", "morph")
                    options: [
                        { value: "morph", label: "Morph" },
                        { value: "slide", label: "Slide" },
                        { value: "fade", label: "Fade" },
                        { value: "scale", label: "Scale" },
                        { value: "bounce", label: "Bounce" }
                    ]
                    onEdited: function(val) { root.patchSetting("notification_animation", val) }
                }
                SettingsText {
                    visible: popupCard.modelData.notification
                    text: "DRAWER DISMISS ANIMATION"
                    level: SettingsText.Subheader
                    font.bold: true
                    color: Theme.textSecondary
                }
                ChoiceButtons {
                    visible: popupCard.modelData.notification
                    value: root.setting("notification_dismiss_animation", "slide")
                    options: [
                        { value: "slide", label: "Slide" },
                        { value: "fade", label: "Fade" },
                        { value: "scale", label: "Scale" },
                        { value: "off", label: "Off" }
                    ]
                    onEdited: function(val) { root.patchSetting("notification_dismiss_animation", val) }
                }
                RowLayout {
                    visible: popupCard.modelData.notification
                    Layout.fillWidth: true
                    spacing: 8

                    SettingsText {
                        Layout.fillWidth: true
                        text: "Preview the notification popup without creating a Windows notification."
                        color: Theme.textSecondary
                        wrapMode: Text.WordWrap
                    }
                    StyledRect {
                        Layout.preferredWidth: 136
                        Layout.preferredHeight: 30
                        radius: 8
                        color: testNotificationMouse.containsMouse ? Theme.accent : Theme.surfaceContainerHigh

                        SettingsText {
                            anchors.centerIn: parent
                            text: "Test Notification"
                            font.bold: true
                            color: testNotificationMouse.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: testNotificationMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.testNotification()
                        }
                    }
                }
            }
        }

        SettingsCard {
            title: "APP LAUNCHER"

            ChoiceButtons {
                value: root.setting("launcher_position", "bottom")
                options: [
                    { value: "bottom", label: "Bottom launcher" },
                    { value: "dashboard", label: "Dashboard drawer" },
                    { value: "widget", label: "Widget drawer" }
                ]
                onEdited: function(val) { root.patchSetting("launcher_position", val) }
            }
            SettingsText {
                Layout.fillWidth: true
                text: "Bottom keeps the existing launcher. Dashboard follows the dashboard drawer edge; Widget opens beside its bar widget."
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }
        }

        SettingsCard {
            title: "LAUNCHPAD"

            ChoiceButtons {
                value: root.setting("launchpad_mode", "standalone")
                options: [
                    { value: "standalone", label: "Standalone" },
                    { value: "drawer", label: "Drawer" }
                ]
                onEdited: function(val) { root.patchSetting("launchpad_mode", val) }
            }
            SettingsText {
                text: "DRAWER POSITION"
                level: SettingsText.Subheader
                font.bold: true
                color: Theme.textSecondary
            }
            ChoiceButtons {
                enabled: root.setting("launchpad_mode", "standalone") === "drawer"
                opacity: enabled ? 1.0 : 0.45
                value: root.setting("launchpad_position", "dashboard")
                options: [
                    { value: "dashboard", label: "Dashboard edge" },
                    { value: "widget", label: "Beside bar widget" }
                ]
                onEdited: function(val) { root.patchSetting("launchpad_position", val) }
            }
            SettingsText {
                Layout.fillWidth: true
                text: "Drawer position applies in Drawer mode. Standalone keeps the existing launchpad window."
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }
        }

        SettingsCard {
            title: "MEDIA TITLE MOTION"

            ChoiceButtons {
                value: root.setting("media_title_animation", "scroll-hold")
                options: [
                    { value: "scroll-hold", label: "Scroll and hold" },
                    { value: "none", label: "None" },
                    { value: "left", label: "Scroll left" },
                    { value: "right", label: "Scroll right" },
                    { value: "bounce", label: "Bounce" },
                    { value: "bounce-ease", label: "Eased bounce" }
                ]
                onEdited: function(val) { root.patchSetting("media_title_animation", val) }
            }
            NumberSetting {
                label: "Scroll speed"
                unit: "px/s"
                minimum: 10
                maximum: 150
                step: 5
                value: root.setting("media_title_speed", 35)
                enabled: root.setting("media_title_animation", "scroll-hold") !== "none"
                onEdited: function(val) { root.patchSetting("media_title_speed", val) }
            }
            NumberSetting {
                label: "Hold at each end"
                unit: "ms"
                minimum: 250
                maximum: 10000
                step: 250
                value: root.setting("media_title_hold_ms", 2500)
                enabled: root.setting("media_title_animation", "scroll-hold") === "scroll-hold"
                onEdited: function(val) { root.patchSetting("media_title_hold_ms", val) }
            }
            SettingsText {
                Layout.fillWidth: true
                text: "Motion applies to titles that overflow their space. Hold time applies to Scroll and hold."
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }
        }

        SettingsCard {
            title: "X1 DASHBOARD WIDGET"

            RowLayout {
                Layout.fillWidth: true
                spacing: 12

                SettingsText {
                    Layout.fillWidth: true
                    text: "Replace the X1 label with a cropped photo or animated GIF."
                    color: Theme.textSecondary
                    wrapMode: Text.WordWrap
                }
                X1WidgetVisual {
                    readonly property int barPillSize: Math.max(28, Math.max(40, Math.min(72, Core.barWidth || 52)) - 16)
                    Layout.alignment: Qt.AlignVCenter
                    Layout.preferredWidth: barPillSize
                    Layout.preferredHeight: barPillSize
                    width: barPillSize
                    height: barPillSize
                    imageSource: root.setting("x1_media_source", "")
                    cropZoom: root.setting("x1_media_zoom", 1)
                    cropX: root.setting("x1_media_x", 0)
                    cropY: root.setting("x1_media_y", 0)
                    widgetStyle: Core.barWidgetStyle || "filled"
                    adaptiveBar: root.setting("bar_style", "solid") === "adaptive"
                    interactive: false
                    textScale: Math.max(0.8, Math.min(1.4, Core.barFontScale || 1))
                }
                StyledRect {
                    Layout.preferredWidth: 108
                    Layout.preferredHeight: 34
                    radius: 8
                    color: x1EditorMouse.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                    SettingsText {
                        anchors.centerIn: parent
                        text: "Edit Photo/GIF"
                        color: x1EditorMouse.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                    }
                    MouseArea {
                        id: x1EditorMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: x1MediaEditor.beginEdit()
                    }
                }
            }
            SettingsText {
                Layout.fillWidth: true
                text: "X1 is restored automatically if the selected image is unavailable. The original file must stay at its saved location."
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }
        }
    }

    X1MediaEditor { id: x1MediaEditor }
}
