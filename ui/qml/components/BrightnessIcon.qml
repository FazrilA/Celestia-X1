import QtQuick
import CelestiaUI

Item {
    id: sun
    required property int percent
    property int size: 14
    property color ink: Theme.textPrimary
    readonly property int level: percent < 34 ? 0 : percent < 67 ? 1 : 2
    implicitWidth: size
    implicitHeight: size

    Rectangle {
        anchors.centerIn: parent
        width: Math.round(sun.size * (sun.level === 0 ? 0.29 : 0.43))
        height: width
        radius: width / 2
        border.color: sun.ink
        color: sun.level === 2 ? sun.ink : "transparent"
        antialiasing: true
    }
    Repeater {
        model: 8
        Rectangle {
            id: ray
            required property int index
            width: 1.2
            height: sun.size * (sun.level === 0 ? 0.09 : 0.16)
            radius: width / 2
            x: (sun.size - width) / 2
            y: sun.level === 0 ? sun.size * 0.14 : 0
            color: sun.ink
            antialiasing: true
            transform: Rotation {
                origin.x: ray.width / 2
                origin.y: sun.size / 2 - ray.y
                angle: ray.index * 45
            }
        }
    }
}
