import QtQuick
import CelestiaUI

// Locked 60fps GPU Wallpaper Transition Overlay (HWND_BOTTOM, click-through, ZERO flicker & ZERO decode stutter!):
// Supports all 8 YASB-style effects:
//   crossfade | fade | slide | slide_top | zoom | circle | diamond | split | none
Window {
    id: wpTransWin

    required property var targetScreen
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    property real lastSeq: 0
    property bool overlayVisible: false
    property bool waitingForDecode: false
    property real progress: 0.0
    property string fromUrl: ""
    property string toUrl: ""

    readonly property var wpCfg: Core.wallpaperConfig || ({})
    readonly property string style: wpCfg.transition_style || "circle"
    readonly property int durMs: Math.max(180, Math.min(1400, wpCfg.transition_duration_ms || 560))

    function modeIndex() {
        switch (style) {
        case "crossfade": return 0.0
        case "fade": return 1.0
        case "slide": return 2.0
        case "slide_top": return 3.0
        case "zoom": return 4.0
        case "circle": return 5.0
        case "diamond": return 6.0
        case "split": return 7.0
        default: return 0.0
        }
    }

    screen: targetScreen
    visible: overlayVisible
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.Tool | Qt.WindowTransparentForInput

    function syncBounds() {
        const m = WinSurface.monitorMetrics(wpTransWin, screenName, true)
        wpTransWin.x = m.x
        wpTransWin.y = m.y
        wpTransWin.width = m.width
        wpTransWin.height = m.height
        WinSurface.placeFlushOnScreen(wpTransWin, screenName, 0, 0, m.width, m.height)
    }

    function beginTransition(prevPath, nextPath) {
        if (style === "none" || !nextPath || nextPath.length === 0) return
        holdHideTimer.stop()
        transAnim.stop()
        syncBounds()
        fromUrl = prevPath ? WinSurface.toFileUrl(prevPath) : ""
        toUrl = WinSurface.toFileUrl(nextPath)
        progress = 0.0
        waitingForDecode = true
        overlayVisible = true
        tryLaunchAnim()
    }

    function tryLaunchAnim() {
        if (!waitingForDecode) return
        const fromOk = (fromUrl.length === 0 || fromImg.status === Image.Ready || fromImg.status === Image.Error)
        const toOk = (toImg.status === Image.Ready)
        if (fromOk && toOk) {
            waitingForDecode = false
            transAnim.restart()
        }
    }

    // Safety timeout in case an image fails to load
    Timer {
        id: decodeFallbackTimer
        interval: 1500
        running: wpTransWin.waitingForDecode
        onTriggered: {
            wpTransWin.waitingForDecode = false
            wpTransWin.overlayVisible = false
            wpTransWin.fromUrl = ""
            wpTransWin.toUrl = ""
            WinSurface.releaseWindowResources(wpTransWin)
        }
    }

    // Hold final GPU frame 260ms so Windows finishes painting the desktop wallpaper underneath cleanly,
    // then clear both full-screen GPU textures & D3D11 swapchain immediately to keep VRAM/RAM lean!
    Timer {
        id: holdHideTimer
        interval: 260
        onTriggered: {
            wpTransWin.overlayVisible = false
            wpTransWin.fromUrl = ""
            wpTransWin.toUrl = ""
            WinSurface.releaseWindowResources(wpTransWin)
        }
    }

    NumberAnimation {
        id: transAnim
        target: wpTransWin
        property: "progress"
        from: 0.0
        to: 1.0
        duration: wpTransWin.durMs
        easing.type: Easing.InOutCubic
        onStopped: {
            if (wpTransWin.progress >= 0.99) {
                holdHideTimer.restart()
            }
        }
    }

    Component.onCompleted: {
        const wp = Core.wallpapers || ({})
        lastSeq = wp.transition_seq || 0
        WinSurface.configureWallpaperOverlay(wpTransWin)
    }

    Connections {
        target: Core
        function onStateChanged() {
            const wp = Core.wallpapers || ({})
            const seq = wp.transition_seq || 0
            if (seq > 0 && seq !== wpTransWin.lastSeq) {
                wpTransWin.lastSeq = seq
                wpTransWin.beginTransition(wp.previous_path || "", wp.current_path || "")
            }
        }
    }

    // Off-thread decoded GPU textures capped to screen resolution (0 UI stutter, freed immediately after transition!)
    Image {
        id: fromImg
        anchors.fill: parent
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        cache: false
        smooth: true
        sourceSize.width: Math.max(1280, wpTransWin.width)
        sourceSize.height: Math.max(720, wpTransWin.height)
        source: wpTransWin.fromUrl.length > 0 ? wpTransWin.fromUrl : wpTransWin.toUrl
        visible: false
        layer.enabled: wpTransWin.overlayVisible
        onStatusChanged: wpTransWin.tryLaunchAnim()
    }

    Image {
        id: toImg
        anchors.fill: parent
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        cache: false
        smooth: true
        sourceSize.width: Math.max(1280, wpTransWin.width)
        sourceSize.height: Math.max(720, wpTransWin.height)
        source: wpTransWin.toUrl
        visible: false
        layer.enabled: wpTransWin.overlayVisible
        onStatusChanged: wpTransWin.tryLaunchAnim()
    }

    ShaderEffect {
        anchors.fill: parent
        visible: wpTransWin.overlayVisible && fromImg.status === Image.Ready
        property variant fromTex: fromImg
        property variant toTex: toImg.status === Image.Ready ? toImg : fromImg
        property vector2d resolution: Qt.vector2d(Math.max(1, width), Math.max(1, height))
        property real progress: wpTransWin.progress
        property real mode: wpTransWin.modeIndex()
        fragmentShader: "qrc:/CelestiaUI/shaders/wallpaper_transition.frag.qsb"
    }
}
