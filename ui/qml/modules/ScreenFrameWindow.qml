pragma ComponentBehavior: Bound
import QtQuick
import QtQml.Models
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// Full-monitor 100% click-through GPU surface rendering Caelestia's universal 4-edge screen frame,
// Bar backdrop (Left / Right / Top / Bottom), Movable Dashboard Drawer, Bottom Launcher,
// Bar-merged OSD & Side Popout, and Top-Right Notification Popup with ZERO edge gaps.
Window {
    id: frameWin

    required property var targetScreen
    property real drawerCenter: width * 0.5
    property real drawerWidth: 0
    property real drawerHeight: 0
    property real drawerCornerRadius: 10
    property bool drawerHandleVisible: false
    property real drawerHandleInset: 0
    property bool drawerHandleCovered: false
    property bool drawerBodyVisible: false
    property real launcherWidth: 0
    property real launcherHeight: 0
    property real launcherCornerRadius: 22
    property real launcherX: 0
    property real launcherY: 0
    property string launcherEdge: "bottom"
    property real launchpadX: 0
    property real launchpadY: 0
    property real launchpadWidth: 0
    property real launchpadHeight: 0
    property real launchpadCornerRadius: 22
    property string launchpadEdge: "top"
    property real osdX: 0
    property real osdY: 0
    property string osdEdge: barEdge
    property real osdWidth: 0
    property real osdHeight: 186
    property real osdCornerRadius: 20
    property real leftPopoutCenter: 300
    property real leftPopoutWidth: 0
    property real leftPopoutHeight: 360
    property real leftPopoutCornerRadius: 20
    property real notifWidth: 0
    property real notifHeight: 0
    property real notifCornerRadius: 20
    property real notifX: 0
    property real notifY: 0
    property real notifOpacity: 1
    property var notifNeighbors: []
    readonly property var notifContact: notifNeighbors.length && notifWidth > 0 && notifHeight > 0 && notifOpacity > 0
        ? [{x: notifX, y: notifY, width: notifWidth, height: notifHeight}] : []
    readonly property vector4d notificationRadii: surfaceRadii(notifX, notifY, notifWidth, notifHeight,
                                                              notifCornerRadius, notifNeighbors)
    property var barGroupRects: []
    readonly property var presentation: Core.presentationConfig || ({})

    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))

    function groupVector(index) {
        const r = barGroupRects[index]
        if (!r || r.width <= 0 || r.height <= 0) return Qt.vector4d(0, 0, 0, 0)
        const radius = presentation.island_radius !== undefined ? presentation.island_radius : 16
        let x = r.x, y = r.y, w = r.width, h = r.height
        if (barEdge === "left" || barEdge === "right") {
            if (y <= radius) { h += y; y = 0 }
            if (height - y - h <= radius) h = height - y
        } else {
            if (x <= radius) { w += x; x = 0 }
            if (width - x - w <= radius) w = width - x
        }
        x += barEdge === "right" ? width - barSize : 0
        y += barEdge === "bottom" ? height - barSize : 0
        return Qt.vector4d(x, y, w, h)
    }
    readonly property string barEdge: Core.barPosition || "left"
    readonly property string resolvedDrawerEdge: {
        const req = Core.drawerEdge || "auto"
        if ((req === "top" || req === "bottom" || req === "left" || req === "right") && req !== barEdge) {
            return req
        }
        if (barEdge === "left") return "right"
        if (barEdge === "right") return "left"
        if (barEdge === "top") return "bottom"
        return "top"
    }
    readonly property string frameStyle: Core.frameStyle || "full"
    readonly property int edgeThickness: Core.borderEnabled ? Math.max(4, Core.borderThickness) : 0
    readonly property int cornerRadius: Math.max(12, Core.innerRadius)
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    function isOppositeEdge(a, b) {
        return (a === "left" && b === "right") || (a === "right" && b === "left")
               || (a === "top" && b === "bottom") || (a === "bottom" && b === "top")
    }

    function edgeSizeFor(side) {
        if (side === barEdge) return barSize
        if (!Core.borderEnabled || frameStyle === "left_only" || frameStyle === "bar_drawer_no_frame") return 0
        if (frameStyle === "full") return edgeThickness
        // "top_left" ("Bar + Drawer"): keep frame edge on Drawer's side ONLY when perpendicular to Bar!
        // When Drawer is on the opposite edge (e.g. Left Bar + Right Drawer), omit the connecting frame edge!
        if (!isOppositeEdge(barEdge, resolvedDrawerEdge) && side === resolvedDrawerEdge) {
            return edgeThickness
        }
        return 0
    }

    function edgeToId(e) {
        if (e === "right") return 1.0
        if (e === "top") return 2.0
        if (e === "bottom") return 3.0
        return 0.0
    }

    function surfaceRadii(x, y, w, h, radius, neighbors, contactTolerance) {
        const radii = SurfaceLayout.cornerRadii(
            {x: x, y: y, width: w, height: h},
            {left: leftEdge, top: topEdge, right: width - rightEdge, bottom: height - bottomEdge},
            radius, neighbors, contactTolerance
        )
        return Qt.vector4d(radii.topLeft, radii.topRight, radii.bottomRight, radii.bottomLeft)
    }

    function panelLimits(edge, center, w, h, radius) {
        // The frame shader already handles bar and desktop edges, including
        // the depth of its hidden extension during a reveal.
        if (!notifContact.length) return Qt.vector4d(radius, radius, radius, radius)
        const r = SurfaceLayout.edgeRect(edge, center, w, h, width, height,
            {left: leftEdge, top: topEdge, right: rightEdge, bottom: bottomEdge})
        return surfaceRadii(r.x, r.y, r.width, r.height, radius, notifContact)
    }

    readonly property int leftEdge: edgeSizeFor("left")
    readonly property int topEdge: edgeSizeFor("top")
    readonly property int rightEdge: edgeSizeFor("right")
    readonly property int bottomEdge: edgeSizeFor("bottom")
    readonly property var drawerBodyRect: SurfaceLayout.edgeRect(resolvedDrawerEdge, drawerCenter,
        drawerWidth, drawerHeight, width, height,
        {left: leftEdge, top: topEdge, right: rightEdge, bottom: bottomEdge})
    readonly property var popoutBodyRect: SurfaceLayout.edgeRect(barEdge, leftPopoutCenter,
        leftPopoutWidth, leftPopoutHeight, width, height,
        {left: leftEdge, top: topEdge, right: rightEdge, bottom: bottomEdge})
    readonly property vector4d drawerBodyRadii: surfaceRadii(drawerBodyRect.x, drawerBodyRect.y,
        drawerBodyRect.width, drawerBodyRect.height, drawerCornerRadius, notifContact, 8)
    readonly property vector4d popoutBodyRadii: surfaceRadii(popoutBodyRect.x, popoutBodyRect.y,
        popoutBodyRect.width, popoutBodyRect.height, leftPopoutCornerRadius, notifContact, 8)
    readonly property vector4d osdBodyRadii: surfaceRadii(osdX, osdY, osdWidth, osdHeight, osdCornerRadius, [])

    screen: targetScreen
    visible: !Core.fullscreenActive
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool | Qt.WindowTransparentForInput

    onTargetScreenChanged: Qt.callLater(syncGeometry)

    Connections {
        target: WinSurface
        function onTaskbarGeometryChanged() { Qt.callLater(frameWin.syncGeometry) }
    }

    function syncGeometry() {
        const m = WinSurface.monitorMetrics(frameWin, screenName, Core.taskbarHidden)
        WinSurface.placeFlushOnScreen(frameWin, screenName, 0, 0, m.width, m.height)
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(frameWin, true, true)
        WinSurface.registerShellLayer(frameWin, screenName, "frame")
        syncGeometry()
    }

    Connections {
        target: Core
        function onLayoutConfigChanged() {
            Qt.callLater(frameWin.syncGeometry)
        }
    }

    Connections {
        target: frameWin.targetScreen
        ignoreUnknownSignals: true
        function onAvailableGeometryChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onDesktopGeometryChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onDevicePixelRatioChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onGeometryChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onWidthChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onHeightChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onVirtualXChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onVirtualYChanged() { Qt.callLater(frameWin.syncGeometry) }
        function onLogicalPixelDensityChanged() { Qt.callLater(frameWin.syncGeometry) }
    }

    // Guarantee DWM receives a clean zeroed frame whenever any animated surface closes.
    onLeftPopoutWidthChanged: if (leftPopoutWidth <= 0) WinSurface.requestWindowUpdate(frameWin)
    onLeftPopoutHeightChanged: if (leftPopoutHeight <= 0) WinSurface.requestWindowUpdate(frameWin)
    onLauncherHeightChanged: if (launcherHeight <= 0) WinSurface.requestWindowUpdate(frameWin)
    onLaunchpadHeightChanged: if (launchpadHeight <= 0) WinSurface.requestWindowUpdate(frameWin)
    onDrawerHeightChanged: if (drawerHeight <= 0) WinSurface.requestWindowUpdate(frameWin)

    readonly property Item workspaceLayer: outgoing.item

    component SlideLayer: Item {
        property real progress: 0
        readonly property int dx: outgoing.horizontal ? outgoing.direction * width : 0
        readonly property int dy: outgoing.horizontal ? 0 : outgoing.direction * height
        x: Math.round(progress * dx)
        y: Math.round(progress * dy)
        opacity: Math.min(1, (1 - progress) * 25)
    }

    // Only the primary frame drives navigation and the animation clock.
    readonly property Instantiator workspaceOverlays: Instantiator {
        id: overlays
        model: Qt.application.screens.slice(1)
        delegate: Window {
            id: overlay
            required property var modelData
            required property int index
            objectName: "workspaceOverlay"
            transientParent: null
            screen: modelData
            x: modelData.virtualX
            y: modelData.virtualY
            width: modelData.width
            height: modelData.height
            flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool
                   | Qt.WindowTransparentForInput | Qt.WindowDoesNotAcceptFocus
            color: "transparent"
            visible: false
            readonly property Item workspaceLayer: secondary.item
            property bool ready: false
            property bool needsPin: true

            Component.onCompleted: {
                WinSurface.configureShellWindow(overlay, true, true)
                WinSurface.registerShellLayer(overlay, "workspace:" + index, "frame")
            }
            function prepare() {
                secondary.active = true
                if (WinSurface.prepareWorkspaceSlide(workspaceLayer, false)) show()
                else secondary.active = false
            }
            function finish() {
                if (!secondary.active) return
                hide()
                ready = false
                secondary.active = false
                WinSurface.releaseWindowResources(overlay)
            }
            onScreenChanged: if (visible) finish()
            onFrameSwapped: {
                if (!visible || ready || !outgoing.item) return
                ready = true
                outgoing.item.trySend()
            }
            Loader {
                id: secondary
                active: false
                width: overlay.width
                height: overlay.height
                sourceComponent: SlideLayer {
                    progress: outgoing.item ? outgoing.item.progress : 0
                }
            }
        }
    }

    function switchWorkspace(index, delta) {
        if ((outgoing.horizontal && !Core.taskbarHidden) || !visible
                || Core.virtualDesktopBackend !== "Win11 Native COM") {
            if (delta) Core.cycleDesktop(delta)
            else Core.switchDesktop(index)
            return
        }
        const desktops = Core.desktops
        const current = desktops.findIndex(d => d.active) + 1
        if (!current) return
        const base = outgoing.queued || outgoing.destination || current
        const next = delta ? Math.max(1, Math.min(desktops.length, base + delta)) : index
        if (next < 1 || next > desktops.length || next === base) return
        if (outgoing.active) {
            outgoing.queued = next
            return
        }
        outgoing.destination = next
        outgoing.direction = next > current ? -1 : 1
        outgoing.active = true
        if (!WinSurface.prepareWorkspaceSlide(workspaceLayer, false)) {
            outgoing.finish()
            Core.switchDesktop(next)
            return
        }
        for (let i = 0; i < overlays.count; ++i) overlays.objectAt(i).prepare()
    }

    // The desktop slides behind the stationary translucent bar and frame.
    Loader {
        id: outgoing
        active: false
        readonly property bool horizontal: frameWin.barEdge === "top" || frameWin.barEdge === "bottom"
        property int destination: 0
        property int direction: 0
        property int queued: 0
        anchors.fill: parent
        clip: active

        function finish() {
            const next = queued
            for (let i = 0; i < overlays.count; ++i) overlays.objectAt(i).finish()
            active = false
            destination = queued = 0
            if (next && frameWin.visible) Qt.callLater(frameWin.switchWorkspace, next, 0)
        }

        sourceComponent: SlideLayer {
            id: slide
            property bool sent: false
            property bool primaryReady: false
            function trySend(force = false) {
                if (sent || !outgoing.active || (!primaryReady && !force)) return
                const unpinned = []
                for (let i = 0; i < overlays.count; ++i) {
                    const other = overlays.objectAt(i)
                    if (!other.visible) continue
                    if (!other.ready) {
                        if (!force) {
                            if (!waitForScreens.running) waitForScreens.start()
                            return
                        }
                        other.finish()
                    } else if (other.needsPin) unpinned.push(other)
                }
                if (unpinned.length) {
                    // Windows may only create the desktop view once the HWND has been shown.
                    Core.pinShellWindows(WinSurface.registeredHwnds())
                    for (const other of unpinned) other.needsPin = false
                }
                sent = true
                Core.switchDesktop(outgoing.destination)
            }
            Timer {
                id: waitForScreens
                interval: 120
                onTriggered: slide.trySend(true)
            }
            Connections {
                target: frameWin
                function onFrameSwapped() { slide.primaryReady = true; slide.trySend() }
                function onVisibleChanged() { if (!frameWin.visible) outgoing.finish() }
                function onBarEdgeChanged() { outgoing.finish() }
            }
            Connections {
                target: Core
                function onStateChanged() {
                    if (!slide.sent || settle.running || move.running) return
                    const target = Core.desktops[outgoing.destination - 1]
                    if (target && target.active) {
                        timeout.stop()
                        settle.start()
                    }
                }
            }
            Timer {
                // Explorer updates the wallpaper after reporting the new active desktop.
                id: settle
                interval: 140
                onTriggered: {
                    const target = Core.desktops[outgoing.destination - 1]
                    if (!target || !target.active) { outgoing.finish(); return }
                    // Secondary overlays slide away over the live desktop, staying visible to stream capture.
                    const incoming = WinSurface.prepareWorkspaceSlide(slide, true)
                    if (incoming) {
                        incoming.x = -slide.dx
                        incoming.y = -slide.dy
                    }
                    move.start()
                }
            }
            Timer {
                id: timeout
                interval: 650
                running: true
                onTriggered: { slide.trySend(true); outgoing.finish() }
            }
            NumberAnimation on progress {
                id: move
                running: false
                to: 1
                duration: 360
                easing.type: Easing.InOutCubic
                onFinished: outgoing.finish()
            }
        }
    }

    ShaderEffect {
        id: frameShader
        anchors.fill: parent

        property color fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.surfaceOpacity)
        property color rimColor: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.28)
        property vector4d edges: Qt.vector4d(
            frameWin.leftEdge,
            frameWin.topEdge,
            frameWin.rightEdge,
            frameWin.bottomEdge
        )
        property vector4d drawerRect: Qt.vector4d(
            frameWin.drawerCenter,
            frameWin.drawerWidth,
            frameWin.drawerHeight,
            frameWin.drawerCornerRadius
        )
        property vector4d drawerCardRect: frameWin.drawerBodyVisible
            ? Qt.vector4d(frameWin.drawerBodyRect.x, frameWin.drawerBodyRect.y, frameWin.drawerWidth, frameWin.drawerHeight)
            : Qt.vector4d(0, 0, 0, 0)
        property vector4d popoutCardRect: Qt.vector4d(frameWin.popoutBodyRect.x, frameWin.popoutBodyRect.y,
            frameWin.leftPopoutWidth, frameWin.leftPopoutHeight)
        property vector4d drawerRadii: frameWin.drawerBodyRadii
        property vector4d popoutRadii: frameWin.popoutBodyRadii
        property vector4d launcherRect: Qt.vector4d(
            frameWin.launcherX,
            frameWin.launcherY,
            frameWin.launcherWidth,
            frameWin.launcherHeight
        )
        property vector4d launchpadRect: Qt.vector4d(frameWin.launchpadX, frameWin.launchpadY, frameWin.launchpadWidth, frameWin.launchpadHeight)
        property vector4d osdRect: Qt.vector4d(
            frameWin.osdX,
            frameWin.osdY,
            frameWin.osdWidth,
            frameWin.osdHeight
        )
        property vector4d osdRadii: frameWin.osdBodyRadii
        property real osdEdge: frameWin.edgeToId(frameWin.osdEdge)
        property vector4d leftPopoutRect: Qt.vector4d(
            frameWin.leftPopoutCenter,
            frameWin.leftPopoutWidth,
            frameWin.leftPopoutHeight,
            frameWin.leftPopoutCornerRadius
        )
        property vector4d notifRect: Qt.vector4d(
            frameWin.notifX,
            frameWin.notifY,
            frameWin.notifWidth,
            frameWin.notifHeight
        )
        property vector4d launcherRadii: frameWin.launcherWidth > 0 && frameWin.launcherHeight > 0
            ? frameWin.surfaceRadii(frameWin.launcherX, frameWin.launcherY, frameWin.launcherWidth, frameWin.launcherHeight,
                                    frameWin.launcherCornerRadius, frameWin.notifContact)
            : Qt.vector4d(frameWin.launcherCornerRadius, frameWin.launcherCornerRadius, frameWin.launcherCornerRadius, frameWin.launcherCornerRadius)
        property vector4d launchpadRadii: frameWin.launchpadWidth > 0 && frameWin.launchpadHeight > 0
            ? frameWin.surfaceRadii(frameWin.launchpadX, frameWin.launchpadY, frameWin.launchpadWidth, frameWin.launchpadHeight,
                                    frameWin.launchpadCornerRadius, frameWin.notifContact)
            : Qt.vector4d(frameWin.launchpadCornerRadius, frameWin.launchpadCornerRadius, frameWin.launchpadCornerRadius, frameWin.launchpadCornerRadius)
        property vector4d notifRadii: frameWin.notificationRadii
        property vector4d drawerLimits: frameWin.notifContact.length > 0 && frameWin.drawerWidth > 0 && frameWin.drawerHeight > 0
            ? frameWin.panelLimits(frameWin.resolvedDrawerEdge, frameWin.drawerCenter,
                                   frameWin.drawerWidth, frameWin.drawerHeight, frameWin.drawerCornerRadius)
            : Qt.vector4d(frameWin.drawerCornerRadius, frameWin.drawerCornerRadius, frameWin.drawerCornerRadius, frameWin.drawerCornerRadius)
        property vector4d popoutLimits: frameWin.notifContact.length > 0 && frameWin.leftPopoutWidth > 0 && frameWin.leftPopoutHeight > 0
            ? frameWin.panelLimits(frameWin.barEdge, frameWin.leftPopoutCenter,
                                   frameWin.leftPopoutWidth, frameWin.leftPopoutHeight, frameWin.leftPopoutCornerRadius)
            : Qt.vector4d(frameWin.leftPopoutCornerRadius, frameWin.leftPopoutCornerRadius, frameWin.leftPopoutCornerRadius, frameWin.leftPopoutCornerRadius)
        property real notifOpacity: frameWin.notifOpacity
        property vector4d barStyle: Qt.vector4d(frameWin.presentation.bar_style === "adaptive" && frameWin.presentation.islands ? 1 : 0,
            frameWin.presentation.rail_height || 0,
            frameWin.presentation.island_radius !== undefined ? frameWin.presentation.island_radius : 16,
            frameWin.presentation.edge_rounding && frameWin.frameStyle !== "full" ? (frameWin.presentation.edge_radius || 0) : 0)
        property vector4d group0: frameWin.groupVector(0)
        property vector4d group1: frameWin.groupVector(1)
        property vector4d group2: frameWin.groupVector(2)
        property vector4d barMeta: Qt.vector4d(
            frameWin.edgeToId(frameWin.barEdge),
            frameWin.edgeToId(frameWin.resolvedDrawerEdge),
            frameWin.edgeToId(frameWin.launchpadEdge),
            frameWin.edgeToId(frameWin.launcherEdge)
        )
        property vector2d resolution: Qt.vector2d(frameWin.width, frameWin.height)
        property real innerRadius: frameWin.cornerRadius
        property real filletK: 22.0

        Behavior on fillColor {
            ColorAnimation { duration: 220; easing.type: Easing.OutCubic }
        }
        Behavior on rimColor {
            ColorAnimation { duration: 240; easing.type: Easing.OutCubic }
        }

        fragmentShader: "qrc:/CelestiaUI/shaders/caelestia_frame.frag.qsb"
    }

    // The handle stays on the fixed frame, behind drawer content, never on its resizing HWND.
    Rectangle {
        objectName: "drawerHandle"
        z: frameWin.drawerHandleCovered ? -1 : 1
        readonly property bool side: frameWin.resolvedDrawerEdge === "left" || frameWin.resolvedDrawerEdge === "right"
        width: side ? 3 : 40
        height: side ? 40 : 3
        x: frameWin.resolvedDrawerEdge === "left" ? frameWin.drawerHandleInset
            : (frameWin.resolvedDrawerEdge === "right" ? frameWin.width - frameWin.drawerHandleInset - width
               : frameWin.drawerCenter - width * 0.5)
        y: frameWin.resolvedDrawerEdge === "top" ? frameWin.drawerHandleInset
            : (frameWin.resolvedDrawerEdge === "bottom" ? frameWin.height - frameWin.drawerHandleInset - height
               : frameWin.drawerCenter - height * 0.5)
        radius: 1.5
        color: Theme.accent
        opacity: 0.9
        visible: frameWin.drawerHandleVisible
    }
}
