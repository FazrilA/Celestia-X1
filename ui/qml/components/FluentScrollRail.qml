import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Sleek Vertical Scrollbar Rail with Clickable Up / Down Arrow Buttons + Draggable Track Thumb!
// Auto-hides cleanly when content fits inside the viewport.
Item {
    id: rail

    property Flickable target: null
    property real stepPx: 96

    readonly property real maxScroll: target ? Math.max(0, target.contentHeight - target.height) : 0
    readonly property bool scrollable: maxScroll > 2
    readonly property real ratio: (target && target.contentHeight > 0)
                                  ? Math.max(0.12, Math.min(1.0, target.height / target.contentHeight))
                                  : 1.0
    readonly property real frac: (scrollable && target)
                                 ? Math.max(0.0, Math.min(1.0, target.contentY / maxScroll))
                                 : 0.0

    visible: scrollable
    width: 18

    function scrollBy(delta) {
        if (!target || !scrollable) return
        target.contentY = Math.max(0, Math.min(maxScroll, target.contentY + delta))
    }

    Timer {
        id: holdUpTimer
        interval: 80
        repeat: true
        onTriggered: rail.scrollBy(-rail.stepPx * 0.65)
    }

    Timer {
        id: holdDownTimer
        interval: 80
        repeat: true
        onTriggered: rail.scrollBy(rail.stepPx * 0.65)
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 4

        // Up Scroll Button
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 20
            radius: 6
            color: upMa.pressed
                   ? Theme.accent
                   : (upMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72))

            FluentIcon {
                anchors.centerIn: parent
                glyph: "\uE70E"
                size: 8
                color: upMa.pressed ? Theme.textOnAccent : (rail.frac > 0.005 ? Theme.textPrimary : Theme.textSecondary)
                opacity: rail.frac > 0.005 ? 1.0 : 0.35
            }

            MouseArea {
                id: upMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onPressed: { rail.scrollBy(-rail.stepPx); holdUpTimer.start() }
                onReleased: holdUpTimer.stop()
                onCanceled: holdUpTimer.stop()
            }
        }

        // Draggable & Clickable Scroll Track
        Rectangle {
            id: track
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: 6
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.55)

            readonly property real thumbH: Math.max(26, Math.round(height * rail.ratio))
            readonly property real travel: Math.max(0, height - thumbH - 4)

            Rectangle {
                id: thumb
                anchors.horizontalCenter: parent.horizontalCenter
                y: 2 + Math.round(track.travel * rail.frac)
                width: 8
                height: track.thumbH
                radius: 4
                color: trackMa.pressed
                       ? Theme.accent
                       : (trackMa.containsMouse
                          ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.85)
                          : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.50))
                Behavior on color { ColorAnimation { duration: 110 } }
            }

            MouseArea {
                id: trackMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor

                function jumpTo(py) {
                    if (!rail.target || !rail.scrollable || track.travel <= 0) return
                    const norm = Math.max(0.0, Math.min(1.0, (py - track.thumbH * 0.5) / track.travel))
                    rail.target.contentY = Math.round(norm * rail.maxScroll)
                }

                onPressed: function(mouse) { jumpTo(mouse.y) }
                onPositionChanged: function(mouse) { if (pressed) jumpTo(mouse.y) }
                onWheel: function(wheel) {
                    rail.scrollBy(wheel.angleDelta.y > 0 ? -rail.stepPx : rail.stepPx)
                    wheel.accepted = true
                }
            }
        }

        // Down Scroll Button
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 20
            radius: 6
            color: dnMa.pressed
                   ? Theme.accent
                   : (dnMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72))

            FluentIcon {
                anchors.centerIn: parent
                glyph: "\uE70D"
                size: 8
                color: dnMa.pressed ? Theme.textOnAccent : (rail.frac < 0.995 ? Theme.textPrimary : Theme.textSecondary)
                opacity: rail.frac < 0.995 ? 1.0 : 0.35
            }

            MouseArea {
                id: dnMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onPressed: { rail.scrollBy(rail.stepPx); holdDownTimer.start() }
                onReleased: holdDownTimer.stop()
                onCanceled: holdDownTimer.stop()
            }
        }
    }
}
