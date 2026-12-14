import QtQuick
import CelestiaUI

Rectangle {
    id: tile
    property string digits: "--"
    property color ink: Theme.textPrimary
    property string current: ""
    property string previous: ""
    property real angle: 180
    radius: 14
    color: Theme.surfaceContainerHigh
    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

    onDigitsChanged: {
        previous = current
        current = digits
        if (visible && previous.length && previous !== "--" && current !== "--")
            turn.restart()
        else {
            turn.stop()
            angle = 180
        }
    }
    Component.onCompleted: current = digits
    NumberAnimation on angle {
        id: turn
        running: false
        from: 0; to: 180; duration: 420
        easing.type: Easing.InOutQuad
    }

    // The old upper leaf folds down, revealing the new lower leaf on its reverse.
    Repeater {
        model: 3
        delegate: Item {
            id: leaf
            required property int index
            readonly property bool moving: index === 2
            readonly property bool lowerHalf: moving ? tile.angle >= 90 : index === 1
            visible: !moving || tile.angle < 180
            width: tile.width
            height: tile.height / 2
            y: lowerHalf ? height : 0
            clip: true
            transform: Rotation {
                origin.x: leaf.width / 2
                origin.y: leaf.lowerHalf ? 0 : leaf.height
                axis { x: 1; y: 0; z: 0 }
                angle: leaf.moving ? tile.angle - (leaf.lowerHalf ? 180 : 0) : 0
            }
            Rectangle {
                width: tile.width; height: tile.height
                y: leaf.lowerHalf ? -leaf.height : 0
                radius: tile.radius
                border.color: tile.border.color
                color: leaf.moving ? Qt.darker(tile.color, 1 + 0.45 * Math.sin(tile.angle * Math.PI / 180)) : tile.color
                Text {
                    anchors.fill: parent
                    anchors.margins: 10
                    text: (leaf.moving ? !leaf.lowerHalf : leaf.lowerHalf && tile.angle < 180) ? tile.previous : tile.current
                    font.pixelSize: 54
                    font.weight: Font.Black
                    fontSizeMode: Text.Fit
                    minimumPixelSize: 32
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    color: tile.ink
                }
            }
        }
    }
    Rectangle {
        anchors.centerIn: parent
        width: parent.width; height: 2
        color: Qt.rgba(Theme.background.r, Theme.background.g, Theme.background.b, 0.72)
    }
}
