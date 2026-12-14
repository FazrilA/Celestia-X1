import QtQuick
import QtQuick.Layouts
import CelestiaUI

GridLayout {
    id: picker
    required property string target
    property int labelSize: SettingsFonts.bodySize
    readonly property string selected: target === "clock" ? Core.clockStyle
                                     : target === "surface" ? Core.widgetSurfaceMode
                                     : target === "media" ? Core.mediaWidgetStyle : Core.systemWidgetStyle
    readonly property var choices: ({
        clock: [
            { id: "cookie", label: "Cookie" }, { id: "digital_modern", label: "Digital" },
            { id: "analog", label: "Analog" }, { id: "card", label: "Card" },
            { id: "material3_pill", label: "M3 Pill" }, { id: "stacked", label: "Stacked" },
            { id: "flip", label: "Flip" }, { id: "editorial", label: "Editorial" }
        ],
        surface: [
            { id: "glass", label: "Frosted Glass" }, { id: "solid_m3", label: "Solid Material 3" }
        ],
        media: [
            { id: "poster", label: "Poster Art" }, { id: "material3", label: "Solid M3" },
            { id: "vinyl", label: "Vinyl" }, { id: "card", label: "Compact" }
        ],
        system: [
            { id: "bars", label: "Bars" }, { id: "gauges", label: "Gauges" },
            { id: "material3", label: "Solid M3" }, { id: "compact", label: "Strip" }
        ]
    })[target]

    Layout.fillWidth: true
    rowSpacing: 4
    columnSpacing: 4
    uniformCellWidths: true
    columns: target === "surface" ? (width >= 24 * labelSize ? 2 : 1)
                                 : (width >= 28 * labelSize ? 4 : width >= 14 * labelSize ? 2 : 1)

    Repeater {
        model: picker.choices
        delegate: StyledRect {
            required property var modelData
            readonly property bool active: picker.selected === modelData.id
            Layout.fillWidth: true
            Layout.preferredHeight: Math.max(26, label.implicitHeight + 8)
            radius: 7
            color: active ? Theme.accent : mouse.containsMouse ? Theme.surface : Theme.surfaceContainerHigh
            SettingsText {
                id: label
                anchors.centerIn: parent
                width: parent.width - 6
                horizontalAlignment: Text.AlignHCenter
                elide: Text.ElideRight
                text: modelData.label
                font.pixelSize: picker.labelSize
                font.bold: active
                color: active ? Theme.textOnAccent : Theme.textPrimary
            }
            MouseArea {
                id: mouse
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    if (picker.target === "clock") Core.setClockStyle(modelData.id)
                    else Core.setWidgetStyle(picker.target, modelData.id)
                }
            }
        }
    }
}
