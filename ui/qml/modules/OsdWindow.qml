import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Caelestia-Shell Liquid-Merged Left-Bar OSD!
// - Melts seamlessly rightward from the Left Bar (`caelestia_frame.frag` osdRect) right beside the Controls cluster
// - Renders a thick Material You vertical capsule slider (Volume / Microphone / Brightness) with numeric/icon thumb
// - Auto-fuses into the bottom/top screen border if close to the edge
Window {
    id: osdWin

    required property var targetScreen
    property real anchorCenterY: 640
    property bool shown: false
    property bool controlsOpen: false
    onControlsOpenChanged: if (controlsOpen) {
        autoHideTimer.stop()
        shown = false
    }
    readonly property bool surfaceOpen: shown || (visualWidth > 0 && visualHeight > 0)
    property string osdKind: "volume" // "volume" | "mic" | "brightness"
    property int osdValue: 50
    property bool osdMuted: false
    property string osdLabel: "50%"

    readonly property string barEdge: Core.barPosition || "left"
    readonly property bool isHorizontalBar: barEdge === "top" || barEdge === "bottom"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property int pillW: isHorizontalBar ? 186 : 52
    readonly property int pillH: isHorizontalBar ? 52 : 186
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    property real monitorWidth: targetScreen ? targetScreen.width : Screen.width
    property real monitorHeight: targetScreen ? targetScreen.height : Screen.height
    property real localTopY: 500
    property real localLeftX: 500
    readonly property real visualCenter: isHorizontalBar ? (localLeftX + pillW * 0.5) : (localTopY + pillH * 0.5)

    // Bound directly into ScreenFrameWindow.osdWidth / osdHeight for smooth concave liquid morph on ANY edge!
    property real reveal: shown && !Core.fullscreenActive ? 1 : 0
    Behavior on reveal { enabled: !osdWin.controlsOpen; Anim { duration: 210 } }
    readonly property real visualWidth: controlsOpen ? 0 : isHorizontalBar ? pillW : pillW * reveal
    readonly property real visualHeight: controlsOpen ? 0 : isHorizontalBar ? pillH * reveal : pillH

    // Keep click-through OSD window permanently mapped (opacity/clip driven) so scrolling NEVER
    // creates or destroys a D3D11 DXGI swapchain (100% zero flicker on AMD/Windows DWM!)
    screen: targetScreen
    visible: !Core.fullscreenActive
    onClosing: event => {
        event.accepted = false
        autoHideTimer.stop()
        shown = false
    }
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool | Qt.WindowTransparentForInput

    width: pillW
    height: pillH
    x: 0
    y: 0

    function iconGlyph() {
        if (osdKind === "brightness") return "\uE706"
        if (osdKind === "mic") return (osdMuted || osdValue === 0) ? "\uF781" : "\uE720"
        if (osdMuted || osdValue === 0) return "\uE74F"
        if (osdValue > 60) return "\uE767"
        if (osdValue > 25) return "\uE994"
        return "\uE993"
    }

    function computeLocalTopY(monH) {
        const edge = Core.borderEnabled ? Math.max(4, Core.borderThickness) : 0
        const snapZone = 42
        const desiredY = anchorCenterY > 80 ? anchorCenterY : (monH - 180)
        const ideal = Math.round(desiredY - pillH * 0.5)
        if (ideal + pillH >= monH - edge - snapZone) {
            return Math.max(edge, monH - edge - pillH)
        }
        if (ideal <= edge + snapZone) {
            return edge
        }
        return ideal
    }

    function computeLocalLeftX(monW) {
        const edge = Core.borderEnabled ? Math.max(4, Core.borderThickness) : 0
        const snapZone = 42
        const desiredX = anchorCenterY > 80 ? anchorCenterY : (monW - 220)
        const ideal = Math.round(desiredX - pillW * 0.5)
        if (ideal + pillW >= monW - edge - snapZone) return Math.max(edge, monW - edge - pillW)
        if (ideal <= edge + snapZone) return edge
        return ideal
    }

    function syncPosition() {
        const m = WinSurface.monitorMetrics(osdWin, screenName, Core.taskbarHidden)
        monitorWidth = m.width
        monitorHeight = m.height
        let rx = 0
        let ry = 0
        if (barEdge === "left") {
            rx = barSize
            ry = computeLocalTopY(m.height)
            localTopY = ry
        } else if (barEdge === "right") {
            rx = Math.max(0, m.width - barSize - pillW)
            ry = computeLocalTopY(m.height)
            localTopY = ry
        } else if (barEdge === "top") {
            rx = computeLocalLeftX(m.width)
            ry = barSize
            localLeftX = rx
        } else {
            rx = computeLocalLeftX(m.width)
            ry = Math.max(0, m.height - barSize - pillH)
            localLeftX = rx
        }
        osdWin.x = m.x + rx
        osdWin.y = m.y + ry
        osdWin.width = pillW
        osdWin.height = pillH
        WinSurface.placeFlushOnScreen(osdWin, screenName, rx, ry, pillW, pillH)
    }

    function showOsd(kind, value, muted, label) {
        if (controlsOpen) return
        osdKind = kind
        osdValue = value
        osdMuted = muted
        osdLabel = label
        if (!shown) {
            syncPosition()
        }
        shown = true
        autoHideTimer.restart()
    }

    Timer {
        id: autoHideTimer
        interval: 1700
        onTriggered: osdWin.shown = false
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(osdWin, true, true)
        WinSurface.registerShellLayer(osdWin, screenName, "osd")
        syncPosition()
    }

    Connections {
        target: Core
        function onOsdTriggered(kind, value, muted, label) {
            osdWin.showOsd(kind, value, muted, label)
        }
        function onLayoutConfigChanged() {
            osdWin.syncPosition()
        }
    }

    // Content clips smoothly outward from ANY of the 4 bar edges while ScreenFrameWindow draws the liquid body!
    Item {
        x: osdWin.barEdge === "right" ? (parent.width - width) : 0
        y: osdWin.barEdge === "bottom" ? (parent.height - height) : 0
        width: osdWin.isHorizontalBar ? osdWin.width : osdWin.visualWidth
        height: osdWin.isHorizontalBar ? osdWin.visualHeight : osdWin.height
        clip: true
        opacity: {
            const dim = osdWin.isHorizontalBar ? osdWin.visualHeight : osdWin.visualWidth
            return Math.max(0, Math.min(1, (dim - 14) / 28.0))
        }

        // VERTICAL BAR OSD (Left / Right)
        ColumnLayout {
            visible: !osdWin.isHorizontalBar
            x: osdWin.barEdge === "right" ? 10 : 8
            y: 12
            width: osdWin.pillW - 18
            height: osdWin.pillH - 24
            spacing: 8

            Item {
                id: capsuleTrack
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 28
                Layout.fillHeight: true

                readonly property real frac: osdWin.osdMuted ? 0.0 : Math.max(0.0, Math.min(1.0, osdWin.osdValue / 100.0))
                readonly property real thumbD: 24
                readonly property real fillH: Math.max(thumbD + 4, height * frac)

                Rectangle {
                    anchors.fill: parent
                    radius: width * 0.5
                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.92)
                }

                Rectangle {
                    anchors.bottom: parent.bottom
                    anchors.left: parent.left
                    anchors.right: parent.right
                    height: Math.min(parent.height, capsuleTrack.fillH)
                    radius: width * 0.5
                    color: osdWin.osdMuted
                           ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.45)
                           : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.68)

                    Behavior on height { Anim { duration: 100 } }

                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        anchors.top: parent.top
                        anchors.topMargin: 2
                        width: capsuleTrack.thumbD
                        height: capsuleTrack.thumbD
                        radius: width * 0.5
                        color: osdWin.osdMuted ? Theme.error : Theme.accent

                        Text {
                            anchors.centerIn: parent
                            text: osdWin.osdMuted ? "M" : (osdWin.osdValue + "")
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textOnAccent
                        }
                    }
                }
            }

            FluentIcon {
                Layout.alignment: Qt.AlignHCenter
                glyph: osdWin.iconGlyph()
                size: 15
                color: osdWin.osdMuted ? Theme.error : Theme.accent
            }
        }

        // HORIZONTAL BAR OSD (Top / Bottom)
        RowLayout {
            visible: osdWin.isHorizontalBar
            x: 12
            y: osdWin.barEdge === "bottom" ? 10 : 8
            width: osdWin.pillW - 24
            height: osdWin.pillH - 18
            spacing: 8

            FluentIcon {
                Layout.alignment: Qt.AlignVCenter
                glyph: osdWin.iconGlyph()
                size: 15
                color: osdWin.osdMuted ? Theme.error : Theme.accent
            }

            Item {
                id: hCapsuleTrack
                Layout.alignment: Qt.AlignVCenter
                Layout.fillWidth: true
                Layout.preferredHeight: 28

                readonly property real frac: osdWin.osdMuted ? 0.0 : Math.max(0.0, Math.min(1.0, osdWin.osdValue / 100.0))
                readonly property real thumbD: 24
                readonly property real fillW: Math.max(thumbD + 4, width * frac)

                Rectangle {
                    anchors.fill: parent
                    radius: height * 0.5
                    color: Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, 0.92)
                }

                Rectangle {
                    anchors.left: parent.left
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    width: Math.min(parent.width, hCapsuleTrack.fillW)
                    radius: height * 0.5
                    color: osdWin.osdMuted
                           ? Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.45)
                           : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.68)

                    Behavior on width { Anim { duration: 100 } }

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.right: parent.right
                        anchors.rightMargin: 2
                        width: hCapsuleTrack.thumbD
                        height: hCapsuleTrack.thumbD
                        radius: height * 0.5
                        color: osdWin.osdMuted ? Theme.error : Theme.accent

                        Text {
                            anchors.centerIn: parent
                            text: osdWin.osdMuted ? "M" : (osdWin.osdValue + "")
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textOnAccent
                        }
                    }
                }
            }
        }
    }
}
