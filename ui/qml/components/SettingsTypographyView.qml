import QtQuick
import QtQuick.Layouts
import CelestiaUI

Flickable {
    id: page
    clip: true
    contentWidth: width
    contentHeight: controls.implicitHeight + 8
    boundsBehavior: Flickable.StopAtBounds
    readonly property var families: Core.systemFontFamilies()
    property string picker: ""
    signal resetSizes()

    function update(key, value) {
        const patch = {}
        patch["settings_" + key] = value
        Core.updatePresentationConfig(patch)
    }

    ColumnLayout {
        id: controls
        width: page.width
        spacing: 10

        Repeater {
            model: [
                { key: "header", title: "Main header", level: SettingsText.Header, min: 14, max: 26, initial: 17 },
                { key: "subheader", title: "Subheader", level: SettingsText.Subheader, min: 11, max: 20, initial: 13 },
                { key: "body", title: "Body and controls", level: SettingsText.Body, min: 10, max: 16, initial: 12 }
            ]
            delegate: StyledRect {
                id: card
                required property var modelData
                readonly property string key: modelData.key
                readonly property string family: SettingsFonts.config["settings_" + key + "_font"] || ""
                readonly property bool choosing: page.picker === key
                Layout.fillWidth: true
                Layout.preferredHeight: rows.implicitHeight + 24
                radius: Theme.radiusSmall
                color: Theme.surfaceContainer

                ColumnLayout {
                    id: rows
                    anchors.fill: parent
                    anchors.margins: 12
                    spacing: 8
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 12
                        SettingsText {
                            level: card.modelData.level
                            text: card.modelData.title
                            font.bold: level !== SettingsText.Body
                            Layout.fillWidth: true
                            wrapMode: Text.WordWrap
                        }
                        StyledRect {
                            Layout.preferredWidth: Math.min(270, rows.width * 0.51)
                            Layout.preferredHeight: 34
                            radius: 8
                            color: Theme.surfaceContainerHigh
                            border.color: card.choosing || choose.containsMouse ? Theme.accent : "transparent"
                            SettingsText {
                                anchors.fill: parent
                                anchors.leftMargin: 10
                                anchors.rightMargin: 30
                                verticalAlignment: Text.AlignVCenter
                                elide: Text.ElideRight
                                text: card.family || "System default"
                            }
                            FluentIcon {
                                anchors.right: parent.right
                                anchors.rightMargin: 10
                                anchors.verticalCenter: parent.verticalCenter
                                glyph: card.choosing ? "\uE70E" : "\uE70D"
                                color: Theme.accent
                                size: 11
                            }
                            MouseArea {
                                id: choose
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    page.picker = card.choosing ? "" : card.key
                                    if (card.choosing) {
                                        filter.clear()
                                        filter.forceActiveFocus()
                                        fonts.positionViewAtBeginning()
                                        Qt.callLater(function() {
                                            page.contentY = Math.min(card.y, Math.max(0, page.contentHeight - page.height))
                                        })
                                    }
                                }
                            }
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        FluentSlider {
                            id: sizeSlider
                            Layout.fillWidth: true
                            from: card.modelData.min
                            to: card.modelData.max
                            wheelStep: 1
                            value: SettingsFonts.config["settings_" + card.key + "_size"] || card.modelData.initial
                            onValueEdited: function(newValue) { page.update(card.key + "_size", newValue) }
                            Connections {
                                target: page
                                function onResetSizes() { sizeSlider.liveValue = card.modelData.initial }
                            }
                        }
                        SettingsText {
                            text: sizeSlider.liveValue + " px"
                            color: Theme.accent
                            font.bold: true
                            Layout.minimumWidth: 56
                            horizontalAlignment: Text.AlignRight
                        }
                    }
                    Rectangle {
                        visible: card.choosing
                        Layout.fillWidth: true
                        Layout.preferredHeight: 32
                        radius: 7
                        color: Theme.surfaceContainerHigh
                        TextInput {
                            id: filter
                            anchors.fill: parent
                            anchors.leftMargin: 10
                            anchors.rightMargin: 10
                            verticalAlignment: TextInput.AlignVCenter
                            font.family: SettingsFonts.body
                            font.pixelSize: SettingsFonts.bodySize
                            clip: true
                            color: Theme.textPrimary
                            onTextEdited: fonts.positionViewAtBeginning()
                            Keys.onEscapePressed: page.picker = ""
                            SettingsText {
                                anchors.verticalCenter: parent.verticalCenter
                                visible: !filter.text
                                text: "Search installed fonts"
                                color: Theme.textSecondary
                            }
                        }
                    }
                    Item {
                        visible: card.choosing
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(160, Math.max(96, page.height - 156))
                        ListView {
                            id: fonts
                            anchors.fill: parent
                            anchors.rightMargin: 24
                            clip: true
                            boundsBehavior: Flickable.StopAtBounds
                            model: {
                                if (!card.choosing) return []
                                const q = filter.text.trim().toLowerCase()
                                return q ? page.families.filter(name => name.toLowerCase().includes(q)) : [""].concat(page.families)
                            }
                            SettingsText { visible: !fonts.count; text: "No matching fonts"; color: Theme.textSecondary }
                            delegate: Rectangle {
                                required property string modelData
                                width: fonts.width
                                height: 32
                                radius: 6
                                color: pick.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                                SettingsText {
                                    anchors.fill: parent
                                    anchors.leftMargin: 10
                                    verticalAlignment: Text.AlignVCenter
                                    text: parent.modelData || "System default"
                                    elide: Text.ElideRight
                                    color: card.family === parent.modelData ? Theme.accent : Theme.textPrimary
                                }
                                MouseArea {
                                    id: pick
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        page.update(card.key + "_font", parent.modelData)
                                        page.picker = ""
                                    }
                                }
                            }
                        }
                        FluentScrollRail { anchors.right: parent.right; height: parent.height; target: fonts }
                    }
                }
            }
        }
        StyledRect {
            Layout.preferredWidth: resetLabel.implicitWidth + 28
            Layout.preferredHeight: 34
            radius: 8
            color: reset.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
            Text {
                id: resetLabel
                anchors.centerIn: parent
                text: "Reset Settings text"
                font.pixelSize: SettingsFonts.bodySize
                color: Theme.textPrimary
            }
            MouseArea {
                id: reset
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    page.picker = ""
                    page.resetSizes()
                    Core.updatePresentationConfig({ settings_header_font: "", settings_header_size: 17,
                                                    settings_subheader_font: "", settings_subheader_size: 13,
                                                    settings_body_font: "", settings_body_size: 12 })
                }
            }
        }
    }
}
