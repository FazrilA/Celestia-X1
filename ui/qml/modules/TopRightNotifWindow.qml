import QtQuick
import QtQuick.Layouts
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// The popup owns its fill; the frame shader supplies only the remaining liquid connection.
Window {
    id: notifWin

    required property var targetScreen
    property var avoidRects: []
    property var targetRects: avoidRects
    property bool geometryReady: false
    property vector4d surfaceRadii: Qt.vector4d(20, 20, 20, 20)
    property var screenMetrics: ({ width: targetScreen ? targetScreen.width : 1920,
                                    height: targetScreen ? targetScreen.height : 1080 })
    readonly property string screenName: targetScreen ? targetScreen.name : ""
    readonly property var presentation: Core.presentationConfig || ({})
    readonly property string position: validPosition(presentation.notification_position)
    readonly property bool floating: presentation.notification_style === "floating"
    readonly property int popupGap: floating ? 12 : 0
    readonly property string animationStyle: {
        const style = presentation.notification_animation
        return ["morph", "slide", "fade", "scale", "bounce"].indexOf(style) >= 0 ? style : "morph"
    }
    readonly property bool avoidDrawers: presentation.notification_avoid_drawers === undefined
                                         ? true : !!presentation.notification_avoid_drawers
    readonly property bool taskbarHidden: !!Core.taskbarHidden
    readonly property string barEdge: Core.barPosition || "left"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property string frameStyle: Core.frameStyle || "full"
    readonly property string drawerEdge: SurfaceLayout.drawerEdge(barEdge, Core.drawerEdge || "auto")
    readonly property var surfaceInsets: SurfaceLayout.insets(barEdge, barSize, frameStyle,
                                                            Core.borderEnabled, Core.borderThickness, drawerEdge)
    readonly property var layoutInsets: {
        const m = screenMetrics
        const wx = m.workX === undefined ? 0 : m.workX
        const wy = m.workY === undefined ? 0 : m.workY
        const ww = m.workWidth === undefined ? m.width : m.workWidth
        const wh = m.workHeight === undefined ? m.height : m.workHeight
        // rcWork can already include Celestia's AppBar reservation.
        return { left: popupGap + Math.ceil(Math.max(surfaceInsets.left, wx)),
            top: popupGap + Math.ceil(Math.max(surfaceInsets.top, wy)),
            right: popupGap + Math.ceil(Math.max(surfaceInsets.right, m.width - wx - ww)),
            bottom: popupGap + Math.ceil(Math.max(surfaceInsets.bottom, m.height - wy - wh)) }
    }
    readonly property var layoutBounds: ({ x: layoutInsets.left, y: layoutInsets.top,
        width: Math.max(1, screenMetrics.width - layoutInsets.left - layoutInsets.right),
        height: Math.max(1, screenMetrics.height - layoutInsets.top - layoutInsets.bottom) })

    property bool expanded: false
    property var currentNotif: null
    property var pendingQueue: []
    property var knownIds: ({})
    property bool seeded: false

    readonly property bool hasHeroImage: !!(currentNotif && currentNotif.image_path && currentNotif.image_path.length > 0)
    readonly property url appIconUrl: {
        const id = currentNotif && !currentNotif.is_test ? currentNotif.aumid : ""
        return id && /^[\w.!{}-]+$/.test(id)
            ? "image://appicon/" + encodeURIComponent("shell:AppsFolder\\" + id) : ""
    }
    readonly property url artworkUrl: {
        if (!currentNotif) return ""
        if (currentNotif.logo_path) return WinSurface.toFileUrl(currentNotif.logo_path)
        if (hasHeroImage || currentNotif.is_test || !Core.hasMedia) return appIconUrl
        const title = (Core.mediaTitle || "").trim().toLowerCase()
        const app = (Core.mediaApp || "").trim().toLowerCase()
        return title && app && app === (currentNotif.app || "").trim().toLowerCase()
            && [currentNotif.title, ...(currentNotif.body || "").split("\n")]
                .some(text => (text || "").trim().toLowerCase() === title)
            ? (Core.mediaThumbnailUrl || appIconUrl) : appIconUrl
    }
    readonly property bool hasQuickReply: !!(currentNotif && !currentNotif.is_test && currentNotif.reply_input_id && currentNotif.reply_input_id.length > 0)
    readonly property var notifActions: (currentNotif && !currentNotif.is_test && currentNotif.actions) ? currentNotif.actions : []
    readonly property int cardWidth: Math.max(1, Math.min(356, Math.floor(layoutBounds.width)))
    readonly property int targetWidth: cardWidth
    readonly property int cardHeight: {
        const h = currentNotif ? Math.max(92, Math.ceil(contentCol.implicitHeight) + 26) : 96
        return Math.max(1, Math.min(Math.floor(layoutBounds.height), h))
    }

    readonly property bool wantsVisible: expanded && !!currentNotif && !Core.fullscreenActive
    readonly property var targetAnchor: SurfaceLayout.anchor(position, cardWidth, cardHeight,
        screenMetrics.width, screenMetrics.height, layoutInsets, 0)
    readonly property var anchorPoint: SurfaceLayout.anchor(position, 0, 0,
        screenMetrics.width, screenMetrics.height, layoutInsets, 0)
    readonly property var obstacles: avoidDrawers ? SurfaceLayout.pixelObstacles(avoidRects || []) : []
    // Choose the axis from the fully opened panels, not each intermediate size.
    readonly property var avoidedPosition: avoidDrawers && targetRects.length
        ? SurfaceLayout.avoid({ x: targetAnchor.x, y: targetAnchor.y, width: cardWidth, height: cardHeight },
                              SurfaceLayout.pixelObstacles(targetRects), layoutBounds, popupGap)
        : targetAnchor
    property real anchorX: anchorPoint.x
    property real anchorY: anchorPoint.y
    property real horizontalAnchor: position.endsWith("_left") ? 0 : (position.endsWith("_right") ? 1 : 0.5)
    property real verticalAnchor: position.startsWith("top_") ? 0 : (position.startsWith("bottom_") ? 1 : 0.5)
    property real dodgeX: avoidedPosition.x - targetAnchor.x
    property real dodgeY: avoidedPosition.y - targetAnchor.y
    property real reveal: wantsVisible ? 1 : 0
    readonly property real revealProgress: Math.max(0, Math.min(1, reveal))
    readonly property real shapeScale: animationStyle === "morph" ? revealProgress
        : (animationStyle === "scale" ? 0.82 + 0.18 * revealProgress
        : (animationStyle === "bounce" ? 0.88 + 0.12 * revealProgress : 1))
    readonly property real travelDistance: (animationStyle === "slide" ? 36 : (animationStyle === "bounce" ? 20 : 0))
                                             * (1 - revealProgress)
    readonly property real visualWidth: Core.fullscreenActive || revealProgress <= 0 ? 0 : Math.round(cardWidth * shapeScale)
    readonly property real visualHeight: Core.fullscreenActive || revealProgress <= 0 ? 0 : Math.round(cardHeight * shapeScale)
    readonly property real animatedX: Math.round(Math.max(layoutBounds.x,
        Math.min(layoutBounds.x + layoutBounds.width - visualWidth,
                 anchorX - visualWidth * horizontalAnchor + dodgeX
                 + (position === "center_left" ? travelDistance : (position === "center_right" ? -travelDistance : 0)))))
    readonly property real animatedY: Math.round(Math.max(layoutBounds.y,
        Math.min(layoutBounds.y + layoutBounds.height - visualHeight,
                 anchorY - visualHeight * verticalAnchor + dodgeY
                 + (position.startsWith("top_") ? travelDistance : (position.startsWith("bottom_") ? -travelDistance : 0)))))
    // A newly opening drawer can outrun the dodge animation. Project each
    // intermediate rectangle onto free space, keeping the return animation.
    readonly property var visualPosition: obstacles.length && visualWidth > 0 && visualHeight > 0
        ? SurfaceLayout.avoid({ x: animatedX, y: animatedY, width: visualWidth, height: visualHeight },
                              obstacles, layoutBounds, popupGap)
        : ({x: animatedX, y: animatedY})
    readonly property real visualX: visualPosition.x
    readonly property real visualY: visualPosition.y
    readonly property bool obstructed: !!visualPosition.blocked || !!avoidedPosition.blocked
    readonly property real surfaceOpacity: Core.fullscreenActive || obstructed ? 0 : revealProgress
    readonly property int windowLocalX: Math.round(Math.max(layoutBounds.x,
        Math.min(layoutBounds.x + layoutBounds.width - cardWidth, visualX)))
    readonly property int windowLocalY: Math.round(Math.max(layoutBounds.y,
        Math.min(layoutBounds.y + layoutBounds.height - cardHeight, visualY)))

    Behavior on anchorX { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 240 } }
    Behavior on anchorY { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 240 } }
    Behavior on horizontalAnchor { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 240 } }
    Behavior on verticalAnchor { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 240 } }
    Behavior on dodgeX { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 220 } }
    Behavior on dodgeY { enabled: notifWin.geometryReady && notifWin.visible; Anim { duration: 220 } }
    Behavior on reveal {
        enabled: notifWin.geometryReady
        NumberAnimation {
            duration: notifWin.wantsVisible ? (notifWin.animationStyle === "bounce" ? 420 : 280) : 180
            easing.type: notifWin.wantsVisible
                ? (notifWin.animationStyle === "bounce" ? Easing.OutBounce : Easing.OutExpo) : Easing.InCubic
        }
    }

    screen: targetScreen
    visible: (wantsVisible || revealProgress > 0) && !Core.fullscreenActive && !obstructed
    onClosing: event => {
        event.accepted = false
        closeCurrentPopup()
    }

    // A small work area may not fit both surfaces. Retain the notification and
    // give it a full reading interval when the obstruction clears.
    onObstructedChanged: {
        if (obstructed) autoHideTimer.stop()
        else if (wantsVisible && !hoverArea.containsMouse && !popupReplyInput.activeFocus) autoHideTimer.restart()
    }
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    onVisibleChanged: {
        if (visible) {
            notifGpuReleaseTimer.stop()
            syncPosition()
            WinSurface.enforceZOrder()
        } else {
            popupReplyInput.focus = false
            if (Core.lowMemoryRenderLoop) notifGpuReleaseTimer.restart()
        }
    }

    onActiveChanged: {
        if (!active && popupReplyInput.focus) {
            popupReplyInput.focus = false
            if (geometryReady) WinSurface.configureShellWindow(notifWin, true, false)
        }
    }

    Timer {
        id: notifGpuReleaseTimer
        interval: 2500
        repeat: false
        onTriggered: {
            if (Core.lowMemoryRenderLoop && !notifWin.visible && !notifWin.expanded) {
                WinSurface.releaseWindowResources(notifWin)
            }
        }
    }

    // Keep the content HWND aligned with the shared backdrop before each presentation.
    x: (targetScreen ? targetScreen.virtualX : 0) + windowLocalX
    y: (targetScreen ? targetScreen.virtualY : 0) + windowLocalY
    width: cardWidth
    height: cardHeight

    function validPosition(value) {
        return ["top_left", "top_center", "top_right", "center_left", "center_right",
                "bottom_left", "bottom_center", "bottom_right"].indexOf(value) >= 0 ? value : "top_right"
    }

    function syncPosition() {
        if (!geometryReady || !targetScreen) return
        const m = WinSurface.monitorMetrics(notifWin, screenName, taskbarHidden)
        if (m.width !== screenMetrics.width || m.height !== screenMetrics.height
            || m.workX !== screenMetrics.workX || m.workY !== screenMetrics.workY
            || m.workWidth !== screenMetrics.workWidth || m.workHeight !== screenMetrics.workHeight) screenMetrics = m
        placeWindow()
    }

    function placeWindow() {
        if (!geometryReady || !targetScreen) return
        WinSurface.placeFlushOnScreen(notifWin, screenName, windowLocalX, windowLocalY, cardWidth, cardHeight)
    }

    onPositionChanged: Qt.callLater(syncPosition)
    onAvoidDrawersChanged: Qt.callLater(syncPosition)
    onSurfaceInsetsChanged: Qt.callLater(syncPosition)
    onTaskbarHiddenChanged: Qt.callLater(syncPosition)
    onTargetScreenChanged: Qt.callLater(syncPosition)
    onScreenNameChanged: {
        if (geometryReady) WinSurface.registerShellLayer(notifWin, screenName, "notif_popup")
        Qt.callLater(syncPosition)
    }
    onVisualXChanged: Qt.callLater(placeWindow)
    onVisualYChanged: Qt.callLater(placeWindow)
    onCardWidthChanged: Qt.callLater(placeWindow)
    onCardHeightChanged: Qt.callLater(placeWindow)
    onExpandedChanged: {
        if (expanded) syncPosition()
        else {
            popupReplyInput.focus = false
            if (geometryReady) WinSurface.configureShellWindow(notifWin, true, false)
        }
    }

    // The gap and the exit animation can finish in either order under load.
    onRevealProgressChanged: {
        if (!expanded && revealProgress === 0 && pendingQueue.length)
            Qt.callLater(showNextFromQueue)
    }

    function showNextFromQueue() {
        if (expanded || nextGapTimer.running || revealProgress > 0 || !pendingQueue.length) return
        const q = pendingQueue.slice()
        const nextItem = q.shift()
        pendingQueue = q
        currentNotif = nextItem
        popupReplyInput.focus = false
        popupReplyInput.text = ""
        expanded = true
        syncPosition()
        WinSurface.enforceZOrder()
        if (!obstructed) autoHideTimer.restart()
    }

    function enqueueTestNotification() {
        enqueueLocalNotification("Test Notification", "This is a test notification.")
    }

    function enqueueLocalNotification(title, body) {
        if (Core.fullscreenActive) return
        const now = new Date()
        const hm = String(now.getHours()).padStart(2, "0") + ":" + String(now.getMinutes()).padStart(2, "0")
        const item = {
            id: "celestia-test-" + Date.now(),
            app: "Celestia-X1",
            title: title,
            body: body,
            time_hm: hm,
            logo_path: "",
            logo_circle: false,
            image_path: "",
            actions: [],
            reply_input_id: "",
            is_test: true
        }
        let q = pendingQueue.slice()
        q.push(item)
        pendingQueue = q
        showNextFromQueue()
    }

    function submitPopupReply() {
        const msg = popupReplyInput.text.trim()
        if (!currentNotif || currentNotif.is_test || msg.length === 0) return
        Core.replyNotification(
            currentNotif.id,
            currentNotif.reply_input_id || "",
            msg,
            currentNotif.reply_action_args || ""
        )
        popupReplyInput.text = ""
        closeCurrentPopup()
    }

    function closeCurrentPopup() {
        autoHideTimer.stop()
        expanded = false
        // Always finish the exit before a newly arriving, differently sized card replaces it.
        nextGapTimer.restart()
    }

    function refreshPopup(item, itemsById) {
        const next = itemsById.get(String(item.id))
        if (!next || item.is_test) return item
        if (item.aumid !== next.aumid || item.app !== next.app || item.title !== next.title
                || item.body !== next.body || item.time_hm !== next.time_hm) return next
        // A transient XML/cache miss must not erase artwork or revive stale actions.
        return Object.assign({}, next, {
            logo_path: next.logo_path || item.logo_path,
            logo_circle: next.logo_path ? next.logo_circle : item.logo_circle,
            image_path: next.image_path || item.image_path
        })
    }

    function processNotificationsList() {
        const list = Core.notifications || []
        if (!seeded) {
            // Seed existing Action Center notifications at startup so old items never spam on boot
            let map = {}
            for (let i = 0; i < list.length; ++i) {
                map[String(list[i].id)] = true
            }
            knownIds = map
            if (list.length > 0) {
                seeded = true
            }
            return
        }

        let newOnes = []
        let updatedMap = Object.assign({}, knownIds)
        const itemsById = new Map()
        for (let i = 0; i < list.length; ++i) {
            const item = list[i]
            const key = String(item.id)
            itemsById.set(key, item)
            if (!updatedMap[key]) {
                updatedMap[key] = true
                newOnes.push(item)
            }
        }
        knownIds = updatedMap
        if (expanded && currentNotif && !currentNotif.is_test) {
            currentNotif = refreshPopup(currentNotif, itemsById)
        }
        if (pendingQueue.length > 0) {
            pendingQueue = pendingQueue.map(item => refreshPopup(item, itemsById))
        }

        if (newOnes.length === 0) return
        if (Core.dndEnabled || Core.fullscreenActive) return

        // Core sorts newest first. Keep that order and discard older overflow.
        pendingQueue = newOnes.concat(pendingQueue).slice(0, 4)

        showNextFromQueue()
    }

    // If Action Center starts empty, mark seeded after 1.6s so the very first real notification pops out!
    Timer {
        interval: 1600
        running: true
        repeat: false
        onTriggered: {
            if (!notifWin.seeded) {
                notifWin.seeded = true
            }
        }
    }

    Timer {
        id: autoHideTimer
        interval: 6500
        repeat: false
        onTriggered: {
            if (!notifWin.obstructed && !hoverArea.containsMouse && !popupReplyInput.activeFocus) {
                notifWin.closeCurrentPopup()
            }
        }
    }

    Timer {
        id: nextGapTimer
        interval: 260
        repeat: false
        onTriggered: notifWin.showNextFromQueue()
    }

    Connections {
        target: Core
        function onTestNotificationRequested() {
            notifWin.enqueueTestNotification()
        }
        function onToastReceived(level, message) {
            if (level === "error" && notifWin.pendingQueue.length < 4)
                notifWin.enqueueLocalNotification("Celestia-X1 error", message)
        }
        function onNotificationsChanged() {
            notifWin.processNotificationsList()
        }
        function onLayoutConfigChanged() {
            notifWin.syncPosition()
        }
    }

    Connections {
        target: notifWin.targetScreen
        ignoreUnknownSignals: true
        function onGeometryChanged() { Qt.callLater(notifWin.syncPosition) }
        function onAvailableGeometryChanged() { Qt.callLater(notifWin.syncPosition) }
        function onDevicePixelRatioChanged() { Qt.callLater(notifWin.syncPosition) }
        function onWidthChanged() { Qt.callLater(notifWin.syncPosition) }
        function onHeightChanged() { Qt.callLater(notifWin.syncPosition) }
        function onVirtualXChanged() { Qt.callLater(notifWin.syncPosition) }
        function onVirtualYChanged() { Qt.callLater(notifWin.syncPosition) }
        function onDesktopAvailableWidthChanged() { Qt.callLater(notifWin.syncPosition) }
        function onDesktopAvailableHeightChanged() { Qt.callLater(notifWin.syncPosition) }
    }

    Component.onCompleted: {
        // NOACTIVATE still permits the explicit focusShellWindow call for Quick Reply.
        WinSurface.configureShellWindow(notifWin, true, false)
        WinSurface.registerShellLayer(notifWin, screenName, "notif_popup")
        geometryReady = true
        syncPosition()
        processNotificationsList()
    }

    RoundedSurface {
        id: clipBox
        textureBounds: Qt.size(notifWin.cardWidth, notifWin.cardHeight)
        x: notifWin.visualX - notifWin.windowLocalX
        y: notifWin.visualY - notifWin.windowLocalY
        width: notifWin.visualWidth
        height: notifWin.visualHeight
        color: "transparent"
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        cornerRadii: notifWin.surfaceRadii
        opacity: notifWin.surfaceOpacity
        enabled: notifWin.wantsVisible && notifWin.surfaceOpacity > 0.8

        MouseArea {
            id: hoverArea
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onEntered: autoHideTimer.stop()
            onExited: {
                if (notifWin.expanded && !notifWin.obstructed) autoHideTimer.restart()
            }
            onClicked: {
                if (notifWin.currentNotif && !notifWin.currentNotif.is_test) {
                    Core.activateNotification(notifWin.currentNotif.id)
                }
                notifWin.closeCurrentPopup()
            }
        }

        ColumnLayout {
            id: contentCol
            readonly property bool scalesContent: notifWin.animationStyle === "scale" || notifWin.animationStyle === "bounce"
            x: scalesContent ? 16 * notifWin.shapeScale
                : 16 + (clipBox.width - notifWin.cardWidth) * notifWin.horizontalAnchor
            y: scalesContent ? 12 * notifWin.shapeScale
                : 12 + (clipBox.height - notifWin.cardHeight) * notifWin.verticalAnchor
            width: Math.max(1, notifWin.cardWidth - 28)
            scale: scalesContent ? notifWin.shapeScale : 1
            transformOrigin: Item.TopLeft
            spacing: 7

            // Header Row: App Logo + App Name + Time + Queue Badge + Dismiss X
            RowLayout {
                Layout.fillWidth: true
                spacing: 8

                StyledRect {
                    Layout.preferredWidth: 32
                    Layout.preferredHeight: 32
                    radius: (notifWin.currentNotif && notifWin.currentNotif.logo_circle) ? 16 : 9
                    color: Theme.surfaceContainerHigh

                    // Recreate the avatar texture when the popup's masked layer is rebuilt.
                    Loader {
                        id: avatarLoader
                        anchors.fill: parent
                        active: notifWin.visible && notifWin.visualWidth > 0
                        sourceComponent: RoundedImage {
                            id: toastAvatar
                            objectName: "notificationArtwork"
                            radius: (notifWin.currentNotif && notifWin.currentNotif.logo_circle) ? 16 : 9
                            property url failedUrl: ""
                            property bool retried: false
                            Connections {
                                target: notifWin
                                function onArtworkUrlChanged() {
                                    toastAvatar.retried = false
                                    toastAvatar.failedUrl = ""
                                }
                            }
                            source: failedUrl.toString() === notifWin.artworkUrl.toString()
                                ? notifWin.appIconUrl : notifWin.artworkUrl
                            function useFallbackIfFailed() {
                                if (status === Image.Error && source.toString() !== notifWin.appIconUrl.toString())
                                    failedUrl = source
                            }
                            onStatusChanged: if (status === Image.Error) Qt.callLater(useFallbackIfFailed)
                            Timer {
                                interval: 800
                                running: notifWin.wantsVisible && toastAvatar.failedUrl.toString() !== "" && !toastAvatar.retried
                                onTriggered: {
                                    toastAvatar.retried = true
                                    toastAvatar.failedUrl = ""
                                }
                            }
                        }
                    }

                    FluentIcon {
                        anchors.centerIn: parent
                        visible: !avatarLoader.item || avatarLoader.item.status !== Image.Ready
                        glyph: "\uEA8F"
                        size: 14
                        color: Theme.accent
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 1

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6

                        Text {
                            Layout.fillWidth: true
                            text: (notifWin.currentNotif && notifWin.currentNotif.app)
                                  ? notifWin.currentNotif.app.toUpperCase()
                                  : "NOTIFICATION"
                            font.pixelSize: 9
                            font.bold: true
                            color: Theme.accent
                            elide: Text.ElideRight
                        }

                        Text {
                            visible: notifWin.pendingQueue.length > 0
                            text: "+" + notifWin.pendingQueue.length
                            font.pixelSize: 9
                            font.bold: true
                            color: Theme.textSecondary
                        }

                        Text {
                            text: (notifWin.currentNotif && notifWin.currentNotif.time_hm) ? notifWin.currentNotif.time_hm : ""
                            font.pixelSize: 9
                            color: Theme.textSecondary
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: (notifWin.currentNotif && notifWin.currentNotif.title) ? notifWin.currentNotif.title : ""
                        font.pixelSize: 12
                        font.bold: true
                        color: Theme.textPrimary
                        wrapMode: Text.WordWrap
                        maximumLineCount: 2
                        elide: Text.ElideRight
                    }
                }

                // Close popup button
                StyledRect {
                    Layout.preferredWidth: 24
                    Layout.preferredHeight: 24
                    Layout.alignment: Qt.AlignTop
                    radius: 7
                    color: closeToastMa.containsMouse ? Theme.error : Theme.surfaceContainerHigh

                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: "\uE711"
                        size: 9
                        color: closeToastMa.containsMouse ? Theme.background : Theme.textSecondary
                    }

                    MouseArea {
                        id: closeToastMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: notifWin.closeCurrentPopup()
                    }
                }
            }

            // Notification Body
            Text {
                visible: !!(notifWin.currentNotif && notifWin.currentNotif.body && notifWin.currentNotif.body.length > 0)
                Layout.fillWidth: true
                text: (notifWin.currentNotif && notifWin.currentNotif.body) ? notifWin.currentNotif.body : ""
                font.pixelSize: 11
                color: Theme.textSecondary
                wrapMode: Text.WordWrap
                maximumLineCount: 3
                elide: Text.ElideRight
            }

            // Rich Hero Image (e.g. Snipping Tool screenshot with crisp rounded corners!)
            StyledRect {
                visible: notifWin.hasHeroImage
                Layout.fillWidth: true
                Layout.preferredHeight: 134
                radius: 11
                color: Theme.surfaceContainer

                Loader {
                    anchors.fill: parent
                    active: notifWin.visible && notifWin.visualWidth > 0 && notifWin.hasHeroImage
                    sourceComponent: RoundedImage {
                        objectName: "notificationHero"
                        radius: 11
                        source: notifWin.hasHeroImage ? WinSurface.toFileUrl(notifWin.currentNotif.image_path) : ""
                    }
                }
            }

            // Native Inline Quick Reply Bar (Discord, Telegram, WhatsApp & community apps!)
            RowLayout {
                visible: notifWin.hasQuickReply
                Layout.fillWidth: true
                spacing: 6

                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 30
                    radius: 8
                    color: Theme.surfaceContainer
                    border.width: popupReplyInput.activeFocus ? 1.5 : 1
                    border.color: popupReplyInput.activeFocus ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                    TextInput {
                        id: popupReplyInput
                        anchors.fill: parent
                        anchors.leftMargin: 9
                        anchors.rightMargin: 9
                        verticalAlignment: TextInput.AlignVCenter
                        font.pixelSize: 11
                        color: Theme.textPrimary
                        selectionColor: Theme.accent
                        clip: true
                        onActiveFocusChanged: {
                            if (activeFocus) {
                                autoHideTimer.stop()
                            } else {
                                if (notifWin.geometryReady) WinSurface.configureShellWindow(notifWin, true, false)
                                if (notifWin.expanded && !notifWin.obstructed && !hoverArea.containsMouse) autoHideTimer.restart()
                            }
                        }
                        onAccepted: notifWin.submitPopupReply()

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: (notifWin.currentNotif && notifWin.currentNotif.reply_placeholder)
                                  ? notifWin.currentNotif.reply_placeholder
                                  : "Send Message"
                            font.pixelSize: 11
                            color: Theme.textSecondary
                            opacity: 0.65
                            visible: popupReplyInput.text.length === 0
                        }
                    }

                    MouseArea {
                        anchors.fill: parent
                        enabled: !popupReplyInput.activeFocus
                        cursorShape: Qt.IBeamCursor
                        onClicked: {
                            autoHideTimer.stop()
                            WinSurface.configureShellWindow(notifWin, false, false)
                            WinSurface.focusShellWindow(notifWin)
                            popupReplyInput.forceActiveFocus()
                        }
                    }
                }

                StyledRect {
                    Layout.preferredWidth: sendBtnTxt.implicitWidth + 18
                    Layout.preferredHeight: 30
                    radius: 8
                    readonly property bool canSend: popupReplyInput.text.trim().length > 0
                    color: canSend ? Theme.accent : Theme.surfaceContainerHigh
                    Text {
                        id: sendBtnTxt
                        anchors.centerIn: parent
                        text: (notifWin.currentNotif && notifWin.currentNotif.reply_action_label)
                              ? notifWin.currentNotif.reply_action_label
                              : "Send"
                        font.pixelSize: 11
                        font.bold: true
                        color: parent.canSend ? Theme.textOnAccent : Theme.textSecondary
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: notifWin.submitPopupReply()
                    }
                }
            }

            // Native Toast Action Buttons (e.g. Mark As Read, Reactions, Open, etc.)
            RowLayout {
                visible: notifWin.notifActions.length > 0
                Layout.fillWidth: true
                spacing: 6

                Repeater {
                    model: notifWin.notifActions
                    delegate: StyledRect {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 26
                        radius: 8
                        color: actBtnMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        Text {
                            anchors.centerIn: parent
                            width: parent.width - 10
                            horizontalAlignment: Text.AlignHCenter
                            text: modelData.label || ""
                            font.pixelSize: 10
                            font.bold: true
                            color: actBtnMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                            elide: Text.ElideRight
                        }
                        MouseArea {
                            id: actBtnMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                if (notifWin.currentNotif) {
                                    Core.actionNotification(
                                        notifWin.currentNotif.id,
                                        modelData.arguments || "",
                                        modelData.activation_type || "background"
                                    )
                                }
                                notifWin.closeCurrentPopup()
                            }
                        }
                    }
                }
            }
        }
    }
}
