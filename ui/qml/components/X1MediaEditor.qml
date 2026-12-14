import QtQuick
import QtQuick.Layouts
import QtQuick.Controls.Basic as Controls
import QtQuick.Templates as T
import CelestiaUI

Item {
    id: root

    readonly property var config: Core.presentationConfig || ({})
    property string draftSource: ""
    property real draftZoom: 1
    property real draftX: 0
    property real draftY: 0
    readonly property string barWidgetStyle: Core.barWidgetStyle || "filled"
    readonly property bool adaptiveBar: config.bar_style === "adaptive"
    readonly property int pillSize: Math.max(28, Math.max(40, Math.min(72, Core.barWidth || 52)) - 16)

    function clampPosition(value) { return Math.max(-1, Math.min(1, value)) }

    function beginEdit() {
        draftSource = config.x1_media_source || ""
        draftZoom = Math.max(1, Math.min(3, Number(config.x1_media_zoom === undefined ? 1 : config.x1_media_zoom)))
        draftX = clampPosition(Number(config.x1_media_x || 0))
        draftY = clampPosition(Number(config.x1_media_y || 0))
        editor.open()
    }

    function selectImage() {
        const settingsWindow = root.Window.window
        let picked = ""
        try {
            picked = WinSurface.pickFileDialog("Choose X1 Photo or GIF", "Images (*.png;*.jpg;*.jpeg;*.gif)", "*.png;*.jpg;*.jpeg;*.gif")
        } finally {
            if (settingsWindow) WinSurface.focusShellWindow(settingsWindow)
        }
        if (picked.length > 0) {
            draftSource = WinSurface.toFileUrl(picked)
            draftZoom = 1
            draftX = 0
            draftY = 0
        }
    }

    function cancelEdit() { editor.close() }

    function applyEdit() {
        if (!editor.visible || (draftSource && cropPreview.imageStatus !== Image.Ready)) return
        Core.updatePresentationConfig({
            x1_media_source: draftSource,
            x1_media_zoom: draftZoom,
            x1_media_x: draftX,
            x1_media_y: draftY
        })
        editor.close()
    }

    Controls.Popup {
        id: editor
        parent: root.T.Overlay.overlay
        onClosed: root.draftSource = ""
        modal: true
        focus: true
        closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
        width: Math.min(520, parent ? parent.width - 32 : 520)
        height: Math.min(610, parent ? parent.height - 32 : 610)
        x: parent ? Math.round((parent.width - width) * 0.5) : 0
        y: parent ? Math.round((parent.height - height) * 0.5) : 0
        padding: 18

        background: StyledRect {
            radius: 16
            color: Theme.surface
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.50)
        }

        contentItem: ColumnLayout {
            spacing: 10

            SettingsText {
                Layout.fillWidth: true
                text: "Customize X1"
                level: SettingsText.Header
                font.bold: true
                color: Theme.textPrimary
            }
            SettingsText {
                Layout.fillWidth: true
                text: "Choose a photo or GIF, drag to position it, then apply the crop. Cancel discards every edit."
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 18

                Item {
                    id: cropStage
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.minimumWidth: 120
                    Layout.minimumHeight: 120
                    readonly property real stageSize: Math.max(1, Math.min(width, height))

                    X1WidgetVisual {
                        id: cropPreview
                        objectName: "cropPreview"
                        anchors.centerIn: parent
                        width: cropStage.stageSize
                        height: cropStage.stageSize
                        radius: barPreview.radius * width / root.pillSize
                        imageSource: root.draftSource
                        cropZoom: root.draftZoom
                        cropX: root.draftX
                        cropY: root.draftY
                        widgetStyle: root.barWidgetStyle
                        adaptiveBar: root.adaptiveBar
                        interactive: false
                    }

                    MouseArea {
                        anchors.centerIn: cropPreview
                        width: cropPreview.width
                        height: cropPreview.height
                        enabled: root.draftSource.length > 0 && cropPreview.imageStatus === Image.Ready
                        cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                        property real pressX: 0
                        property real pressY: 0
                        property real startCropX: 0
                        property real startCropY: 0
                        onPressed: function(mouse) {
                            pressX = mouse.x
                            pressY = mouse.y
                            startCropX = root.draftX
                            startCropY = root.draftY
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed) return
                            if (cropPreview.imageOverflowX > 0)
                                root.draftX = root.clampPosition(startCropX + 2 * (mouse.x - pressX) / cropPreview.imageOverflowX)
                            if (cropPreview.imageOverflowY > 0)
                                root.draftY = root.clampPosition(startCropY + 2 * (mouse.y - pressY) / cropPreview.imageOverflowY)
                        }
                    }
                }

                ColumnLayout {
                    Layout.preferredWidth: 118
                    Layout.alignment: Qt.AlignVCenter
                    spacing: 8

                    SettingsText {
                        Layout.fillWidth: true
                        text: "BAR PREVIEW"
                        font.bold: true
                        color: Theme.textSecondary
                    }
                    X1WidgetVisual {
                        id: barPreview
                        objectName: "x1BarPreview"
                        Layout.alignment: Qt.AlignHCenter
                        Layout.preferredWidth: root.pillSize
                        Layout.preferredHeight: root.pillSize
                        imageSource: root.draftSource
                        cropZoom: root.draftZoom
                        cropX: root.draftX
                        cropY: root.draftY
                        widgetStyle: root.barWidgetStyle
                        adaptiveBar: root.adaptiveBar
                        interactive: false
                        textScale: Math.max(0.8, Math.min(1.4, Core.barFontScale || 1))
                    }
                    SettingsText {
                        Layout.fillWidth: true
                        text: cropPreview.imageStatus === Image.Error ? "Cannot load file. Use a local image up to 16 MiB and 16 MP (GIF 4 MP), or remove it." : "Drag to reposition. Preview up to 512 x 512 pixels."
                        color: cropPreview.imageStatus === Image.Error ? Theme.error : Theme.textSecondary
                        wrapMode: Text.WordWrap
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                SettingsText { text: "Zoom"; color: Theme.textSecondary }
                FluentSlider {
                    Layout.fillWidth: true
                    enabled: root.draftSource.length > 0 && cropPreview.imageStatus === Image.Ready
                    from: 100
                    to: 300
                    wheelStep: 10
                    value: Math.round(root.draftZoom * 100)
                    onValueEdited: function(val) { root.draftZoom = val / 100 }
                }
                SettingsText { text: Math.round(root.draftZoom * 100) + "%"; color: Theme.textSecondary }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                StyledRect {
                    Layout.preferredWidth: 128
                    Layout.preferredHeight: 34
                    radius: 8
                    color: chooseMouse.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                    SettingsText { anchors.centerIn: parent; text: "Choose Photo / GIF"; color: chooseMouse.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                    MouseArea { id: chooseMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.selectImage() }
                }
                StyledRect {
                    Layout.preferredWidth: 70
                    Layout.preferredHeight: 34
                    radius: 8
                    color: clearMouse.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                    SettingsText { anchors.centerIn: parent; text: "Remove"; color: Theme.textSecondary }
                    MouseArea {
                        id: clearMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: { root.draftSource = ""; root.draftZoom = 1; root.draftX = 0; root.draftY = 0 }
                    }
                }
                Item { Layout.fillWidth: true }
                StyledRect {
                    Layout.preferredWidth: 74
                    Layout.preferredHeight: 34
                    radius: 8
                    color: cancelMouse.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                    SettingsText { anchors.centerIn: parent; text: "Cancel"; color: Theme.textPrimary }
                    MouseArea { id: cancelMouse; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: root.cancelEdit() }
                }
                StyledRect {
                    Layout.preferredWidth: 74
                    Layout.preferredHeight: 34
                    radius: 8
                    color: applyMouse.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                    opacity: cropPreview.imageStatus === Image.Error || (root.draftSource.length > 0 && cropPreview.imageStatus !== Image.Ready) ? 0.5 : 1
                    SettingsText { anchors.centerIn: parent; text: "Apply"; font.bold: true; color: applyMouse.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                    MouseArea {
                        id: applyMouse
                        anchors.fill: parent
                        enabled: root.draftSource.length === 0 || cropPreview.imageStatus === Image.Ready
                        hoverEnabled: true
                        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ForbiddenCursor
                        onClicked: root.applyEdit()
                    }
                }
            }
        }
    }
}
