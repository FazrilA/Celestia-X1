import QtQuick
import QtQuick.Layouts
import QtQuick.Effects
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// Floating Synced Lyrics Pill anchored by its rendered width.
// - Configurable Pill Font Size (`pill_font_size`), Full Tab sizes, Animation ("scroll" | "fade" | "slide"),
//   50ms YASB/ytm-rs-paced Karaoke Glow sweep (accurately bounded to paintedWidth!),
//   AND Per-Script Custom Fonts (default Japanese: "Resource Han Rounded J")!
// - Click Pill -> Full Lyrics Karaoke Tab with Multi-Source Switcher, Origin Badge (Manual/Cache/Online),
//   Refresh Song, and Manual `.lrc` Folder/Delete actions!
Window {
    id: lyricsWin

    required property var targetScreen
    property var avoidRects: []
    property real dashboardCenterX: screenMetrics.width * 0.5
    property real dashboardCenterY: screenMetrics.height * 0.5
    property bool geometryReady: false
    property var screenMetrics: ({ width: targetScreen ? targetScreen.width : 1920,
                                    height: targetScreen ? targetScreen.height : 1080 })
    readonly property string screenName: targetScreen ? targetScreen.name : ""
    readonly property var presentation: Core.presentationConfig || ({})
    readonly property string position: validPosition(presentation.lyrics_position)
    readonly property bool avoidDrawers: presentation.lyrics_avoid_drawers === undefined
                                         ? true : !!presentation.lyrics_avoid_drawers
    readonly property bool taskbarHidden: !!Core.taskbarHidden

    property bool expanded: false
    property bool justOpened: false
    property real panelReveal: 0
    readonly property bool panelPresented: expanded || panelReveal > 0

    // Smooth transition state for compact pill
    property string displayedLine: ""
    property string outgoingLine: ""
    property real transitionProg: 1.0
    // Only interpolate between media samples; seeks and pause replace this anchor immediately.
    property double playbackPositionMs: 0
    property double syncMediaPosMs: 0
    property double syncClockMs: 0

    readonly property var cfg: Core.lyricsConfig || ({})
    readonly property string layerMode: cfg.layer_mode || "always_on_top"
    readonly property bool clickThrough: !!cfg.click_through
    readonly property bool hideInFullscreen: !!cfg.hide_in_fullscreen
    readonly property bool allowOverFullscreen: clickThrough && layerMode === "always_on_top" && !hideInFullscreen
    readonly property bool blockedByFullscreen: Core.fullscreenActive && !allowOverFullscreen
    readonly property var currentPosOffset: {
        const map = presentation.lyrics_offsets
        const pair = (map && map[position]) ? map[position] : null
        if (pair && pair.length >= 2) {
            return [
                Math.max(0, Math.min(600, Number(pair[0]) || 0)),
                Math.max(0, Math.min(600, Number(pair[1]) || 0))
            ]
        }
        return [0, 0]
    }
    readonly property int offsetX: currentPosOffset[0]
    readonly property int offsetY: currentPosOffset[1]
    readonly property string animStyle: cfg.animation_style || "scroll"
    readonly property int animDuration: Math.max(80, Math.min(800, cfg.animation_duration_ms || 240))
    readonly property bool karaokeOn: cfg.karaoke_enabled === undefined ? true : !!cfg.karaoke_enabled
    readonly property int karaokeOffsetMs: cfg.karaoke_offset_ms || 0
    readonly property int pillFontSize: Math.max(10, Math.min(26, cfg.pill_font_size || 14))
    // Leave room for the expanded panel even when a provider returns a whole verse.
    readonly property int pillHeight: Math.min(Math.floor(layoutBounds.height),
        Math.max(32, pillFontSize + 18, Math.min(Math.floor(layoutBounds.height / 3),
                 Math.ceil(compactMeasureTxt.height) + 12)))
    readonly property int normalFontSize: Math.max(10, Math.min(24, cfg.font_size || 13))
    readonly property int activeFontSize: Math.max(12, Math.min(30, cfg.active_font_size || 16))
    readonly property int lineSpacingVal: Math.max(4, Math.min(28, cfg.line_spacing || 12))
    readonly property real textAlpha: Math.max(0.25, Math.min(1.0, cfg.text_opacity || 0.72))
    readonly property string alignMode: cfg.alignment || "left"
    readonly property color resolvedNormalColor: (cfg.normal_color && cfg.normal_color.length > 0) ? cfg.normal_color : Theme.textPrimary
    readonly property color resolvedActiveColor: (cfg.active_color && cfg.active_color.length > 0) ? cfg.active_color : Theme.textPrimary
    readonly property color resolvedKaraokeColor: (cfg.karaoke_color && cfg.karaoke_color.length > 0) ? cfg.karaoke_color : Theme.accent

    onKaraokeOffsetMsChanged: recomputeSmoothProgress()

    function fontForText(text) {
        const s = text || ""
        let hasKana = false
        let hasHangul = false
        let hasCyrillic = false
        let hasHan = false
        for (let i = 0; i < s.length; i++) {
            const c = s.charCodeAt(i)
            if ((c >= 0x3040 && c <= 0x30FF) || (c >= 0x31F0 && c <= 0x31FF)) hasKana = true
            else if ((c >= 0xAC00 && c <= 0xD7AF) || (c >= 0x1100 && c <= 0x11FF)) hasHangul = true
            else if (c >= 0x0400 && c <= 0x04FF) hasCyrillic = true
            else if (c >= 0x4E00 && c <= 0x9FFF) hasHan = true
        }
        if (hasKana) return cfg.font_japanese || "Resource Han Rounded J"
        if (hasHangul) return cfg.font_korean || "Malgun Gothic"
        if (hasCyrillic) return cfg.font_cyrillic || "Segoe UI"
        if (hasHan) return cfg.font_chinese || "Microsoft YaHei UI"
        return cfg.font_default || "Segoe UI"
    }

    function hAlign() {
        if (alignMode === "center") return Text.AlignHCenter
        if (alignMode === "right") return Text.AlignRight
        return Text.AlignLeft
    }

    function originLabel() {
        if (Core.lyricsOrigin === "manual") return "Manual"
        if (Core.lyricsOrigin === "cache") return "Cached"
        if (Core.lyricsOrigin === "online") return "Online"
        return ""
    }

    function updateDisplayedLyrics() {
        if (!visible) return
        const incoming = (Core.lyricsHasLyrics ? Core.lyricsCurrentLine : Core.lyricsStatusNote) || ""
        if (incoming !== displayedLine) {
            outgoingLine = displayedLine
            displayedLine = incoming
            lineTransAnim.restart()
        }
        const activeIndex = Core.lyricsActiveIndex
        const list = panelContent.item ? panelContent.item.list : null
        if (expanded && list && activeIndex >= 0 && activeIndex < list.count
                && list.currentIndex !== activeIndex) {
            list.currentIndex = activeIndex
        }
    }

    function recomputeSmoothProgress() {
        const elapsed = Core.mediaPlaying ? Math.min(450, Math.max(0, Date.now() - syncClockMs)) : 0
        playbackPositionMs = Math.max(0, syncMediaPosMs + elapsed + karaokeOffsetMs)
    }

    function karaokeState(line, positionMs) {
        const text = line.text || ""
        const words = line.words || []
        let result = { completed: 0, leadStart: 0, leadEnd: 0, glow: 0, timed: words.length > 0 }
        let cursor = 0
        for (let i = 0; i < words.length; ++i) {
            const word = words[i]
            const hasRange = word.start_utf16 != null || word.end_utf16 != null
            const start = hasRange ? word.start_utf16 : text.indexOf(word.text, cursor)
            const end = hasRange ? word.end_utf16 : start + (word.text || "").length
            if (!Number.isInteger(start) || !Number.isInteger(end) || start < cursor
                    || end <= start || end > text.length || text.slice(start, end) !== word.text
                    || word.end_ms < word.start_ms) continue
            cursor = end
            if (positionMs >= word.end_ms) result.completed = end
            if (positionMs < word.start_ms) continue
            // Better Lyrics-style glyph glow, decaying after the real word end, never in advance.
            const fadeMs = Math.max(1200, (word.end_ms - word.start_ms) * 1.2)
            const glow = positionMs < word.end_ms
                ? Math.min(1, (positionMs - word.start_ms) / 80)
                : Math.max(0, 1 - (positionMs - word.end_ms) / fadeMs)
            if (glow > 0) {
                result.leadStart = start
                result.leadEnd = end
                result.glow = glow
            }
        }
        if (!result.timed && positionMs >= line.time_ms) {
            result.completed = text.length
            const end = line.end_ms === undefined ? Core.lyricsLineEndMs : line.end_ms
            if (end > line.time_ms && positionMs < end) {
                result.leadEnd = text.length
                result.glow = Math.min(1, (positionMs - line.time_ms) / 120)
                    * Math.max(0, 1 - (positionMs - line.time_ms) / Math.max(1200, end - line.time_ms))
            }
        }
        return result
    }

    component KaraokeText: Item {
        id: lyricText
        property string text: ""
        property font font
        property int horizontalAlignment: TextEdit.AlignLeft
        property color color: "white"
        property color accent: "white"
        property bool karaoke: false
        property var timing: ({ completed: 0, leadStart: 0, leadEnd: 0, glow: 0, timed: false })
        implicitHeight: plainText.implicitHeight
        height: implicitHeight

        // Both layers shape the complete plain string, including bidi runs, combining marks and ZWJ.
        TextEdit {
            id: plainText
            width: parent.width
            text: lyricText.text
            textFormat: TextEdit.PlainText
            wrapMode: TextEdit.Wrap
            font: lyricText.font
            horizontalAlignment: lyricText.horizontalAlignment
            readOnly: true
            activeFocusOnPress: false
            selectByMouse: false
            cursorVisible: false
            persistentSelection: true
            selectionColor: "transparent"
            selectedTextColor: lyricText.color
            color: lyricText.karaoke && lyricText.timing.timed
                ? Qt.rgba(lyricText.color.r, lyricText.color.g, lyricText.color.b, lyricText.color.a * 0.36)
                : lyricText.color
            function updateSelection() {
                const end = lyricText.karaoke ? lyricText.timing.completed : 0
                if (selectionStart !== 0 || selectionEnd !== end) select(0, end)
            }
            onTextChanged: Qt.callLater(updateSelection)
            Component.onCompleted: updateSelection()
        }

        Loader {
            id: glowLayer
            width: parent.width
            active: lyricText.karaoke
            sourceComponent: TextEdit {
                text: lyricText.text
                textFormat: TextEdit.PlainText
                wrapMode: TextEdit.Wrap
                font: lyricText.font
                horizontalAlignment: lyricText.horizontalAlignment
                readOnly: true
                activeFocusOnPress: false
                selectByMouse: false
                cursorVisible: false
                persistentSelection: true
                selectionColor: "transparent"
                selectedTextColor: lyricText.accent
                color: "transparent"
                visible: lyricText.timing.glow > 0
                opacity: lyricText.timing.glow
                Accessible.ignored: true
                layer.enabled: visible
                layer.effect: MultiEffect {
                    shadowEnabled: true
                    shadowColor: lyricText.accent
                    shadowOpacity: 0.85
                    blurMax: 16
                    shadowBlur: 0.7
                    shadowHorizontalOffset: 0
                    shadowVerticalOffset: 0
                    autoPaddingEnabled: true
                }
                function updateSelection() {
                    const start = lyricText.timing.leadStart
                    const end = lyricText.timing.leadEnd
                    if (selectionStart !== start || selectionEnd !== end) select(start, end)
                }
                onTextChanged: Qt.callLater(updateSelection)
                Component.onCompleted: updateSelection()
            }
        }

        onTimingChanged: {
            if (plainText) plainText.updateSelection()
            if (glowLayer.item) glowLayer.item.updateSelection()
        }
        onKaraokeChanged: if (plainText) plainText.updateSelection()
    }

    readonly property bool visibleBySetting: {
        const v = Core.widgetVisibility
        return (!v || v.show_lyrics === undefined) ? true : !!v.show_lyrics
    }

    readonly property bool shouldShow: visibleBySetting
                                       && (Core.lyricsHasLyrics || (Core.lyricsStatusNote && Core.lyricsStatusNote.length > 0))
                                       && (Core.mediaPlaying || panelPresented)
                                       && !blockedByFullscreen

    readonly property string barEdge: Core.barPosition || "left"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property string drawerEdge: SurfaceLayout.drawerEdge(barEdge, Core.drawerEdge || "auto")
    readonly property var surfaceInsets: SurfaceLayout.insets(barEdge, barSize, Core.frameStyle || "full",
                                                            Core.borderEnabled, Core.borderThickness, drawerEdge)
    readonly property var layoutInsets: {
        const m = screenMetrics
        const wx = m.workX === undefined ? 0 : m.workX
        const wy = m.workY === undefined ? 0 : m.workY
        const ww = m.workWidth === undefined ? m.width : m.workWidth
        const wh = m.workHeight === undefined ? m.height : m.workHeight
        return { left: Math.ceil(Math.max(surfaceInsets.left, wx)), top: Math.ceil(Math.max(surfaceInsets.top, wy)),
            right: Math.ceil(Math.max(surfaceInsets.right, m.width - wx - ww)),
            bottom: Math.ceil(Math.max(surfaceInsets.bottom, m.height - wy - wh)) }
    }
    readonly property var layoutBounds: ({ x: layoutInsets.left + 8, y: layoutInsets.top + 8,
        width: Math.max(1, screenMetrics.width - layoutInsets.left - layoutInsets.right - 16),
        height: Math.max(1, screenMetrics.height - layoutInsets.top - layoutInsets.bottom - 16) })
    readonly property int compactWidth: Math.max(1, Math.min(Math.floor(layoutBounds.width), 542,
        Math.max(138, Math.ceil(measureTxt.implicitWidth)
                     + Math.ceil(noteIcon.implicitWidth) + Math.ceil(chevron.implicitWidth) + 2 * (12 + 8) + 4)))
    readonly property int panelWidth: Math.max(1, Math.min(444, Math.floor(layoutBounds.width)))
    readonly property int panelGap: Math.min(6, Math.max(0, Math.floor(layoutBounds.height) - pillHeight))
    readonly property int maxPanelHeight: 440
    readonly property int panelHeight: Math.max(0, Math.min(maxPanelHeight, Math.floor(layoutBounds.height) - pillHeight - panelGap))
    readonly property bool panelAbove: position.startsWith("bottom_")
    readonly property real targetHorizontalAnchor: position.endsWith("_left") ? 0 : (position.endsWith("_right") ? 1 : 0.5)
    readonly property real targetVerticalAnchor: position.startsWith("top_") ? 0 : (position.startsWith("bottom_") ? 1 : 0.5)
    // Keep the existing layout envelope independent of the retained native backing surface.
    property int compactHoldWidth: compactWidth
    onCompactWidthChanged: {
        if (compactWidth >= compactHoldWidth || !visible) {
            winShrinkTimer.stop()
            compactHoldWidth = compactWidth
        } else {
            winShrinkTimer.restart()
        }
        Qt.callLater(updateBackingSize)
    }
    readonly property int winW: Math.min(Math.floor(layoutBounds.width),
        Math.max(panelPresented ? panelWidth : 0, compactWidth, compactHoldWidth))
    readonly property int winH: pillHeight + (panelPresented ? panelGap + panelHeight : 0)
    property int backingWidth: winW
    property int backingHeight: winH
    property int compactBackingWidth: 1
    property int compactBackingHeight: 1
    readonly property int surfaceWidth: Math.max(1, Math.min(Math.floor(layoutBounds.width), backingWidth))
    readonly property int surfaceHeight: Math.max(1, Math.min(Math.floor(layoutBounds.height), backingHeight))
    readonly property var anchorPoint: {
        const base = SurfaceLayout.anchor(position, 0, 0, screenMetrics.width,
                                          screenMetrics.height, layoutInsets, 8)
        if (position.endsWith("_center")) base.x = dashboardCenterX
        if (position.startsWith("center_")) base.y = dashboardCenterY
        const delta = SurfaceLayout.lyricsOffset(position, offsetX, offsetY)
        base.x += delta.dx
        base.y += delta.dy
        return base
    }
    readonly property var targetRect: ({ x: anchorPoint.x - winW * targetHorizontalAnchor,
        y: anchorPoint.y - (targetVerticalAnchor === 0.5 ? pillHeight : winH) * targetVerticalAnchor,
        width: winW, height: winH })
    readonly property var clampedRect: ({ x: Math.max(layoutBounds.x,
        Math.min(layoutBounds.x + layoutBounds.width - winW, targetRect.x)),
        y: Math.max(layoutBounds.y, Math.min(layoutBounds.y + layoutBounds.height - winH, targetRect.y)),
        width: winW, height: winH })
    readonly property var avoidedPosition: avoidDrawers
        ? SurfaceLayout.avoid(clampedRect, avoidRects || [], layoutBounds, 12) : clampedRect
    property real anchorX: anchorPoint.x
    property real anchorY: anchorPoint.y
    property real horizontalAnchor: targetHorizontalAnchor
    property real verticalAnchor: targetVerticalAnchor
    property real dodgeX: avoidedPosition.x - targetRect.x
    property real dodgeY: avoidedPosition.y - targetRect.y
    readonly property real visualX: Math.max(layoutBounds.x,
        Math.min(layoutBounds.x + layoutBounds.width - winW, anchorX - winW * horizontalAnchor + dodgeX))
    readonly property real visualY: Math.max(layoutBounds.y,
        Math.min(layoutBounds.y + layoutBounds.height - winH,
                 anchorY - (targetVerticalAnchor === 0.5 ? pillHeight : winH) * verticalAnchor + dodgeY))
    readonly property real visualWidth: winW
    readonly property real visualHeight: winH
    readonly property real surfaceX: Math.max(layoutBounds.x,
        Math.min(layoutBounds.x + layoutBounds.width - surfaceWidth,
                 anchorX - surfaceWidth * horizontalAnchor + dodgeX))
    readonly property real surfaceY: Math.max(layoutBounds.y,
        Math.min(layoutBounds.y + layoutBounds.height - surfaceHeight,
                 anchorY - (targetVerticalAnchor === 0.5 ? compactBackingHeight : surfaceHeight) * verticalAnchor + dodgeY))

    Behavior on anchorX { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }
    Behavior on anchorY { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }
    Behavior on horizontalAnchor { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }
    Behavior on verticalAnchor { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }
    Behavior on dodgeX { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }
    Behavior on dodgeY { enabled: lyricsWin.geometryReady && lyricsWin.visible; Anim { duration: 220 } }

    screen: targetScreen
    visible: geometryReady && shouldShow
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    function validPosition(value) {
        return ["top_left", "top_center", "top_right", "center_left", "center_right",
                "bottom_left", "bottom_center", "bottom_right"].indexOf(value) >= 0 ? value : "top_left"
    }

    function syncPosition() {
        if (!geometryReady || !targetScreen) return
        const m = WinSurface.monitorMetrics(lyricsWin, screenName, taskbarHidden)
        if (m.width !== screenMetrics.width || m.height !== screenMetrics.height
            || m.workX !== screenMetrics.workX || m.workY !== screenMetrics.workY
            || m.workWidth !== screenMetrics.workWidth || m.workHeight !== screenMetrics.workHeight) screenMetrics = m
        placeWindow()
    }

    function placeWindow() {
        if (!geometryReady || !targetScreen) return
        WinSurface.placeFlushOnScreen(lyricsWin, screenName, Math.round(surfaceX), Math.round(surfaceY), surfaceWidth, surfaceHeight)
        updateInputMask()
    }

    function updateBackingSize() {
        if (!geometryReady) return
        // Keep the backing through lyric gaps so a stale compact frame cannot flash on re-show.
        const retain = visible || (visibleBySetting && Core.mediaPlaying && Core.lyricsHasLyrics)
        compactBackingWidth = retain ? Math.max(compactBackingWidth, compactWidth) : compactWidth
        compactBackingHeight = retain ? Math.max(compactBackingHeight, pillHeight) : pillHeight
        // Opening the tab must never move or resize the pill's native backing mid-frame.
        backingWidth = retain ? Math.max(panelWidth, compactBackingWidth) : compactWidth
        backingHeight = retain ? maxPanelHeight + panelGap + compactBackingHeight : pillHeight
    }

    function updateInputMask() {
        if (!geometryReady || !visible) return
        // Hold the layout envelope, not the per-frame scale, to avoid repeated SetWindowRgn calls.
        WinSurface.setSurfaceMask(lyricsWin,
            pillRect.parent.mapToItem(lyricsWin.contentItem, 0, pillRect.y, winW, pillHeight),
            panelPresented
                ? lyricsPanel.parent.mapToItem(lyricsWin.contentItem,
                    lyricsPanel.x, lyricsPanel.y, lyricsPanel.width, lyricsPanel.height)
                : Qt.rect(0, 0, 0, 0))
    }

    function applyLayerMode() {
        if (geometryReady) WinSurface.setLyricsLayerMode(lyricsWin, layerMode, expanded)
    }

    function applyClickThrough() {
        if (geometryReady) WinSurface.setLyricsClickThrough(lyricsWin, clickThrough)
    }

    onLayerModeChanged: applyLayerMode()
    onClickThroughChanged: applyClickThrough()
    onPositionChanged: Qt.callLater(syncPosition)
    onOffsetXChanged: Qt.callLater(syncPosition)
    onOffsetYChanged: Qt.callLater(syncPosition)
    onAvoidDrawersChanged: Qt.callLater(syncPosition)
    onSurfaceInsetsChanged: Qt.callLater(syncPosition)
    onTaskbarHiddenChanged: Qt.callLater(syncPosition)
    onTargetScreenChanged: Qt.callLater(syncPosition)
    onScreenNameChanged: {
        if (geometryReady) WinSurface.registerShellLayer(lyricsWin, screenName, "lyrics")
        Qt.callLater(syncPosition)
    }
    onSurfaceXChanged: Qt.callLater(placeWindow)
    onSurfaceYChanged: Qt.callLater(placeWindow)
    onSurfaceWidthChanged: Qt.callLater(placeWindow)
    onSurfaceHeightChanged: Qt.callLater(placeWindow)
    onVisualXChanged: Qt.callLater(updateInputMask)
    onVisualYChanged: Qt.callLater(updateInputMask)
    onWinWChanged: Qt.callLater(updateInputMask)
    onWinHChanged: Qt.callLater(updateInputMask)
    onPillHeightChanged: Qt.callLater(updateBackingSize)
    onPanelWidthChanged: updateBackingSize()

    function positionPanel() {
        if (!expanded || !panelContent.item) return
        panelContent.item.list.positionActiveLine()
        panelContent.item.sources.revealSelection()
    }

    onExpandedChanged: {
        if (expanded) {
            recomputeSmoothProgress()
        } else {
            justOpened = false
            openGuardTimer.stop()
        }
        applyLayerMode()
        syncPosition()
        panelAnimation.stop()
        if (geometryReady && visible && panelReveal !== Number(expanded)) {
            panelAnimation.from = panelReveal
            panelAnimation.to = Number(expanded)
            panelAnimation.start()
        }
    }

    function toggleExpanded() {
        if (!expanded) {
            justOpened = true
            openGuardTimer.restart()
        }
        expanded = !expanded
        if (expanded && layerMode !== "desktop")
            WinSurface.focusShellWindow(lyricsWin)
    }

    onActiveChanged: {
        if (!active && expanded && !justOpened && layerMode !== "desktop") {
            expanded = false
        }
    }

    onVisibleChanged: {
        updateBackingSize()
        if (visible) {
            displayedLine = (Core.lyricsHasLyrics ? Core.lyricsCurrentLine : Core.lyricsStatusNote) || ""
            syncMediaPosMs = Core.mediaPositionMs
            syncClockMs = Date.now()
            recomputeSmoothProgress()
            syncPosition()
            applyLayerMode()
        } else {
            panelAnimation.stop()
            panelReveal = 0
            expanded = false
            winShrinkTimer.stop()
            compactHoldWidth = compactWidth
            lineTransAnim.stop()
            transitionProg = 1.0
            outgoingLine = ""
            placeWindow()
            applyLayerMode()
            WinSurface.releaseWindowResources(lyricsWin)
        }
    }

    Timer {
        id: openGuardTimer
        interval: 260
        onTriggered: lyricsWin.justOpened = false
    }

    Timer {
        id: winShrinkTimer
        interval: 280
        repeat: false
        onTriggered: lyricsWin.compactHoldWidth = lyricsWin.compactWidth
    }

    NumberAnimation {
        id: panelAnimation
        target: lyricsWin
        property: "panelReveal"
        duration: Math.round(260 * Math.abs(to - from))
        easing.type: Easing.InOutCubic
    }

    // 50ms smooth karaoke sweep timer (only active while Full Lyrics Tab is open & playing!)
    Timer {
        id: karaokeTimer
        interval: 50
        repeat: true
        running: lyricsWin.visible && lyricsWin.expanded && lyricsWin.karaokeOn && Core.mediaPlaying
                 && Core.lyricsActiveIndex >= 0 && lyricsWin.displayedLine.length > 0
                 && (!Core.gamingModeActive || lyricsWin.layerMode === "always_on_top")
        onTriggered: lyricsWin.recomputeSmoothProgress()
    }

    NumberAnimation {
        id: lineTransAnim
        target: lyricsWin
        property: "transitionProg"
        from: 0.0
        to: 1.0
        duration: lyricsWin.animDuration
        easing.type: Easing.OutCubic
        onFinished: lyricsWin.outgoingLine = ""
    }

    Connections {
        target: Core
        function onMediaChanged() {
            lyricsWin.updateBackingSize()
            lyricsWin.syncMediaPosMs = Core.mediaPositionMs
            lyricsWin.syncClockMs = Date.now()
            lyricsWin.recomputeSmoothProgress()
        }

        function onLyricsProgressChanged() {
            lyricsWin.recomputeSmoothProgress()
            lyricsWin.updateDisplayedLyrics()
        }

        function onLyricsContentChanged() {
            lyricsWin.updateDisplayedLyrics()
        }
        function onLayoutConfigChanged() {
            lyricsWin.syncPosition()
        }
    }

    Connections {
        target: lyricsWin.targetScreen
        ignoreUnknownSignals: true
        function onGeometryChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onAvailableGeometryChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onDevicePixelRatioChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onWidthChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onHeightChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onVirtualXChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onVirtualYChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onDesktopAvailableWidthChanged() { Qt.callLater(lyricsWin.syncPosition) }
        function onDesktopAvailableHeightChanged() { Qt.callLater(lyricsWin.syncPosition) }
    }

    Component.onCompleted: {
        displayedLine = (Core.lyricsHasLyrics ? Core.lyricsCurrentLine : Core.lyricsStatusNote) || ""
        syncMediaPosMs = Core.mediaPositionMs
        syncClockMs = Date.now()
        WinSurface.configureShellWindow(lyricsWin, false, false)
        WinSurface.registerShellLayer(lyricsWin, screenName, "lyrics")
        geometryReady = true
        updateBackingSize()
        syncPosition()
        applyLayerMode()
        applyClickThrough()
    }

    Item {
        x: lyricsWin.visualX - lyricsWin.surfaceX
        y: lyricsWin.visualY - lyricsWin.surfaceY
        width: lyricsWin.winW
        height: lyricsWin.winH
        clip: true

        // =================================================================
        // 1. COMPACT LYRICS PILL (Configurable Font Size + Scroll/Fade/Slide!)
        // =================================================================
        StyledRect {
            id: pillRect
            objectName: "lyricsPill"
            x: (lyricsWin.winW - width) * lyricsWin.horizontalAnchor
            y: lyricsWin.panelPresented && lyricsWin.panelAbove ? lyricsWin.panelHeight + lyricsWin.panelGap : 0
            property real animatedCompactWidth: lyricsWin.compactWidth
            width: Math.min(lyricsWin.layoutBounds.width, animatedCompactWidth
                            + Math.max(0, lyricsWin.panelWidth - animatedCompactWidth) * lyricsWin.panelReveal)
            height: lyricsWin.pillHeight
            radius: Math.min(22, Math.round(height * 0.5))
            color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.darkMode ? 0.88 : 0.92)
            border.width: 1
            border.color: lyricsWin.expanded
                          ? Theme.accent
                          : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.44)

            Behavior on animatedCompactWidth { enabled: lyricsWin.geometryReady && lyricsWin.visible && !lyricsWin.expanded; Anim { duration: 240 } }

            Text {
                id: measureTxt
                visible: false
                text: lyricsWin.displayedLine
                textFormat: Text.PlainText
                font.family: lyricsWin.fontForText(lyricsWin.displayedLine)
                font.pixelSize: lyricsWin.pillFontSize
                font.weight: Font.DemiBold
            }

            Text {
                id: outgoingMeasureTxt
                visible: false
                text: lyricsWin.outgoingLine
                textFormat: Text.PlainText
                font.family: lyricsWin.fontForText(lyricsWin.outgoingLine)
                font.pixelSize: lyricsWin.pillFontSize
                font.weight: Font.DemiBold
            }

            Text {
                id: compactMeasureTxt
                visible: false
                width: Math.max(1, lyricsWin.compactWidth - noteIcon.width - chevron.width - 40)
                text: measureTxt.text
                font: measureTxt.font
                textFormat: Text.PlainText
                wrapMode: Text.Wrap
            }

            FluentIcon {
                id: noteIcon
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                glyph: "\uEC4F"
                size: Math.max(13, Math.round(lyricsWin.pillFontSize * 0.95))
                color: Theme.accent
            }

            Flickable {
                id: pillText
                objectName: "lyricsPillText"
                anchors.left: noteIcon.right
                anchors.leftMargin: 8
                anchors.right: chevron.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                height: Math.max(1, parent.height - 12)
                contentWidth: width
                contentHeight: incomingText.height
                interactive: contentHeight > height
                flickableDirection: Flickable.VerticalFlick
                boundsBehavior: Flickable.StopAtBounds
                clip: true
                readonly property real travel: Math.max(24, Math.min(height, contentHeight) + 4)
                Text {
                    id: outgoingText
                    width: Math.max(pillText.width, outgoingMeasureTxt.implicitWidth)
                    x: lyricsWin.animStyle === "slide" ? -lyricsWin.transitionProg * 36 : 0
                    y: Math.max(0, (pillText.height - height) * 0.5)
                       - (lyricsWin.animStyle === "scroll" ? lyricsWin.transitionProg * pillText.travel : 0)
                    opacity: Math.max(0.0, 1.0 - lyricsWin.transitionProg * 1.4)
                    visible: lyricsWin.outgoingLine.length > 0 && lyricsWin.transitionProg < 0.99
                    text: lyricsWin.outgoingLine
                    font: outgoingMeasureTxt.font
                    color: lyricsWin.resolvedActiveColor
                    textFormat: Text.PlainText
                    wrapMode: Text.NoWrap
                }

                Text {
                    id: incomingText
                    objectName: "lyricsPillIncomingText"
                    width: Math.max(1, pillText.width)
                    x: lyricsWin.animStyle === "slide" ? (1.0 - lyricsWin.transitionProg) * 36 : 0
                    y: Math.max(0, (pillText.height - height) * 0.5)
                       + (lyricsWin.animStyle === "scroll" ? (1.0 - lyricsWin.transitionProg) * pillText.travel : 0)
                    opacity: lyricsWin.animStyle === "fade" ? lyricsWin.transitionProg : 0.25 + lyricsWin.transitionProg * 0.75
                    text: lyricsWin.displayedLine
                    onTextChanged: {
                        pillText.cancelFlick()
                        pillText.contentY = 0
                    }
                    font: measureTxt.font
                    color: lyricsWin.resolvedActiveColor
                    textFormat: Text.PlainText
                    wrapMode: Text.Wrap
                }
            }

            FluentIcon {
                id: chevron
                anchors.right: parent.right
                anchors.rightMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                glyph: (lyricsWin.expanded !== lyricsWin.panelAbove) ? "\uE70E" : "\uE70D"
                size: 9
                color: Theme.textSecondary
            }

            TapHandler {
                cursorShape: Qt.PointingHandCursor
                onTapped: lyricsWin.toggleExpanded()
            }
        }

        // =================================================================
        // 2. EXPANDED FULL LYRICS KARAOKE TAB (ytm-rs / YASB Smooth Glow!)
        // =================================================================
        StyledRect {
            id: lyricsPanel
            visible: lyricsWin.panelPresented
            enabled: lyricsWin.expanded
            x: (lyricsWin.winW - width) * lyricsWin.horizontalAnchor
            y: lyricsWin.panelAbove ? 0 : lyricsWin.pillHeight + lyricsWin.panelGap
            width: lyricsWin.panelWidth
            height: lyricsWin.panelHeight
            radius: 18
            color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.darkMode ? 0.94 : 0.96)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)
            clip: true
            opacity: lyricsWin.panelReveal

            transform: Scale {
                origin.x: lyricsWin.horizontalAnchor * lyricsPanel.width
                origin.y: lyricsWin.panelAbove ? lyricsPanel.height : 0
                xScale: Math.max(0.001, lyricsWin.panelReveal)
                yScale: Math.max(0.001, lyricsWin.panelReveal)
            }

            focus: lyricsWin.expanded
            Keys.onEscapePressed: {
                lyricsWin.expanded = false
            }

            Loader {
                id: panelContent
                objectName: "lyricsPanelContent"
                anchors.fill: parent
                anchors.margins: 14
                active: lyricsWin.panelPresented
                sourceComponent: panelComponent
                onLoaded: Qt.callLater(lyricsWin.positionPanel)
            }
        }

        Component {
            id: panelComponent
            ColumnLayout {
                id: panelLayout
                property alias list: fullLyricsList
                property alias sources: sourceStrip
                spacing: 8

                // Header: Song Title + Origin Badge + Mini Media Controls
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 9

                    StyledRect {
                        Layout.preferredWidth: 40
                        Layout.preferredHeight: 40
                        radius: 10
                        color: Theme.surfaceContainerHigh

                        RoundedImage {
                            id: lyrArt
                            anchors.fill: parent
                            radius: 10
                            cacheImage: false
                            source: Core.hasMedia ? Core.mediaThumbnailUrl : ""
                        }
                        FluentIcon {
                            anchors.centerIn: parent
                            visible: lyrArt.status !== Image.Ready
                            glyph: "\uEC4F"
                            size: 16
                            color: Theme.accent
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 1
                        Text {
                            Layout.fillWidth: true
                            text: Core.mediaTitle || "Now Playing"
                            textFormat: Text.PlainText
                            font.pixelSize: 13
                            font.bold: true
                            color: Theme.textPrimary
                            elide: Text.ElideRight
                        }
                        Text {
                            Layout.fillWidth: true
                            text: (Core.mediaArtist || "")
                                  + (Core.lyricsSource.length > 0 ? (" \u2022 " + Core.lyricsSource) : "")
                                  + (lyricsWin.originLabel().length > 0 ? (" [" + lyricsWin.originLabel() + "]") : "")
                            textFormat: Text.PlainText
                            font.pixelSize: 10
                            color: Theme.accent
                            elide: Text.ElideRight
                        }
                    }

                    Row {
                        spacing: 4
                        StyledRect {
                            width: 26; height: 26; radius: 8; color: Theme.surfaceContainerHigh
                            MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 12; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                        }
                        StyledRect {
                            width: 30; height: 26; radius: 8; color: Theme.accent
                            MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 13; color: Theme.textOnAccent }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                        }
                        StyledRect {
                            width: 26; height: 26; radius: 8; color: Theme.surfaceContainerHigh
                            MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 12; color: Theme.textPrimary }
                            MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                        }
                    }
                }

                // Multi-Source Switcher + Refresh + Manual .lrc Quick Actions
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 5

                    Flickable {
                        id: sourceStrip
                        Layout.fillWidth: true
                        Layout.minimumWidth: 0
                        Layout.preferredHeight: 24
                        contentWidth: sourceRow.width
                        contentHeight: height
                        flickableDirection: Flickable.HorizontalFlick
                        boundsBehavior: Flickable.StopAtBounds
                        interactive: contentWidth > width
                        clip: true
                        readonly property string selectedId: Core.lyricsSourceId

                        function revealSelection() {
                            if (!lyricsWin.expanded || moving || width <= 0) return
                            sourceRow.forceLayout()
                            for (let i = 0; i < sourceButtons.count; ++i) {
                                const button = sourceButtons.itemAt(i)
                                if (!button || !button.active) continue
                                if (button.x < contentX || button.width > width)
                                    contentX = button.x
                                else if (button.x + button.width > contentX + width)
                                    contentX = button.x + button.width - width
                                break
                            }
                        }
                        onSelectedIdChanged: Qt.callLater(revealSelection)
                        onWidthChanged: Qt.callLater(revealSelection)

                        WheelHandler {
                            target: null
                            enabled: sourceStrip.interactive
                            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                            onWheel: function(event) {
                                const pixels = event.pixelDelta
                                const angle = event.angleDelta
                                const delta = pixels.y || pixels.x || (angle.y || angle.x) * 0.6
                                sourceStrip.cancelFlick()
                                sourceStrip.contentX = Math.max(0, Math.min(sourceStrip.contentWidth - sourceStrip.width,
                                                                            sourceStrip.contentX - delta))
                            }
                        }

                        // Providers arrive incrementally. Measure all buttons for exact scroll bounds.
                        Row {
                            id: sourceRow
                            spacing: 5
                            Repeater {
                                id: sourceButtons
                                model: Core.lyricsAvailableSources
                                onModelChanged: Qt.callLater(sourceStrip.revealSelection)
                                delegate: StyledRect {
                                    id: sourceButton
                                    required property var modelData
                                    height: 22
                                    width: srcTxt.implicitWidth + 14
                                    radius: 7
                                    readonly property bool active: modelData.id === sourceStrip.selectedId
                                    color: active ? Theme.accent
                                                  : (srcMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
                                    Text {
                                        id: srcTxt
                                        anchors.centerIn: parent
                                        text: sourceButton.modelData.label
                                        textFormat: Text.PlainText
                                        font.pixelSize: 10
                                        font.bold: sourceButton.active
                                        color: sourceButton.active ? Theme.textOnAccent : Theme.textSecondary
                                    }
                                    MouseArea {
                                        id: srcMa
                                        anchors.fill: parent
                                        hoverEnabled: true
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: Core.selectLyricsSource(sourceButton.modelData.id)
                                    }
                                }
                            }
                        }

                        Rectangle {
                            parent: sourceStrip
                            visible: sourceStrip.interactive
                            anchors.bottom: parent.bottom
                            x: sourceStrip.visibleArea.xPosition * sourceStrip.width
                            width: sourceStrip.visibleArea.widthRatio * sourceStrip.width
                            height: 2
                            radius: 1
                            color: Theme.textSecondary
                            opacity: 0.6
                        }
                    }

                    // Refresh Current Song Lyrics
                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 7
                        color: lyrRefMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE72C"; size: 11; color: lyrRefMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                        MouseArea { id: lyrRefMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.refreshLyrics() }
                    }

                    // Open Manual `.lrc` Folder
                    StyledRect {
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 7
                        color: lyrManMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE8B7"; size: 11; color: lyrManMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary }
                        MouseArea { id: lyrManMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.openManualLyricsDir() }
                    }

                    // Delete Manual `.lrc`
                    StyledRect {
                        visible: Core.lyricsHasManualFile
                        Layout.preferredWidth: 24; Layout.preferredHeight: 24; radius: 7
                        color: lyrDelMa.containsMouse ? Theme.error : Theme.surfaceContainerHigh
                        FluentIcon { anchors.centerIn: parent; glyph: "\uE74D"; size: 11; color: lyrDelMa.containsMouse ? Theme.background : Theme.error }
                        MouseArea { id: lyrDelMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.deleteManualLyrics() }
                    }
                }

                // Status warning banner
                StyledRect {
                    visible: Core.lyricsStatusNote && Core.lyricsStatusNote.length > 0
                    Layout.fillWidth: true
                    Layout.preferredHeight: 28
                    radius: 8
                    color: Qt.rgba(Theme.warning.r, Theme.warning.g, Theme.warning.b, 0.18)
                    Text {
                        anchors.centerIn: parent
                        text: Core.lyricsStatusNote
                        textFormat: Text.PlainText
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.warning
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 1
                    color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30)
                }

                // Full Scrollable Karaoke Lyrics ListView (YouTube Music / ytm-rs smooth pacing!)
                ListView {
                    id: fullLyricsList
                    objectName: "fullLyricsList"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    spacing: lyricsWin.lineSpacingVal
                    model: Core.lyricsLines
                    highlightRangeMode: ListView.ApplyRange
                    preferredHighlightBegin: height * 0.34
                    preferredHighlightEnd: height * 0.56
                    highlightMoveDuration: Math.max(320, Math.min(780, lyricsWin.animDuration + 240))
                    highlightMoveVelocity: -1

                    function positionActiveLine() {
                        const active = Core.lyricsActiveIndex
                        if (!lyricsWin.expanded || active < 0 || active >= count) return
                        // The hidden list has no viewport on first open. Settle it before seeking.
                        panelLayout.ensurePolished()
                        currentIndex = active
                        forceLayout()
                        positionViewAtIndex(active, ListView.Center)
                    }

                    delegate: Item {
                        required property var modelData
                        required property int index
                        readonly property bool isCurrent: index === Core.lyricsActiveIndex
                        readonly property bool isPast: index < Core.lyricsActiveIndex
                        readonly property string lineFont: lyricsWin.fontForText(modelData.text)

                        width: ListView.view.width
                        height: Math.max(28, baseLyricTxt.implicitHeight + (isCurrent ? 12 : 4))

                        Rectangle {
                            visible: isCurrent && modelData.text.length > 0
                            anchors.fill: parent
                            anchors.leftMargin: -4
                            anchors.rightMargin: -4
                            radius: 10
                            color: Qt.rgba(lyricsWin.resolvedKaraokeColor.r, lyricsWin.resolvedKaraokeColor.g, lyricsWin.resolvedKaraokeColor.b, 0.13)
                        }

                        KaraokeText {
                            id: baseLyricTxt
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.leftMargin: 8
                            anchors.rightMargin: 8
                            text: modelData.text
                            karaoke: isCurrent && text.length > 0 && lyricsWin.karaokeOn
                            timing: karaoke ? lyricsWin.karaokeState(modelData, lyricsWin.playbackPositionMs)
                                            : ({ completed: 0, leadStart: 0, leadEnd: 0, glow: 0, timed: false })
                            accent: lyricsWin.resolvedKaraokeColor
                            horizontalAlignment: lyricsWin.hAlign()
                            font.family: parent.lineFont
                            font.pixelSize: isCurrent ? lyricsWin.activeFontSize : lyricsWin.normalFontSize
                            font.bold: isCurrent
                            color: isCurrent
                                   ? lyricsWin.resolvedActiveColor
                                   : (isPast
                                      ? Qt.rgba(lyricsWin.resolvedNormalColor.r, lyricsWin.resolvedNormalColor.g, lyricsWin.resolvedNormalColor.b, lyricsWin.textAlpha * 0.50)
                                      : Qt.rgba(lyricsWin.resolvedNormalColor.r, lyricsWin.resolvedNormalColor.g, lyricsWin.resolvedNormalColor.b, lyricsWin.textAlpha))
                        }
                    }
                }
            }
        }
    }
}
