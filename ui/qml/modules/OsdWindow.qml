import QtQuick
import QtQuick.Layouts
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// Caelestia-Shell Liquid-Merged Left-Bar OSD!
// - Melts seamlessly rightward from the Left Bar (`caelestia_frame.frag` osdRect) right beside the Controls cluster
// - Renders a thick Material You vertical capsule slider (Volume / Microphone / Brightness) with numeric/icon thumb
// - Auto-fuses into the bottom/top screen border if close to the edge
Window {
    id: osdWin

    required property var targetScreen
    property real anchorCenterY: 640
    property bool shown: false
    property vector4d surfaceRadii: Qt.vector4d(20, 20, 20, 20)
    property var backgroundOccluders: []
    property var avoidRects: []
    property var targetRects: []
    property bool geometryReady: false
    readonly property bool surfaceOpen: shown || reveal > 0
    property string osdKind: "volume" // "volume" | "mic" | "brightness"
    property int osdValue: 50
    property bool osdMuted: false
    property string osdLabel: "50%"

    readonly property string barEdge: Core.barPosition || "left"
    readonly property string surfaceEdge: placement.edge
    readonly property bool isHorizontalOsd: surfaceEdge === "top" || surfaceEdge === "bottom"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property int pillW: placement.width
    readonly property int pillH: placement.height
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    property var screenMetrics: ({width: targetScreen ? targetScreen.width : Screen.width,
                                  height: targetScreen ? targetScreen.height : Screen.height})
    readonly property var surfaceInsets: SurfaceLayout.insets(barEdge, barSize, Core.frameStyle || "full",
        Core.borderEnabled, Core.borderThickness, Core.drawerEdge || "auto")
    readonly property var layoutInsets: {
        const m = screenMetrics
        const wx = m.workX === undefined ? 0 : m.workX
        const wy = m.workY === undefined ? 0 : m.workY
        const ww = m.workWidth === undefined ? m.width : m.workWidth
        const wh = m.workHeight === undefined ? m.height : m.workHeight
        return {left: Math.ceil(Math.max(surfaceInsets.left, wx)), top: Math.ceil(Math.max(surfaceInsets.top, wy)),
            right: Math.ceil(Math.max(surfaceInsets.right, m.width - wx - ww)),
            bottom: Math.ceil(Math.max(surfaceInsets.bottom, m.height - wy - wh))}
    }
    readonly property var placement: {
        const horizontal = barEdge === "top" || barEdge === "bottom"
        const extent = horizontal ? screenMetrics.width : screenMetrics.height
        const coord = anchorCenterY > 80 ? anchorCenterY : extent - (horizontal ? 220 : 180)
        // Reserve the whole capsule and both drawer states throughout reveal/resize animations.
        return SurfaceLayout.avoidEdge(barEdge, coord, 186, 52, screenMetrics.width, screenMetrics.height,
            layoutInsets, (avoidRects || []).concat(targetRects || []), 24)
    }
    readonly property real localTopY: placement.y
    readonly property real localLeftX: placement.x
    readonly property real visualCenter: isHorizontalOsd ? (localLeftX + pillW * 0.5) : (localTopY + pillH * 0.5)
    readonly property real visualX: localLeftX + (surfaceEdge === "right" ? pillW - visualWidth : 0)
    readonly property real visualY: localTopY + (surfaceEdge === "bottom" ? pillH - visualHeight : 0)
    onPlacementChanged: if (geometryReady) placeWindow()

    // Bound directly into ScreenFrameWindow.osdWidth / osdHeight for smooth concave liquid morph on ANY edge!
    property real reveal: shown && !Core.fullscreenActive ? 1 : 0
    Behavior on reveal { Anim { duration: 210 } }
    readonly property real visualWidth: isHorizontalOsd ? pillW : pillW * reveal
    readonly property real visualHeight: isHorizontalOsd ? pillH * reveal : pillH

    screen: targetScreen
    visible: surfaceOpen && !Core.fullscreenActive
    onVisibleChanged: {
        if (visible && geometryReady) syncPosition()
    }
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

    function syncPosition() {
        screenMetrics = WinSurface.monitorMetrics(osdWin, screenName, Core.taskbarHidden)
        placeWindow()
    }

    function placeWindow() {
        const m = screenMetrics
        osdWin.x = m.x + localLeftX
        osdWin.y = m.y + localTopY
        osdWin.width = pillW
        osdWin.height = pillH
        WinSurface.placeFlushOnScreen(osdWin, screenName, localLeftX, localTopY, pillW, pillH)
    }

    function showOsd(kind, value, muted, label) {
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
        geometryReady = true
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

    Connections {
        target: osdWin.targetScreen
        ignoreUnknownSignals: true
        function onDevicePixelRatioChanged() { Qt.callLater(osdWin.syncPosition) }
        function onGeometryChanged() { Qt.callLater(osdWin.syncPosition) }
        function onWidthChanged() { Qt.callLater(osdWin.syncPosition) }
        function onHeightChanged() { Qt.callLater(osdWin.syncPosition) }
        function onVirtualXChanged() { Qt.callLater(osdWin.syncPosition) }
        function onVirtualYChanged() { Qt.callLater(osdWin.syncPosition) }
        function onLogicalPixelDensityChanged() { Qt.callLater(osdWin.syncPosition) }
    }

    // Keep the body with its contents; the frame supplies only the liquid shoulders.
    RoundedSurface {
        objectName: "surfaceBackground"
        textureBounds: Qt.size(osdWin.pillW, osdWin.pillH)
        x: osdWin.surfaceEdge === "right" ? (parent.width - width) : 0
        y: osdWin.surfaceEdge === "bottom" ? (parent.height - height) : 0
        width: osdWin.isHorizontalOsd ? osdWin.width : osdWin.visualWidth
        height: osdWin.isHorizontalOsd ? osdWin.visualHeight : osdWin.height
        color: "transparent"
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        fillOrigin: Qt.point(osdWin.visualX, osdWin.visualY)
        fillOccluders: osdWin.backgroundOccluders
        cornerRadii: osdWin.surfaceRadii

        readonly property real contentOpacity: {
            const dim = osdWin.isHorizontalOsd ? osdWin.visualHeight : osdWin.visualWidth
            return Math.max(0, Math.min(1, (dim - 14) / 28.0))
        }

        // VERTICAL BAR OSD (Left / Right)
        ColumnLayout {
            opacity: parent.contentOpacity
            visible: !osdWin.isHorizontalOsd
            x: osdWin.surfaceEdge === "right" ? 10 : 8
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
            opacity: parent.contentOpacity
            visible: osdWin.isHorizontalOsd
            x: 12
            y: osdWin.surfaceEdge === "bottom" ? 10 : 8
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
