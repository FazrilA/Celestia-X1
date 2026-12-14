import QtQuick
import CelestiaUI

// Ultra-responsive Windows 11 Fluent Slider:
// - Unified `displayRatio` so track fill and circular thumb move in 100% locked sync (no weird scroll jitter)
// - Immediate response on mouse press + smooth drag
// - Optimistic 600ms stale-snapshot lock so slow IPC never bounces the slider backward
// - Optional direct wheel handling (set `handleWheelDirectly: false` when parent card uses WheelHandler)
Item {
    id: root

    property int value: 50
    property int from: 0
    property int to: 100
    property int wheelStep: 5
    property bool muted: false
    property color fillColor: Theme.accent
    property int trackHeight: 6
    property bool handleWheelDirectly: true

    signal valueEdited(int newValue)

    implicitWidth: 180
    implicitHeight: 30

    property bool dragging: false
    property int liveValue: value

    onValueChanged: {
        if (!dragging && !syncLockTimer.running) {
            liveValue = value
        }
    }

    readonly property real targetRatio: {
        if (muted) return 0.0
        const span = Math.max(1, to - from)
        return Math.max(0.0, Math.min(1.0, (liveValue - from) / span))
    }

    // Single animated ratio driving BOTH fill bar and thumb knob in exact lockstep
    property real displayRatio: targetRatio
    Behavior on displayRatio {
        enabled: !root.dragging
        NumberAnimation { duration: 70; easing.type: Easing.OutQuad }
    }

    function clampVal(v) {
        return Math.max(from, Math.min(to, Math.round(v)))
    }

    function applyFromX(mouseX) {
        const pad = 8
        const usable = Math.max(1, width - pad * 2)
        const norm = Math.max(0.0, Math.min(1.0, (mouseX - pad) / usable))
        const nextVal = clampVal(from + norm * (to - from))
        if (nextVal !== liveValue || muted) {
            liveValue = nextVal
            syncLockTimer.restart()
            valueEdited(nextVal)
        }
    }

    function nudgeByWheel(deltaY) {
        if (deltaY === 0) return
        const step = deltaY > 0 ? wheelStep : -wheelStep
        const nextVal = clampVal(liveValue + step)
        if (nextVal !== liveValue || muted) {
            liveValue = nextVal
            syncLockTimer.restart()
            valueEdited(nextVal)
        }
    }

    Timer {
        id: syncLockTimer
        interval: 600
    }

    // Track background
    Rectangle {
        id: track
        anchors.verticalCenter: parent.verticalCenter
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: 8
        anchors.rightMargin: 8
        height: root.trackHeight
        radius: height / 2
        color: Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, Theme.darkMode ? 0.16 : 0.14)

        // Active fill bar (locked directly to displayRatio, no second competing animation!)
        Rectangle {
            width: track.width * root.displayRatio
            height: parent.height
            radius: parent.radius
            color: root.fillColor
            visible: width > 1.0
        }
    }

    // Circular Fluent Thumb Handle (locked directly to displayRatio)
    Rectangle {
        id: thumb
        readonly property real knobSize: root.dragging ? 16 : (sliderMa.containsMouse ? 15 : 13)
        width: knobSize
        height: knobSize
        radius: knobSize / 2
        anchors.verticalCenter: parent.verticalCenter
        x: 8 + (track.width * root.displayRatio) - (width / 2)
        color: Theme.textPrimary
        border.width: 2.5
        border.color: root.fillColor

        Behavior on width { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }
        Behavior on height { NumberAnimation { duration: 100; easing.type: Easing.OutCubic } }
    }

    MouseArea {
        id: sliderMa
        anchors.fill: parent
        hoverEnabled: true
        preventStealing: true
        cursorShape: Qt.PointingHandCursor

        onPressed: function(mouse) {
            root.dragging = true
            root.applyFromX(mouse.x)
        }
        onPositionChanged: function(mouse) {
            if (pressed) {
                root.applyFromX(mouse.x)
            }
        }
        onReleased: {
            root.dragging = false
            syncLockTimer.restart()
        }
        onCanceled: {
            root.dragging = false
        }
        onWheel: function(wheel) {
            if (root.handleWheelDirectly) {
                root.nudgeByWheel(wheel.angleDelta.y)
                wheel.accepted = true
            } else {
                wheel.accepted = false
            }
        }
    }
}
