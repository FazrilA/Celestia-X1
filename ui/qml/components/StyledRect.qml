import QtQuick

Rectangle {
    Behavior on color {
        ColorAnimation {
            duration: 220
            easing.type: Easing.OutCubic
        }
    }
}
