import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Native HWND_BOTTOM Desktop Widget Host Window:
// - Stays pinned cleanly on the wallpaper behind open application windows
// - Rich Material You wallpaper-tinted tonal cards (end-4 / Android 15 style)
// - Built-in Clock supports 4 end-4 styles ("cookie", "digital_modern", "analog", "card")
//   PLUS Smooth Smart Auto-Position Animation with configurable duration, easing & deadzone sensitivity!
Window {
    id: widgetWin

    required property var targetScreen
    property string widgetId: ""
    property string widgetKind: "builtin"
    property bool isEnabled: false
    property int metaX: 88
    property int metaY: 48
    property int metaWidth: 240
    property int metaHeight: 112
    property real metaScale: 1.0
    property string metaQmlPath: ""
    property int metaReloadSeq: 1

    readonly property bool isClock: widgetId === "builtin:clock"
    readonly property bool isSystem: widgetId === "builtin:system"
    readonly property bool isMedia: widgetId === "builtin:media"
    readonly property string clockStyle: Core.clockStyle || "cookie"
    readonly property string mediaStyle: Core.mediaWidgetStyle || "poster"
    readonly property string systemStyle: Core.systemWidgetStyle || "bars"
    readonly property var presentation: Core.presentationConfig || ({})
    readonly property string mediaTitleAnimation: presentation.media_title_animation || "scroll-hold"
    readonly property real mediaTitleSpeed: presentation.media_title_speed === undefined ? 35 : Number(presentation.media_title_speed)
    readonly property int mediaTitleHoldMs: presentation.media_title_hold_ms === undefined ? 2500 : Number(presentation.media_title_hold_ms)
    readonly property bool mediaTitleActive: visible && isMedia && Core.hasMedia
        && !Core.fullscreenActive && !Core.gamingModeActive
    readonly property bool solidM3: Core.widgetSurfaceMode === "solid_m3"
    readonly property bool framelessClock: isClock && (clockStyle === "cookie" || clockStyle === "digital_modern" || clockStyle === "analog" || clockStyle === "stacked")
    readonly property bool customFullSurface: (isMedia && (mediaStyle === "poster" || mediaStyle === "material3"))
                                              || (isSystem && systemStyle === "material3")
                                              || (isClock && (clockStyle === "material3_pill" || clockStyle === "flip" || clockStyle === "editorial"))

    readonly property int cardRadius: {
        if (isMedia && mediaStyle === "poster") return 34
        if (isClock && clockStyle === "material3_pill") return 30
        if (solidM3 || (isMedia && mediaStyle === "material3") || (isSystem && systemStyle === "material3")) return 24
        return 20
    }

    // Safe bounded widget scaling (70% min so it never disappears, 175% max so it stays crisp & on-screen!)
    readonly property real minScale: 0.70
    readonly property real maxScale: 1.75
    property bool resizing: false
    property real liveScale: Math.max(minScale, Math.min(maxScale, metaScale || 1.0))

    onMetaScaleChanged: {
        if (!resizing) {
            liveScale = Math.max(minScale, Math.min(maxScale, metaScale || 1.0))
        }
    }

    readonly property int baseW: {
        if (isClock) {
            if (clockStyle === "cookie" || clockStyle === "analog") return 224
            if (clockStyle === "stacked") return 190
            if (clockStyle === "flip") return 262
            if (clockStyle === "editorial") return 296
            if (clockStyle === "digital_modern") return Core.timeAmPm.length > 0 ? 316 : 288
            if (clockStyle === "material3_pill") return 280
            return 276
        }
        if (isMedia) {
            if (mediaStyle === "poster") return 244
            if (mediaStyle === "material3") return 276
            if (mediaStyle === "vinyl") return 284
            return 268
        }
        if (isSystem) {
            if (systemStyle === "gauges") return 254
            if (systemStyle === "material3") return 264
            if (systemStyle === "compact") return 292
            return 244
        }
        return Math.max(120, metaWidth)
    }
    readonly property int baseH: {
        if (isClock) {
            if (clockStyle === "cookie" || clockStyle === "analog") return 224
            if (clockStyle === "stacked") return 238
            if (clockStyle === "flip") return 144
            if (clockStyle === "editorial") return 132
            if (clockStyle === "digital_modern") return 148
            if (clockStyle === "material3_pill") return 134
            return 126
        }
        if (isMedia) {
            if (mediaStyle === "poster") return 276
            if (mediaStyle === "material3") return 140
            if (mediaStyle === "vinyl") return 144
            return 104
        }
        if (isSystem) {
            if (systemStyle === "gauges") return 154
            if (systemStyle === "material3") return 156
            if (systemStyle === "compact") return 66
            return 148
        }
        return Math.max(60, metaHeight)
    }

    readonly property int targetW: Math.round(baseW * liveScale)
    readonly property int targetH: Math.round(baseH * liveScale)

    // Live interpolated media progress for Poster / Material 3 / Vinyl cards
    property double mediaSyncPosMs: 0
    property double mediaSyncClockMs: 0
    property double mediaLivePosMs: 0
    property bool mediaSeeking: false
    property real mediaSeekProgress: 0.0
    property int mediaSeekTargetMs: 0
    property real wavePhase: 0

    function formatMmSs(ms) {
        const totalSec = Math.max(0, Math.floor((ms || 0) / 1000))
        const m = Math.floor(totalSec / 60)
        const s = totalSec % 60
        return String(m).padStart(2, "0") + ":" + String(s).padStart(2, "0")
    }

    readonly property real mediaProgressRatio: {
        const dur = Core.mediaDurationMs || 0
        if (!Core.hasMedia || dur <= 0) return 0.0
        if (mediaSeeking) return Math.max(0.0, Math.min(1.0, mediaSeekProgress))
        return Math.max(0.0, Math.min(1.0, mediaLivePosMs / dur))
    }

    component MediaSeekArea: MouseArea {
        hoverEnabled: true
        enabled: Core.hasMedia && Core.mediaDurationMs > 0
        cursorShape: Qt.PointingHandCursor

        function updateSeek(mouse) {
            widgetWin.mediaSeekProgress = Math.max(0.0, Math.min(1.0, mouse.x / Math.max(1, width)))
        }

        onPressed: function(mouse) {
            widgetWin.mediaSeeking = true
            updateSeek(mouse)
        }
        onPositionChanged: function(mouse) {
            if (pressed) updateSeek(mouse)
        }
        onReleased: function(mouse) {
            updateSeek(mouse)
            widgetWin.mediaSeekTargetMs = Math.round(widgetWin.mediaSeekProgress * Core.mediaDurationMs)
            Core.mediaSeek(widgetWin.mediaSeekTargetMs)
            mediaSeekCommitTimer.restart()
        }
        onCanceled: widgetWin.finishMediaSeek()
    }

    function finishMediaSeek() {
        mediaSeekCommitTimer.stop()
        mediaSeeking = false
    }

    Timer {
        id: mediaSeekCommitTimer
        interval: 2200
        repeat: false
        onTriggered: widgetWin.finishMediaSeek()
    }

    Timer {
        interval: 330
        repeat: true
        running: widgetWin.visible && widgetWin.isMedia && Core.hasMedia && Core.mediaPlaying && !Core.gamingModeActive
        onTriggered: {
            const elapsed = Date.now() - widgetWin.mediaSyncClockMs
            const dur = Core.mediaDurationMs || 0
            let next = widgetWin.mediaSyncPosMs + elapsed
            if (dur > 0) next = Math.min(dur, next)
            widgetWin.mediaLivePosMs = next
            if (widgetWin.mediaStyle === "poster") {
                widgetWin.wavePhase += 0.45
                posterWaveCanvas.requestPaint()
            }
        }
    }

    readonly property int screenX: targetScreen ? targetScreen.virtualX : 0
    readonly property int screenY: targetScreen ? targetScreen.virtualY : 0
    readonly property int screenW: targetScreen ? targetScreen.width : Screen.width
    readonly property int screenH: targetScreen ? targetScreen.height : Screen.height

    // Smooth Smart Auto-Position Animation State (eliminates sudden teleportation!)
    property real animX: 0
    property real animY: 0
    property bool componentReady: false
    property real committedTargetX: -9999
    property real committedTargetY: -9999

    onAnimXChanged: {
        if (!dragging && componentReady) {
            widgetWin.x = Math.round(animX)
        }
    }
    onAnimYChanged: {
        if (!dragging && componentReady) {
            widgetWin.y = Math.round(animY)
        }
    }

    function resolvedEasingType() {
        const e = Core.clockAutoPlaceEasing || "out_cubic"
        if (e === "out_quint") return Easing.OutQuint
        if (e === "in_out_cubic") return Easing.InOutCubic
        if (e === "out_back") return Easing.OutBack
        return Easing.OutCubic
    }

    ParallelAnimation {
        id: smartGlideAnim
        NumberAnimation {
            id: glideX
            target: widgetWin
            property: "animX"
            duration: Math.max(120, Core.clockAutoPlaceDurationMs || 480)
            easing.type: widgetWin.resolvedEasingType()
        }
        NumberAnimation {
            id: glideY
            target: widgetWin
            property: "animY"
            duration: Math.max(120, Core.clockAutoPlaceDurationMs || 480)
            easing.type: widgetWin.resolvedEasingType()
        }
    }

    // Parsed Tier-2 out-of-process JSON/text data exposed directly to custom `Widget.qml`!
    readonly property var widgetData: {
        const raw = (Core.widgetDataMap && widgetId.length > 0) ? (Core.widgetDataMap[widgetId] || "") : ""
        if (!raw || raw.length === 0) return ({})
        try {
            return JSON.parse(raw)
        } catch (e) {
            return ({ text: raw })
        }
    }

    property bool dragging: false
    property real dragStartScreenX: 0
    property real dragStartScreenY: 0
    property int dragOriginWinX: 0
    property int dragOriginWinY: 0

    screen: targetScreen
    visible: componentReady && isEnabled && !Core.fullscreenActive
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.Tool | Qt.WindowDoesNotAcceptFocus

    width: targetW
    height: targetH

    function syncFromMeta(initial) {
        if ((!initial && !componentReady) || dragging || resizing) return
        let nextX = screenX + metaX
        let nextY = screenY + metaY
        const useSmart = isClock && Core.clockAutoPlace && !Core.widgetsEditMode

        if (useSmart) {
            const bEdge = Core.barPosition || "left"
            const bSz = Math.max(40, Math.min(72, Core.barWidth || 52))
            const minX = bEdge === "left" ? Math.max(64, bSz + 24) : 24
            const maxX = Math.max(minX, screenW - targetW - (bEdge === "right" ? (bSz + 24) : 28))
            const minY = bEdge === "top" ? Math.max(64, bSz + 20) : Math.max(24, Core.borderThickness + 20)
            const maxY = Math.max(minY, screenH - targetH - (bEdge === "bottom" ? (bSz + 24) : 42))
            const smartLocalX = Math.max(minX, Math.min(maxX, Math.round(screenW * Core.smartClockXNorm - targetW * 0.5)))
            const smartLocalY = Math.max(minY, Math.min(maxY, Math.round(screenH * Core.smartClockYNorm - targetH * 0.5)))
            nextX = screenX + smartLocalX
            nextY = screenY + smartLocalY
        }

        if (initial) {
            committedTargetX = nextX
            committedTargetY = nextY
            animX = nextX
            animY = nextY
            widgetWin.x = Math.round(nextX)
            widgetWin.y = Math.round(nextY)
            return
        }

        const dx = nextX - committedTargetX
        const dy = nextY - committedTargetY
        const dist = Math.sqrt(dx * dx + dy * dy)

        if (useSmart) {
            // Sensitivity deadzone: ignore tiny fluctuations so clock never jitters repeatedly
            const deadzone = Math.max(4, Core.clockAutoPlaceSensitivityPx || 24)
            if (dist < deadzone) return

            committedTargetX = nextX
            committedTargetY = nextY
            if (Core.clockSmoothAutoPlace) {
                // Seamlessly retarget mid-flight from current animated coordinates!
                smartGlideAnim.stop()
                glideX.from = animX
                glideX.to = nextX
                glideY.from = animY
                glideY.to = nextY
                smartGlideAnim.start()
            } else {
                smartGlideAnim.stop()
                animX = nextX
                animY = nextY
                widgetWin.x = Math.round(nextX)
                widgetWin.y = Math.round(nextY)
            }
        } else {
            if (dist < 1) return
            smartGlideAnim.stop()
            committedTargetX = nextX
            committedTargetY = nextY
            animX = nextX
            animY = nextY
            widgetWin.x = Math.round(nextX)
            widgetWin.y = Math.round(nextY)
        }
    }

    function formatSpeed(kbps) {
        if (kbps >= 1024) return (kbps / 1024.0).toFixed(1) + " MB/s"
        return kbps.toFixed(0) + " KB/s"
    }

    function greetingText() {
        const h = new Date().getHours()
        if (h < 12) return "Good Morning"
        if (h < 18) return "Good Afternoon"
        return "Good Evening"
    }

    function drawScallopedCookie(ctx, cx, cy, baseR, lobes, amp) {
        ctx.beginPath()
        const steps = 180
        for (let i = 0; i <= steps; i++) {
            const theta = (i / steps) * Math.PI * 2
            const r = baseR + amp * Math.cos(lobes * theta)
            const px = cx + r * Math.cos(theta)
            const py = cy + r * Math.sin(theta)
            if (i === 0) ctx.moveTo(px, py)
            else ctx.lineTo(px, py)
        }
        ctx.closePath()
    }

    onMetaXChanged: syncFromMeta()
    onMetaYChanged: syncFromMeta()
    onTargetWChanged: syncFromMeta()
    onTargetHChanged: syncFromMeta()

    function repaintCanvases() {
        if (!visible || Core.gamingModeActive) return
        if (isClock && clockStyle === "cookie") cookieCanvas.requestPaint()
        if (isClock && clockStyle === "analog") analogCanvas.requestPaint()
        if (isSystem && systemStyle === "gauges") sysGaugeCanvas.requestPaint()
        if (isMedia && mediaStyle === "poster") posterWaveCanvas.requestPaint()
    }

    Connections {
        target: Core
        function onStateChanged() {
            if (widgetWin.isClock) {
                widgetWin.syncFromMeta()
            }
        }
        function onMediaChanged() {
            if (widgetWin.isMedia) {
                if (widgetWin.mediaSeeking) {
                    widgetWin.mediaLivePosMs = Core.mediaPositionMs
                    widgetWin.mediaSyncPosMs = Core.mediaPositionMs
                    widgetWin.mediaSyncClockMs = Date.now()
                    if (Math.abs(Core.mediaPositionMs - widgetWin.mediaSeekTargetMs) <= 750) {
                        widgetWin.finishMediaSeek()
                    }
                } else {
                    widgetWin.mediaSyncPosMs = Core.mediaPositionMs
                    widgetWin.mediaSyncClockMs = Date.now()
                    widgetWin.mediaLivePosMs = Core.mediaPositionMs
                }
            }
        }
        function onClockChanged() {
            if (widgetWin.visible && !Core.gamingModeActive && widgetWin.isClock) {
                if (widgetWin.clockStyle === "cookie") cookieCanvas.requestPaint()
                if (widgetWin.clockStyle === "analog") analogCanvas.requestPaint()
            }
        }
        function onPerfChanged() {
            if (widgetWin.visible && !Core.gamingModeActive && widgetWin.isSystem && widgetWin.systemStyle === "gauges")
                sysGaugeCanvas.requestPaint()
        }
    }

    Connections {
        target: Theme
        function onDarkModeChanged() { widgetWin.repaintCanvases() }
        function onSurfaceChanged() { widgetWin.repaintCanvases() }
        function onSurfaceContainerHighChanged() { widgetWin.repaintCanvases() }
        function onAccentChanged() { widgetWin.repaintCanvases() }
        function onAccentSecondaryChanged() { widgetWin.repaintCanvases() }
        function onTextPrimaryChanged() { widgetWin.repaintCanvases() }
        function onTextSecondaryChanged() { widgetWin.repaintCanvases() }
    }

    onVisibleChanged: {
        if (visible) {
            syncFromMeta()
            WinSurface.configureDesktopWidget(widgetWin, Core.widgetsEditMode)
            Qt.callLater(repaintCanvases)
        }
    }

    Component.onCompleted: {
        // Apply the initial position and native layer before Qt shows the window.
        syncFromMeta(true)
        WinSurface.configureDesktopWidget(widgetWin, Core.widgetsEditMode)
        componentReady = true
    }

    Component.onDestruction: {
        WinSurface.unregisterDesktopWidget(widgetWin)
    }

    // Rich Material You Tonal Surface Card (Scaled crisply by `liveScale` from 70% to 175%!)
    Rectangle {
        x: 0
        y: 0
        width: widgetWin.baseW
        height: widgetWin.baseH
        scale: widgetWin.liveScale
        transformOrigin: Item.TopLeft
        radius: widgetWin.cardRadius
        color: "transparent"
        border.width: Core.widgetsEditMode ? 2 : ((widgetWin.framelessClock || widgetWin.customFullSurface) ? 0 : 1)
        border.color: Core.widgetsEditMode
                      ? Theme.accent
                      : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.darkMode ? 0.28 : 0.34)
        clip: true

        Rectangle {
            visible: !widgetWin.framelessClock && !widgetWin.customFullSurface
            anchors.fill: parent
            radius: widgetWin.cardRadius
            gradient: Gradient {
                orientation: Gradient.Vertical
                GradientStop {
                    position: 0.0
                    color: widgetWin.solidM3
                           ? Theme.surfaceContainer
                           : Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, Theme.darkMode ? 0.80 : 0.86)
                }
                GradientStop {
                    position: 1.0
                    color: widgetWin.solidM3
                           ? Theme.surface
                           : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.darkMode ? 0.86 : 0.90)
                }
            }
        }

        Rectangle {
            visible: !widgetWin.framelessClock && !widgetWin.customFullSurface && !widgetWin.solidM3
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            height: 44
            radius: widgetWin.cardRadius
            gradient: Gradient {
                GradientStop { position: 0.0; color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, Theme.darkMode ? 0.14 : 0.11) }
                GradientStop { position: 1.0; color: "transparent" }
            }
        }

        // =================================================================
        // BUILT-IN 1A: END-4 / MATERIAL 3 "COOKIE" SCALLOPED CLOCK
        // =================================================================
        Item {
            visible: widgetWin.isClock && widgetWin.clockStyle === "cookie"
            anchors.fill: parent

            Canvas {
                id: cookieCanvas
                anchors.fill: parent
                onAvailableChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onVisibleChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    const cx = width * 0.5
                    const cy = height * 0.5
                    widgetWin.drawScallopedCookie(ctx, cx, cy, width * 0.43, 12, 6.5)

                    const grad = ctx.createLinearGradient(0, 0, width, height)
                    const a0 = widgetWin.solidM3 ? 1.0 : (Theme.darkMode ? 0.88 : 0.92)
                    const a1 = widgetWin.solidM3 ? 1.0 : (Theme.darkMode ? 0.92 : 0.94)
                    grad.addColorStop(0, Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, a0).toString())
                    grad.addColorStop(1, Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, a1).toString())
                    ctx.fillStyle = grad
                    ctx.fill()

                    ctx.lineWidth = 1.6
                    ctx.strokeStyle = Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55).toString()
                    ctx.stroke()
                }
            }

            Column {
                anchors.centerIn: parent
                anchors.verticalCenterOffset: -8
                width: parent.width - 56
                spacing: 2

                Text {
                    width: parent.width
                    height: 60
                    text: Core.timeHm.length >= 2 ? Core.timeHm.slice(0, 2) : "--"
                    font.pixelSize: 52
                    font.weight: Font.Black
                    fontSizeMode: Text.Fit
                    minimumPixelSize: 32
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    color: Theme.textPrimary
                }
                Text {
                    width: parent.width
                    height: 60
                    text: Core.timeHm.length >= 5 ? Core.timeHm.slice(3, 5) : "--"
                    font.pixelSize: 52
                    font.weight: Font.Black
                    fontSizeMode: Text.Fit
                    minimumPixelSize: 32
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                    color: Theme.accent
                }

                StyledRect {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(parent.width, cookieDateTxt.implicitWidth + 16)
                    height: 22
                    radius: 11
                    color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                    Text {
                        id: cookieDateTxt
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        text: Core.timeAmPm.length > 0 ? (Core.timeAmPm + " • " + Core.dateShort) : Core.dateShort
                        font.pixelSize: 10
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        elide: Text.ElideRight
                        color: Theme.textPrimary
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 1B: END-4 "DIGITAL MODERN" FLOATING WALLPAPER TYPOGRAPHY
        // =================================================================
        Item {
            id: modernClock
            visible: widgetWin.isClock && widgetWin.clockStyle === "digital_modern"
            anchors.fill: parent
            readonly property color fgColor: (Core.clockAutoPlace && Core.smartClockOnLight) ? "#161822" : "#F8FAFF"
            readonly property color shadowColor: (Core.clockAutoPlace && Core.smartClockOnLight)
                                                 ? Qt.rgba(1, 1, 1, 0.55)
                                                 : Qt.rgba(0, 0, 0, 0.55)

            Column {
                anchors.centerIn: parent
                width: parent.width - 32
                spacing: 6

                Item {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(parent.width, modTimeTxt.implicitWidth + 4
                        + (modAmPm.visible ? modAmPm.implicitWidth + 10 : 0))
                    height: 80

                    Text {
                        x: 2; y: 3
                        width: modTimeTxt.width
                        height: modTimeTxt.height
                        text: modTimeTxt.text
                        font: modTimeTxt.font
                        fontSizeMode: Text.Fit
                        minimumPixelSize: modTimeTxt.minimumPixelSize
                        verticalAlignment: Text.AlignVCenter
                        color: modernClock.shadowColor
                    }
                    Text {
                        id: modTimeTxt
                        width: Math.max(0, parent.width - 4 - (modAmPm.visible ? modAmPm.implicitWidth + 10 : 0))
                        height: 76
                        text: Core.timeHm
                        font.pixelSize: 66
                        font.weight: Font.Black
                        font.letterSpacing: 0.5
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 36
                        verticalAlignment: Text.AlignVCenter
                        color: modernClock.fgColor
                    }
                    Text {
                        id: modAmPm
                        visible: text.length > 0
                        anchors.left: modTimeTxt.right
                        anchors.leftMargin: 10
                        anchors.baseline: modTimeTxt.baseline
                        text: Core.timeAmPm
                        font.pixelSize: 18
                        font.bold: true
                        color: modernClock.fgColor
                    }
                }

                StyledRect {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(parent.width, modDateTxt.implicitWidth + 20)
                    height: 24
                    radius: 12
                    color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.65)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

                    Text {
                        id: modDateTxt
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        text: Core.dateFull
                        font.pixelSize: 11
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        elide: Text.ElideRight
                        color: Theme.textPrimary
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 1C: END-4 / MATERIAL 3 "ANALOG" SCALLOPED DIAL CLOCK
        // =================================================================
        Item {
            visible: widgetWin.isClock && widgetWin.clockStyle === "analog"
            anchors.fill: parent

            Canvas {
                id: analogCanvas
                anchors.fill: parent
                onAvailableChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onVisibleChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    const cx = width * 0.5
                    const cy = height * 0.5
                    const baseR = width * 0.43

                    widgetWin.drawScallopedCookie(ctx, cx, cy, baseR, 12, 5.5)
                    const grad = ctx.createRadialGradient(cx - 20, cy - 20, 10, cx, cy, baseR + 10)
                    grad.addColorStop(0, Qt.rgba(Theme.surfaceContainerHigh.r, Theme.surfaceContainerHigh.g, Theme.surfaceContainerHigh.b, Theme.darkMode ? 0.90 : 0.94).toString())
                    grad.addColorStop(1, Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.darkMode ? 0.94 : 0.96).toString())
                    ctx.fillStyle = grad
                    ctx.fill()
                    ctx.lineWidth = 1.6
                    ctx.strokeStyle = Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55).toString()
                    ctx.stroke()

                    for (let i = 0; i < 12; i++) {
                        const ang = (i / 12) * Math.PI * 2 - Math.PI / 2
                        const r = baseR * 0.78
                        const dotR = (i % 3 === 0) ? 3.2 : 1.7
                        ctx.beginPath()
                        ctx.arc(cx + Math.cos(ang) * r, cy + Math.sin(ang) * r, dotR, 0, Math.PI * 2)
                        ctx.fillStyle = (i % 3 === 0) ? Theme.accent.toString() : Theme.textSecondary.toString()
                        ctx.fill()
                    }

                    const hh = parseInt(Core.timeHm.slice(0, 2)) || 0
                    const mm = parseInt(Core.timeHm.slice(3, 5)) || 0
                    const ss = parseInt(Core.timeSec) || 0

                    const hAng = (((hh % 12) + mm / 60.0) / 12.0) * Math.PI * 2 - Math.PI / 2
                    ctx.beginPath()
                    ctx.moveTo(cx, cy)
                    ctx.lineTo(cx + Math.cos(hAng) * (baseR * 0.44), cy + Math.sin(hAng) * (baseR * 0.44))
                    ctx.lineWidth = 6
                    ctx.lineCap = "round"
                    ctx.strokeStyle = Theme.textPrimary.toString()
                    ctx.stroke()

                    const mAng = ((mm + ss / 60.0) / 60.0) * Math.PI * 2 - Math.PI / 2
                    ctx.beginPath()
                    ctx.moveTo(cx, cy)
                    ctx.lineTo(cx + Math.cos(mAng) * (baseR * 0.65), cy + Math.sin(mAng) * (baseR * 0.65))
                    ctx.lineWidth = 4
                    ctx.lineCap = "round"
                    ctx.strokeStyle = Theme.accent.toString()
                    ctx.stroke()

                    const sAng = (ss / 60.0) * Math.PI * 2 - Math.PI / 2
                    ctx.beginPath()
                    ctx.moveTo(cx - Math.cos(sAng) * 12, cy - Math.sin(sAng) * 12)
                    ctx.lineTo(cx + Math.cos(sAng) * (baseR * 0.70), cy + Math.sin(sAng) * (baseR * 0.70))
                    ctx.lineWidth = 1.8
                    ctx.lineCap = "round"
                    ctx.strokeStyle = Theme.accentSecondary.toString()
                    ctx.stroke()

                    ctx.beginPath()
                    ctx.arc(cx, cy, 4.5, 0, Math.PI * 2)
                    ctx.fillStyle = Theme.accent.toString()
                    ctx.fill()
                }
            }
        }

        // =================================================================
        // BUILT-IN 1D: CLASSIC MATERIAL YOU "CARD" CLOCK
        // =================================================================
        ColumnLayout {
            visible: widgetWin.isClock && widgetWin.clockStyle === "card"
            anchors.fill: parent
            anchors.margins: 16
            spacing: 2

            Text {
                Layout.fillWidth: true
                text: widgetWin.greetingText().toUpperCase()
                font.pixelSize: 10
                font.bold: true
                color: Theme.accent
                elide: Text.ElideRight
            }

            RowLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 8
                Text {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.preferredHeight: 54
                    text: Core.timeHm
                    font.pixelSize: 44
                    font.bold: true
                    fontSizeMode: Text.Fit
                    minimumPixelSize: 28
                    verticalAlignment: Text.AlignVCenter
                    color: Theme.textPrimary
                }
                Column {
                    Layout.alignment: Qt.AlignVCenter
                    spacing: 1
                    Text {
                        text: Core.timeSec
                        font.pixelSize: 16
                        font.bold: true
                        color: Theme.accent
                    }
                    Text {
                        visible: text.length > 0
                        text: Core.timeAmPm
                        font.pixelSize: 11
                        font.bold: true
                        color: Theme.textSecondary
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                text: Core.dateFull
                font.pixelSize: 11
                color: Theme.textSecondary
                elide: Text.ElideRight
            }
        }

        // =================================================================
        // BUILT-IN 1E: SOLID MATERIAL 3 EXPRESSIVE PILL CLOCK (ZERO TRANSPARENCY!)
        // =================================================================
        Rectangle {
            visible: widgetWin.isClock && widgetWin.clockStyle === "material3_pill"
            anchors.fill: parent
            radius: 30
            color: Theme.surfaceContainer
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.32)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 16
                spacing: 4

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Rectangle {
                        Layout.preferredWidth: Math.min(pillGreetTxt.implicitWidth + 16, Math.max(0, widgetWin.width - 32) * 0.62)
                        Layout.minimumWidth: 0
                        Layout.preferredHeight: 22
                        radius: 11
                        color: Theme.accent
                        Text {
                            id: pillGreetTxt
                            anchors.fill: parent
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            text: widgetWin.greetingText().toUpperCase()
                            font.pixelSize: 9
                            font.bold: true
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                            fontSizeMode: Text.HorizontalFit
                            minimumPixelSize: 7
                            color: Theme.textOnAccent
                        }
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        Layout.minimumWidth: 0
                        text: Core.dateShort
                        font.pixelSize: 11
                        font.bold: true
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 8
                    Text {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        Layout.preferredHeight: 60
                        text: Core.timeHm
                        font.pixelSize: 48
                        font.weight: Font.Black
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 30
                        verticalAlignment: Text.AlignVCenter
                        color: Theme.textPrimary
                    }
                    Column {
                        Layout.alignment: Qt.AlignVCenter
                        spacing: 1
                        Text {
                            text: Core.timeSec
                            font.pixelSize: 16
                            font.bold: true
                            color: Theme.accent
                        }
                        Text {
                            visible: text.length > 0
                            text: Core.timeAmPm
                            font.pixelSize: 11
                            font.bold: true
                            color: Theme.textSecondary
                        }
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 1F: ANDROID 15 / END-4 "STACKED" GIANT VERTICAL CLOCK
        // =================================================================
        Item {
            id: stackedClock
            visible: widgetWin.isClock && widgetWin.clockStyle === "stacked"
            anchors.fill: parent
            readonly property color fgColor: (Core.clockAutoPlace && Core.smartClockOnLight) ? "#161822" : "#F8FAFF"
            readonly property color shColor: (Core.clockAutoPlace && Core.smartClockOnLight)
                                             ? Qt.rgba(1, 1, 1, 0.48)
                                             : Qt.rgba(0, 0, 0, 0.50)

            Column {
                anchors.centerIn: parent
                width: parent.width - 32
                spacing: 2

                Item {
                    width: parent.width
                    height: 88
                    Text {
                        x: 2; y: 3
                        width: stHr.width; height: stHr.height
                        text: stHr.text
                        font: stHr.font
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 48
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        color: stackedClock.shColor
                    }
                    Text {
                        id: stHr
                        width: parent.width - 3; height: parent.height - 3
                        text: Core.timeHm.length >= 2 ? Core.timeHm.slice(0, 2) : "--"
                        font.pixelSize: 80
                        font.weight: Font.Black
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 48
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        color: stackedClock.fgColor
                    }
                }
                Item {
                    width: parent.width
                    height: 88
                    Text {
                        x: 2; y: 3
                        width: stMin.width; height: stMin.height
                        text: stMin.text
                        font: stMin.font
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 48
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        color: stackedClock.shColor
                    }
                    Text {
                        id: stMin
                        width: parent.width - 3; height: parent.height - 3
                        text: Core.timeHm.length >= 5 ? Core.timeHm.slice(3, 5) : "--"
                        font.pixelSize: 80
                        font.weight: Font.Black
                        fontSizeMode: Text.Fit
                        minimumPixelSize: 48
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        color: Theme.accent
                    }
                }

                StyledRect {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: Math.min(parent.width, stMetaTxt.implicitWidth + 18)
                    height: 22
                    radius: 11
                    color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.72)
                    border.width: 1
                    border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)
                    Text {
                        id: stMetaTxt
                        anchors.fill: parent
                        anchors.leftMargin: 9
                        anchors.rightMargin: 9
                        text: Core.timeAmPm.length > 0 ? (Core.timeAmPm + " • " + Core.dateShort) : Core.dateShort
                        font.pixelSize: 10
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                        elide: Text.ElideRight
                        color: Theme.textPrimary
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 1G: RETRO SPLIT-FLAP "FLIP" DIGITAL CLOCK
        // =================================================================
        Rectangle {
            visible: widgetWin.isClock && widgetWin.clockStyle === "flip"
            anchors.fill: parent
            radius: 22
            color: widgetWin.solidM3 ? Theme.surface : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.42)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 10

                    FlipTile {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        digits: Core.timeHm.length >= 2 ? Core.timeHm.slice(0, 2) : "--"
                    }

                    FlipTile {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        digits: Core.timeHm.length >= 5 ? Core.timeHm.slice(3, 5) : "--"
                        ink: Theme.accent
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.40)
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: false
                    Layout.preferredHeight: 16
                    Text {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: Core.dateFull
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                    }
                    Text {
                        text: Core.timeSec
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.textSecondary
                    }
                    Text {
                        visible: text.length > 0
                        text: Core.timeAmPm
                        font.pixelSize: 9
                        font.bold: true
                        color: Theme.accent
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 1H: "EDITORIAL" ACCENT-STRIPE TYPOGRAPHY CLOCK
        // =================================================================
        Rectangle {
            visible: widgetWin.isClock && widgetWin.clockStyle === "editorial"
            anchors.fill: parent
            radius: 20
            color: widgetWin.solidM3 ? Theme.surfaceContainer : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.84)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

            RowLayout {
                anchors.fill: parent
                anchors.margins: 16
                spacing: 14

                Rectangle {
                    Layout.preferredWidth: 5
                    Layout.fillHeight: true
                    radius: 2.5
                    color: Theme.accent
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 2

                    Text {
                        Layout.fillWidth: true
                        text: widgetWin.greetingText().toUpperCase()
                        font.pixelSize: 9
                        font.bold: true
                        font.letterSpacing: 1.8
                        color: Theme.accent
                        elide: Text.ElideRight
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 6
                        Text {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            Layout.preferredHeight: 58
                            text: Core.timeHm
                            font.pixelSize: 48
                            font.weight: Font.Light
                            font.letterSpacing: 1
                            fontSizeMode: Text.Fit
                            minimumPixelSize: 28
                            verticalAlignment: Text.AlignVCenter
                            color: Theme.textPrimary
                        }
                        Column {
                            Layout.alignment: Qt.AlignVCenter
                            spacing: 1
                            Text {
                                visible: Core.timeAmPm.length > 0
                                text: Core.timeAmPm
                                font.pixelSize: 12
                                font.bold: true
                                color: Theme.accent
                            }
                            Text {
                                text: ":" + Core.timeSec
                                font.pixelSize: 12
                                font.weight: Font.Medium
                                color: Theme.textSecondary
                            }
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: Core.dateFull
                        font.pixelSize: 11
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 2A: SYSTEM MONITOR — CLASSIC BARS
        // =================================================================
        ColumnLayout {
            visible: widgetWin.isSystem && widgetWin.systemStyle === "bars"
            anchors.fill: parent
            anchors.margins: 14
            spacing: 8

            RowLayout {
                Layout.fillWidth: true
                StyledRect {
                    Layout.preferredWidth: 22; Layout.preferredHeight: 22; radius: 7
                    color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.20)
                    FluentIcon { anchors.centerIn: parent; glyph: "\uE9D9"; size: 12; color: Theme.accent }
                }
                Text { text: "SYSTEM MONITOR"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary; Layout.fillWidth: true }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 3
                RowLayout {
                    Layout.fillWidth: true
                    Text { text: "CPU"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary; Layout.fillWidth: true }
                    Text { text: Core.cpuPercent + "%"; font.pixelSize: 11; font.bold: true; color: Theme.accent }
                }
                Rectangle {
                    Layout.fillWidth: true; height: 6; radius: 3
                    color: Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.14)
                    Rectangle {
                        width: parent.width * Math.max(0.02, Math.min(1, Core.cpuPercent / 100.0))
                        height: parent.height; radius: 3; color: Theme.accent
                        Behavior on width { Anim { duration: 220 } }
                    }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 3
                RowLayout {
                    Layout.fillWidth: true
                    Text { text: "RAM"; font.pixelSize: 11; font.bold: true; color: Theme.textPrimary; Layout.fillWidth: true }
                    Text { text: Core.ramUsedGb.toFixed(1) + "/" + Core.ramTotalGb.toFixed(0) + " GB"; font.pixelSize: 11; font.bold: true; color: Theme.accentSecondary }
                }
                Rectangle {
                    Layout.fillWidth: true; height: 6; radius: 3
                    color: Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.14)
                    Rectangle {
                        width: parent.width * Math.max(0.02, Math.min(1, Core.ramPercent / 100.0))
                        height: parent.height; radius: 3; color: Theme.accentSecondary
                        Behavior on width { Anim { duration: 220 } }
                    }
                }
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                Row {
                    spacing: 4
                    FluentIcon { glyph: "\uE896"; size: 11; color: Theme.success }
                    Text { text: widgetWin.formatSpeed(Core.netDownKbps); font.pixelSize: 10; color: Theme.textSecondary }
                }
                Row {
                    spacing: 4
                    FluentIcon { glyph: "\uE898"; size: 11; color: Theme.accent }
                    Text { text: widgetWin.formatSpeed(Core.netUpKbps); font.pixelSize: 10; color: Theme.textSecondary }
                }
            }
        }

        // =================================================================
        // BUILT-IN 2B: SYSTEM MONITOR — RADIAL RING GAUGES
        // =================================================================
        ColumnLayout {
            visible: widgetWin.isSystem && widgetWin.systemStyle === "gauges"
            anchors.fill: parent
            anchors.margins: 12
            spacing: 6

            Canvas {
                id: sysGaugeCanvas
                Layout.fillWidth: true
                Layout.fillHeight: true
                onAvailableChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onVisibleChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onWidthChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onHeightChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    function drawGauge(cx, cy, r, pct, col, label, sub) {
                        const start = Math.PI * 0.78
                        const sweep = Math.PI * 1.44
                        ctx.lineCap = "round"
                        ctx.lineWidth = 8
                        ctx.beginPath()
                        ctx.arc(cx, cy, r, start, start + sweep)
                        ctx.strokeStyle = Qt.rgba(Theme.textPrimary.r, Theme.textPrimary.g, Theme.textPrimary.b, 0.14).toString()
                        ctx.stroke()

                        ctx.beginPath()
                        ctx.arc(cx, cy, r, start, start + sweep * Math.max(0.02, Math.min(1, pct / 100.0)))
                        ctx.strokeStyle = col.toString()
                        ctx.stroke()

                        ctx.textAlign = "center"
                        ctx.fillStyle = Theme.textPrimary.toString()
                        ctx.font = 'bold 16px "Segoe UI"'
                        ctx.fillText(Math.round(pct) + "%", cx, cy + 4)

                        ctx.fillStyle = Theme.textSecondary.toString()
                        ctx.font = 'bold 9px "Segoe UI"'
                        ctx.fillText(label, cx, cy + r * 0.72)
                        if (sub) {
                            ctx.font = '8px "Segoe UI"'
                            ctx.fillText(sub, cx, cy + r * 0.72 + 11)
                        }
                    }
                    const r = Math.min(width * 0.20, height * 0.40)
                    drawGauge(width * 0.27, height * 0.46, r, Core.cpuPercent, Theme.accent, "CPU", "")
                    drawGauge(width * 0.73, height * 0.46, r, Core.ramPercent, Theme.accentSecondary, "RAM", Core.ramUsedGb.toFixed(1) + "G")
                }
            }

            Rectangle {
                Layout.fillWidth: true
                Layout.preferredHeight: 26
                radius: 13
                color: Theme.surfaceContainerHigh
                Row {
                    anchors.centerIn: parent
                    spacing: 14
                    Row {
                        spacing: 4
                        FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE896"; size: 10; color: Theme.success }
                        Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netDownKbps); font.pixelSize: 10; font.bold: true; color: Theme.textPrimary }
                    }
                    Row {
                        spacing: 4
                        FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE898"; size: 10; color: Theme.accent }
                        Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netUpKbps); font.pixelSize: 10; font.bold: true; color: Theme.textPrimary }
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 2C: SYSTEM MONITOR — SOLID MATERIAL 3 BENTO TILES (ZERO TRANSPARENCY!)
        // =================================================================
        Rectangle {
            visible: widgetWin.isSystem && widgetWin.systemStyle === "material3"
            anchors.fill: parent
            radius: 24
            color: Theme.surface
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 12
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    spacing: 8

                    // CPU Solid Accent Tile
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: 16
                        color: Theme.accent
                        Column {
                            anchors.fill: parent
                            anchors.margins: 11
                            spacing: 2
                            Text { text: "CPU"; font.pixelSize: 10; font.bold: true; color: Theme.textOnAccent; opacity: 0.85 }
                            Text { text: Core.cpuPercent + "%"; font.pixelSize: 28; font.weight: Font.Black; color: Theme.textOnAccent }
                        }
                    }

                    // RAM Solid Tonal Container Tile
                    Rectangle {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        radius: 16
                        color: Theme.surfaceContainerHigh
                        Column {
                            anchors.fill: parent
                            anchors.margins: 11
                            spacing: 2
                            Text { text: "MEMORY"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }
                            Text { text: Core.ramPercent + "%"; font.pixelSize: 26; font.weight: Font.Black; color: Theme.textPrimary }
                            Text { text: Core.ramUsedGb.toFixed(1) + "/" + Core.ramTotalGb.toFixed(0) + " GB"; font.pixelSize: 9; color: Theme.textSecondary }
                        }
                    }
                }

                // Bottom Solid Network Pill
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 34
                    radius: 14
                    color: Theme.surfaceContainer
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        Row {
                            spacing: 5
                            FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE896"; size: 11; color: Theme.success }
                            Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netDownKbps); font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                        }
                        Item { Layout.fillWidth: true }
                        Row {
                            spacing: 5
                            FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE898"; size: 11; color: Theme.accent }
                            Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netUpKbps); font.pixelSize: 11; font.bold: true; color: Theme.textPrimary }
                        }
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 2D: SYSTEM MONITOR — COMPACT HORIZONTAL STRIP
        // =================================================================
        RowLayout {
            visible: widgetWin.isSystem && widgetWin.systemStyle === "compact"
            anchors.fill: parent
            anchors.margins: 12
            spacing: 10

            Column {
                Layout.fillWidth: true
                spacing: 1
                Text { text: "CPU"; font.pixelSize: 9; font.bold: true; color: Theme.textSecondary }
                Text { text: Core.cpuPercent + "%"; font.pixelSize: 16; font.bold: true; color: Theme.accent }
            }
            Rectangle { width: 1; Layout.fillHeight: true; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35) }
            Column {
                Layout.fillWidth: true
                spacing: 1
                Text { text: "RAM"; font.pixelSize: 9; font.bold: true; color: Theme.textSecondary }
                Text { text: Core.ramUsedGb.toFixed(1) + " GB"; font.pixelSize: 16; font.bold: true; color: Theme.textPrimary }
            }
            Rectangle { width: 1; Layout.fillHeight: true; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35) }
            Column {
                Layout.fillWidth: true
                spacing: 2
                Row {
                    spacing: 3
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE896"; size: 9; color: Theme.success }
                    Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netDownKbps); font.pixelSize: 10; font.bold: true; color: Theme.textPrimary }
                }
                Row {
                    spacing: 3
                    FluentIcon { anchors.verticalCenter: parent.verticalCenter; glyph: "\uE898"; size: 9; color: Theme.accent }
                    Text { anchors.verticalCenter: parent.verticalCenter; text: widgetWin.formatSpeed(Core.netUpKbps); font.pixelSize: 10; color: Theme.textSecondary }
                }
            }
        }

        // =================================================================
        // BUILT-IN 3A: NOW PLAYING — FULL-ART POSTER SQUIRCLE (EXACT USER REFERENCE!)
        // =================================================================
        Item {
            visible: widgetWin.isMedia && widgetWin.mediaStyle === "poster"
            anchors.fill: parent

            // Base solid dark fallback
            Rectangle {
                anchors.fill: parent
                radius: 34
                gradient: Gradient {
                    GradientStop { position: 0.0; color: Theme.surfaceContainerHigh }
                    GradientStop { position: 1.0; color: "#111318" }
                }
            }

            // Full-bleed GPU SDF Rounded Album Art Background!
            RoundedImage {
                id: posterArt
                imageScale: widgetWin.liveScale
                anchors.fill: parent
                radius: 34
                cacheImage: false
                source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
            }

            // Smooth bottom dark scrim gradient so white text & controls pop sharply over ANY artwork
            Rectangle {
                anchors.fill: parent
                radius: 34
                gradient: Gradient {
                    GradientStop { position: 0.0; color: Qt.rgba(0, 0, 0, 0.14) }
                    GradientStop { position: 0.42; color: Qt.rgba(0, 0, 0, 0.12) }
                    GradientStop { position: 0.72; color: Qt.rgba(0, 0, 0, 0.68) }
                    GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.90) }
                }
            }

            // Top-right animated waveform bars (matching reference image!)
            Canvas {
                id: posterWaveCanvas
                anchors.top: parent.top
                anchors.right: parent.right
                anchors.topMargin: 20
                anchors.rightMargin: 20
                width: 58
                height: 24
                onAvailableChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onVisibleChanged: if (available && visible && !Core.gamingModeActive) requestPaint()
                onPaint: {
                    const ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    const bars = 13
                    const bw = 2.4
                    const gap = (width - bars * bw) / (bars - 1)
                    const playing = Core.hasMedia && Core.mediaPlaying
                    ctx.fillStyle = "rgba(255,255,255,0.92)"
                    for (let i = 0; i < bars; i++) {
                        const env = 0.35 + 0.65 * Math.sin((i / (bars - 1)) * Math.PI)
                        const osc = playing
                            ? (0.35 + 0.65 * Math.abs(Math.sin(widgetWin.wavePhase + i * 0.72)))
                            : 0.22
                        const h = Math.max(4, height * env * osc)
                        const x = i * (bw + gap)
                        const y = (height - h) * 0.5
                        ctx.beginPath()
                        ctx.roundedRect(x, y, bw, h, bw * 0.5, bw * 0.5)
                        ctx.fill()
                    }
                }
            }

            // Center music icon fallback when nothing playing
            FluentIcon {
                visible: posterArt.status !== Image.Ready
                anchors.horizontalCenter: parent.horizontalCenter
                anchors.top: parent.top
                anchors.topMargin: 64
                glyph: "\uEC4F"
                size: 40
                color: Qt.rgba(1, 1, 1, 0.32)
            }

            // Bottom Overlay: Artist, Title, Progress Bar + Timestamps, Prev / [Pause Pill] / Next
            ColumnLayout {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.leftMargin: 20
                anchors.rightMargin: 20
                anchors.bottomMargin: 18
                spacing: 8

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    Text {
                        Layout.fillWidth: true
                        text: Core.hasMedia ? (Core.mediaArtist || Core.mediaApp) : "Now Playing"
                        font.pixelSize: 12
                        color: Qt.rgba(1, 1, 1, 0.78)
                        elide: Text.ElideRight
                    }
                    ScrollingTitle {
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                        font.pixelSize: 16
                        font.bold: true
                        color: "#FFFFFF"
                        animationStyle: widgetWin.mediaTitleAnimation
                        speed: widgetWin.mediaTitleSpeed
                        holdMs: widgetWin.mediaTitleHoldMs
                        active: widgetWin.mediaTitleActive
                    }
                }

                // Live Progress Bar + 01:20 / 02:41 Timestamps
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 4
                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 18
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            height: 4
                            radius: 2
                            color: Qt.rgba(1, 1, 1, 0.28)
                            Rectangle {
                                width: parent.width * widgetWin.mediaProgressRatio
                                height: parent.height
                                radius: 2
                                color: "#FFFFFF"
                                Behavior on width { NumberAnimation { duration: 220 } }
                            }
                        }
                        MediaSeekArea { anchors.fill: parent }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        Text {
                            text: widgetWin.formatMmSs(widgetWin.mediaLivePosMs)
                            font.pixelSize: 10
                            color: Qt.rgba(1, 1, 1, 0.72)
                        }
                        Item { Layout.fillWidth: true }
                        Text {
                            text: Core.mediaDurationMs > 0 ? widgetWin.formatMmSs(Core.mediaDurationMs) : "--:--"
                            font.pixelSize: 10
                            color: Qt.rgba(1, 1, 1, 0.72)
                        }
                    }
                }

                // Bottom Playback Row: Prev + Translucent Pill [|| Pause] + Next
                RowLayout {
                    Layout.fillWidth: true
                    Layout.topMargin: 2
                    Item { Layout.fillWidth: true }

                    Item {
                        Layout.preferredWidth: 32; Layout.preferredHeight: 32
                        MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 15; color: "#FFFFFF" }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                    }

                    Rectangle {
                        Layout.preferredWidth: 104
                        Layout.preferredHeight: 34
                        radius: 17
                        color: posterPlayMa.containsMouse ? Qt.rgba(1, 1, 1, 0.32) : Qt.rgba(1, 1, 1, 0.22)
                        border.width: 1
                        border.color: Qt.rgba(1, 1, 1, 0.18)

                        Row {
                            anchors.centerIn: parent
                            spacing: 6
                            MediaGlyph {
                                anchors.verticalCenter: parent.verticalCenter
                                kind: Core.mediaPlaying ? "pause" : "play"
                                size: 13
                                color: "#FFFFFF"
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: Core.mediaPlaying ? "Pause" : "Play"
                                font.pixelSize: 12
                                font.weight: Font.DemiBold
                                color: "#FFFFFF"
                            }
                        }

                        MouseArea {
                            id: posterPlayMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.mediaAction("play_pause")
                        }
                    }

                    Item {
                        Layout.preferredWidth: 32; Layout.preferredHeight: 32
                        MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 15; color: "#FFFFFF" }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                    }

                    Item { Layout.fillWidth: true }
                }
            }
        }

        // =================================================================
        // BUILT-IN 3B: NOW PLAYING — SOLID MATERIAL 3 EXPRESSIVE (ZERO TRANSPARENCY!)
        // =================================================================
        Rectangle {
            visible: widgetWin.isMedia && widgetWin.mediaStyle === "material3"
            anchors.fill: parent
            radius: 26
            color: Theme.surfaceContainer
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.30)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 13
                spacing: 8

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    StyledRect {
                        Layout.preferredWidth: 56
                        Layout.preferredHeight: 56
                        radius: 16
                        color: Theme.surfaceContainerHigh
                        RoundedImage {
                            imageScale: widgetWin.liveScale
                            id: m3Art
                            anchors.fill: parent
                            radius: 16
                            cacheImage: false
                            source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                        }
                        FluentIcon {
                            anchors.centerIn: parent
                            visible: m3Art.status !== Image.Ready
                            glyph: "\uEC4F"
                            size: 20
                            color: Theme.accent
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Text {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: Core.hasMedia ? Core.mediaApp.toUpperCase() : "MATERIAL 3 MEDIA"
                            font.pixelSize: 9
                            font.bold: true
                            color: Theme.accent
                            elide: Text.ElideRight
                        }
                        ScrollingTitle {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                            text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                            font.pixelSize: 13
                            font.bold: true
                            color: Theme.textPrimary
                            animationStyle: widgetWin.mediaTitleAnimation
                            speed: widgetWin.mediaTitleSpeed
                            holdMs: widgetWin.mediaTitleHoldMs
                            active: widgetWin.mediaTitleActive
                        }
                        Text {
                            Layout.fillWidth: true
                            text: Core.hasMedia ? Core.mediaArtist : "Start playback to control"
                            font.pixelSize: 11
                            color: Theme.textSecondary
                            elide: Text.ElideRight
                        }
                    }

                    // Material 3 Expressive Squircle Play/Pause FAB!
                    Rectangle {
                        Layout.preferredWidth: 44
                        Layout.preferredHeight: 44
                        radius: Core.mediaPlaying ? 15 : 22
                        color: Theme.accent
                        Behavior on radius { NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
                        MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 16; color: Theme.textOnAccent }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                    }
                }

                // Bottom Controls + Expressive Thick Progress Bar
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    StyledRect {
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24; radius: 12; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 11; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                    }

                    Item {
                        Layout.fillWidth: true
                        Layout.preferredHeight: 18
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: parent.width
                            height: 6
                            radius: 3
                            color: Theme.surfaceContainerHigh
                            Rectangle {
                                width: parent.width * widgetWin.mediaProgressRatio
                                height: parent.height
                                radius: 3
                                color: Theme.accent
                                Behavior on width { NumberAnimation { duration: 220 } }
                            }
                        }
                        MediaSeekArea { anchors.fill: parent }
                    }

                    Text {
                        text: widgetWin.formatMmSs(widgetWin.mediaLivePosMs)
                        font.pixelSize: 9
                        font.bold: true
                        color: Theme.textSecondary
                    }

                    StyledRect {
                        Layout.preferredWidth: 26; Layout.preferredHeight: 24; radius: 12; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 11; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 3C: NOW PLAYING — SPINNING VINYL TURNTABLE CARD
        // =================================================================
        RowLayout {
            visible: widgetWin.isMedia && widgetWin.mediaStyle === "vinyl"
            anchors.fill: parent
            anchors.margins: 10
            spacing: 12

            Item {
                Layout.preferredWidth: 88
                Layout.preferredHeight: 88

                Item {
                    id: vinylDisc
                    anchors.fill: parent

                    RotationAnimation on rotation {
                        from: 0
                        to: 360
                        duration: 5600
                        loops: Animation.Infinite
                        running: widgetWin.visible && widgetWin.isMedia && widgetWin.mediaStyle === "vinyl" && Core.hasMedia && Core.mediaPlaying && !Core.gamingModeActive
                    }

                    // Grooved dark vinyl record
                    Rectangle {
                        anchors.fill: parent
                        radius: width * 0.5
                        color: "#16181E"
                        border.width: 2
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                        Rectangle {
                            anchors.centerIn: parent
                            width: parent.width * 0.80; height: width; radius: width * 0.5
                            color: "transparent"
                            border.width: 1
                            border.color: Qt.rgba(1, 1, 1, 0.08)
                        }
                        Rectangle {
                            anchors.centerIn: parent
                            width: parent.width * 0.66; height: width; radius: width * 0.5
                            color: "transparent"
                            border.width: 1
                            border.color: Qt.rgba(1, 1, 1, 0.08)
                        }

                        // Spinning circular album art center label
                        RoundedImage {
                            imageScale: widgetWin.liveScale
                            id: vinylArt
                            anchors.centerIn: parent
                            width: 48
                            height: 48
                            radius: 24
                            cacheImage: false
                            source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                        }

                        FluentIcon {
                            anchors.centerIn: parent
                            visible: vinylArt.status !== Image.Ready
                            glyph: "\uEC4F"
                            size: 16
                            color: Theme.accent
                        }

                        // Center spindle hole
                        Rectangle {
                            anchors.centerIn: parent
                            width: 10; height: 10; radius: 5
                            color: Theme.surface
                            border.width: 1.5
                            border.color: Theme.accent
                        }
                    }
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 3

                Text {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: Core.hasMedia ? Core.mediaApp.toUpperCase() : "VINYL PLAYER"
                    font.pixelSize: 9
                    font.bold: true
                    color: Theme.accent
                    elide: Text.ElideRight
                }
                ScrollingTitle {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                    font.pixelSize: 13
                    font.bold: true
                    color: Theme.textPrimary
                    animationStyle: widgetWin.mediaTitleAnimation
                    speed: widgetWin.mediaTitleSpeed
                    holdMs: widgetWin.mediaTitleHoldMs
                    active: widgetWin.mediaTitleActive
                }
                Text {
                    Layout.fillWidth: true
                    text: Core.hasMedia ? Core.mediaArtist : "Spin a track"
                    font.pixelSize: 11
                    color: Theme.textSecondary
                    elide: Text.ElideRight
                }

                Item {
                    Layout.fillWidth: true
                    Layout.topMargin: 2
                    Layout.preferredHeight: 18
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        height: 3
                        radius: 1.5
                        color: Theme.surfaceContainerHigh
                        Rectangle {
                            width: parent.width * widgetWin.mediaProgressRatio
                            height: parent.height
                            radius: 1.5
                            color: Theme.accent
                        }
                    }
                    MediaSeekArea { anchors.fill: parent }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Text {
                        text: widgetWin.formatMmSs(widgetWin.mediaSeeking ? widgetWin.mediaSeekTargetMs : widgetWin.mediaLivePosMs)
                        font.pixelSize: 9
                        color: Theme.textSecondary
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: Core.mediaDurationMs > 0 ? widgetWin.formatMmSs(Core.mediaDurationMs) : "--:--"
                        font.pixelSize: 9
                        color: Theme.textSecondary
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.alignment: Qt.AlignHCenter
                    Layout.bottomMargin: 4
                    spacing: 6
                    StyledRect {
                        width: 26; height: 24; radius: 12; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 11; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                    }
                    StyledRect {
                        width: 34; height: 24; radius: 12; color: Theme.accent
                        MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 12; color: Theme.textOnAccent }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                    }
                    StyledRect {
                        width: 26; height: 24; radius: 12; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 11; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                    }
                }
            }
        }

        // =================================================================
        // BUILT-IN 3D: DESKTOP NOW PLAYING CLASSIC MINI CARD
        // =================================================================
        RowLayout {
            visible: widgetWin.isMedia && widgetWin.mediaStyle === "card"
            anchors.fill: parent
            anchors.margins: 12
            spacing: 10

            StyledRect {
                Layout.preferredWidth: 58
                Layout.preferredHeight: 58
                radius: 14
                color: Theme.surfaceContainerHigh
                border.width: 1
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

                RoundedImage {
                    imageScale: widgetWin.liveScale
                    id: desktopAlbumArt
                    anchors.fill: parent
                    anchors.margins: 1
                    radius: 13
                    cacheImage: false
                    source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                }
                FluentIcon {
                    anchors.centerIn: parent
                    visible: desktopAlbumArt.status !== Image.Ready
                    glyph: "\uEC4F"
                    size: 20
                    color: Theme.accent
                }
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                Text {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: Core.hasMedia ? Core.mediaApp.toUpperCase() : "NOW PLAYING"
                    font.pixelSize: 9
                    font.bold: true
                    color: Theme.accent
                    elide: Text.ElideRight
                }
                ScrollingTitle {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    text: Core.hasMedia ? Core.mediaTitle : "Nothing playing"
                    font.pixelSize: 13
                    font.bold: true
                    color: Theme.textPrimary
                    animationStyle: widgetWin.mediaTitleAnimation
                    speed: widgetWin.mediaTitleSpeed
                    holdMs: widgetWin.mediaTitleHoldMs
                    active: widgetWin.mediaTitleActive
                }
                Text {
                    Layout.fillWidth: true
                    text: Core.hasMedia ? Core.mediaArtist : "Play music to control here"
                    font.pixelSize: 11
                    color: Theme.textSecondary
                    elide: Text.ElideRight
                }

                Row {
                    spacing: 6
                    topPadding: 3
                    StyledRect {
                        width: 26; height: 24; radius: 8; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 12; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                    }
                    StyledRect {
                        width: 32; height: 24; radius: 8; color: Theme.accent
                        MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 13; color: Theme.textOnAccent }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                    }
                    StyledRect {
                        width: 26; height: 24; radius: 8; color: Theme.surfaceContainerHigh
                        MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 12; color: Theme.textPrimary }
                        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                    }
                }
            }
        }

        // =================================================================
        // TIER-1 + TIER-2 SANDBOXED CUSTOM QML WIDGET LOADER
        // =================================================================
        Loader {
            id: customLoader
            visible: widgetWin.widgetKind === "custom_qml"
            anchors.fill: parent
            asynchronous: true
            readonly property var widgetData: widgetWin.widgetData
            source: (widgetWin.widgetKind === "custom_qml" && widgetWin.isEnabled && widgetWin.metaQmlPath.length > 0)
                    ? (WinSurface.toFileUrl(widgetWin.metaQmlPath) + "?seq=" + widgetWin.metaReloadSeq)
                    : ""
        }

        Column {
            visible: widgetWin.widgetKind === "custom_qml" && customLoader.status === Loader.Error
            anchors.centerIn: parent
            width: parent.width - 24
            spacing: 4
            FluentIcon { anchors.horizontalCenter: parent.horizontalCenter; glyph: "\uEA39"; size: 18; color: Theme.error }
            Text {
                anchors.horizontalCenter: parent.horizontalCenter
                text: "Custom Widget Error"
                font.pixelSize: 12
                font.bold: true
                color: Theme.error
            }
            Text {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: "Fix Widget.qml and click Hot Reload"
                font.pixelSize: 10
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
            }
        }

        // =================================================================
        // EDIT MODE DRAG & BOUNDED RESIZE OVERLAY (70% – 175% Safe Bounds!)
        // =================================================================
        Rectangle {
            visible: Core.widgetsEditMode
            anchors.fill: parent
            radius: widgetWin.cardRadius
            color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, (dragMa.pressed || resizeMa.pressed) ? 0.22 : 0.10)

            StyledRect {
                anchors.top: parent.top
                anchors.right: parent.right
                anchors.margins: 8
                width: dragBadge.implicitWidth + 14
                height: 22
                radius: 7
                color: Theme.accent
                Row {
                    id: dragBadge
                    anchors.centerIn: parent
                    spacing: 4
                    FluentIcon { glyph: "\uE7C2"; size: 10; color: Theme.textOnAccent }
                    Text {
                        text: Math.round(widgetWin.liveScale * 100) + "%"
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.textOnAccent
                    }
                }
            }

            MouseArea {
                id: dragMa
                anchors.fill: parent
                cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor
                onPressed: function(mouse) {
                    smartGlideAnim.stop()
                    widgetWin.dragging = true
                    widgetWin.dragOriginWinX = widgetWin.x
                    widgetWin.dragOriginWinY = widgetWin.y
                    widgetWin.dragStartScreenX = widgetWin.x + mouse.x * widgetWin.liveScale
                    widgetWin.dragStartScreenY = widgetWin.y + mouse.y * widgetWin.liveScale
                }
                onPositionChanged: function(mouse) {
                    if (pressed) {
                        const curX = widgetWin.x + mouse.x * widgetWin.liveScale
                        const curY = widgetWin.y + mouse.y * widgetWin.liveScale
                        const dx = curX - widgetWin.dragStartScreenX
                        const dy = curY - widgetWin.dragStartScreenY
                        widgetWin.x = Math.max(widgetWin.screenX + 56, Math.round(widgetWin.dragOriginWinX + dx))
                        widgetWin.y = Math.max(widgetWin.screenY + 14, Math.round(widgetWin.dragOriginWinY + dy))
                        widgetWin.animX = widgetWin.x
                        widgetWin.animY = widgetWin.y
                    }
                }
                onReleased: {
                    widgetWin.dragging = false
                    widgetWin.committedTargetX = widgetWin.x
                    widgetWin.committedTargetY = widgetWin.y
                    const localX = widgetWin.x - widgetWin.screenX
                    const localY = widgetWin.y - widgetWin.screenY
                    if (widgetWin.isClock && Core.clockAutoPlace) {
                        Core.setClockAutoPlace(false)
                    }
                    Core.moveWidget(widgetWin.widgetId, localX, localY)
                }
                onWheel: function(wheel) {
                    const step = wheel.angleDelta.y > 0 ? 0.05 : -0.05
                    const nextS = Math.max(widgetWin.minScale, Math.min(widgetWin.maxScale, Math.round((widgetWin.liveScale + step) * 20) / 20.0))
                    widgetWin.liveScale = nextS
                    Core.resizeWidget(widgetWin.widgetId, nextS)
                    wheel.accepted = true
                }
            }

            // Bottom-Right Diagonal Resize Handle (drag to resize 70%–175%, double-click to reset 100%!)
            StyledRect {
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                anchors.margins: 6
                width: 24
                height: 24
                radius: 8
                color: resizeMa.containsMouse || resizeMa.pressed ? Theme.accent : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.92)
                border.width: 1
                border.color: Theme.accent

                FluentIcon {
                    anchors.centerIn: parent
                    glyph: "\uE740"
                    size: 11
                    color: resizeMa.containsMouse || resizeMa.pressed ? Theme.textOnAccent : Theme.accent
                }

                MouseArea {
                    id: resizeMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.SizeFDiagCursor
                    property real startScreenX: 0
                    property real startScreenY: 0
                    property real startScale: 1.0

                    onPressed: function(mouse) {
                        widgetWin.resizing = true
                        startScale = widgetWin.liveScale
                        const pt = mapToGlobal(mouse.x, mouse.y)
                        startScreenX = pt.x
                        startScreenY = pt.y
                    }
                    onPositionChanged: function(mouse) {
                        if (pressed) {
                            const pt = mapToGlobal(mouse.x, mouse.y)
                            const delta = ((pt.x - startScreenX) / Math.max(80, widgetWin.baseW)
                                           + (pt.y - startScreenY) / Math.max(60, widgetWin.baseH)) * 0.55
                            const nextS = Math.max(widgetWin.minScale, Math.min(widgetWin.maxScale, startScale + delta))
                            widgetWin.liveScale = Math.round(nextS * 100) / 100.0
                        }
                    }
                    onReleased: {
                        widgetWin.resizing = false
                        Core.resizeWidget(widgetWin.widgetId, widgetWin.liveScale)
                    }
                    onDoubleClicked: {
                        widgetWin.resizing = false
                        widgetWin.liveScale = 1.0
                        Core.resizeWidget(widgetWin.widgetId, 1.0)
                    }
                }
            }
        }
    }
}
