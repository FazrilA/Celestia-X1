import QtQuick
import QtQuick.Layouts
import CelestiaUI
import "../components/SurfaceLayout.js" as SurfaceLayout

// Standalone or drawer Launchpad (YASB `launchpad/apps.json` + Add/Edit Shortcut Parity):
// - Imported shortcuts and groups use Celestia's own icon storage.
// - `+ Add` opens YASB-style Add/Edit Shortcut drawer (pick from installed apps OR browse `.exe`/`.lnk`/icon + Group!)
// - Right-click any tile -> Run Admin, Open Location, Edit, or Remove (64-bit ID safe!)
Window {
    id: lpWin
    property var backgroundOccluders: []

    required property var targetScreen
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    property bool open: false
    readonly property bool surfaceOpen: open || (drawerMode && reveal > 0)
    property bool justOpened: false
    property double lastClosedMs: 0
    property real anchorCoord: -1
    property bool barTriggerHovered: false
    property bool openedFromHover: false
    property bool takeoverPinned: false
    property bool componentReady: false
    property vector4d surfaceRadii: Qt.vector4d(22, 22, 22, 22)
    property string selectedGroup: "All"
    property string contextAppIdStr: ""
    property int selectedIndex: 0
    property int dragIndex: -1
    readonly property bool manualSort: currentGroupSort() === "manual"
    onFilteredAppsChanged: dragIndex = -1

    readonly property var presentation: Core.presentationConfig || ({})
    readonly property bool drawerMode: presentation.launchpad_mode === "drawer"
    readonly property string launchpadPosition: presentation.launchpad_position === "widget" ? "widget" : "dashboard"
    readonly property string barEdge: Core.barPosition || "left"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property string dashboardEdge: SurfaceLayout.drawerEdge(barEdge, Core.drawerEdge || "auto")
    readonly property string surfaceEdge: launchpadPosition === "widget" ? barEdge : dashboardEdge
    readonly property bool hoverAutoCloseEnabled: drawerMode && Core.barHoverPopout
    readonly property bool interactionHeld: editorOpen || browsingDialog || contextAppIdStr.length > 0 || dragIndex >= 0
    readonly property real screenWidth: targetScreen ? targetScreen.width : Screen.width
    readonly property real screenHeight: targetScreen ? targetScreen.height : Screen.height

    property rect panelRect: Qt.rect(0, 0, winW, winH)
    property real reveal: open ? 1 : 0
    readonly property bool verticalDrawer: drawerMode && (surfaceEdge === "left" || surfaceEdge === "right")
    readonly property real visualWidth: surfaceOpen && !Core.fullscreenActive
        ? panelRect.width * (drawerMode && !verticalDrawer ? 1 : reveal) : 0
    readonly property real visualHeight: surfaceOpen && !Core.fullscreenActive
        ? panelRect.height * (verticalDrawer ? 1 : reveal) : 0
    readonly property real visualX: panelRect.x + (!drawerMode || surfaceEdge === "left" ? 0
                                                : (surfaceEdge === "right" ? panelRect.width - visualWidth
                                                   : (panelRect.width - visualWidth) * 0.5))
    readonly property real visualY: panelRect.y + (!drawerMode || surfaceEdge === "top" ? 0
                                                : (surfaceEdge === "bottom" ? panelRect.height - visualHeight
                                                   : (panelRect.height - visualHeight) * 0.5))

    Behavior on reveal {
        enabled: lpWin.drawerMode
        NumberAnimation { duration: lpWin.open ? 210 : 170; easing.type: Easing.OutCubic }
    }

    Connections {
        target: lpWin.targetScreen
        ignoreUnknownSignals: true
        function onDevicePixelRatioChanged() { Qt.callLater(lpWin.syncPosition) }
        function onLogicalPixelDensityChanged() { Qt.callLater(lpWin.syncPosition) }
    }

    function moveSelection(delta) {
        const total = filteredApps ? filteredApps.length : 0
        if (total <= 0) {
            selectedIndex = 0
            return
        }
        const next = Math.max(0, Math.min(total - 1, selectedIndex + delta))
        selectedIndex = next
        lpGrid.positionViewAtIndex(next, GridView.Contain)
    }

    function launchSelected() {
        if (editorOpen || dragIndex >= 0) return
        const list = filteredApps || []
        if (list.length <= 0) return
        const idx = Math.max(0, Math.min(list.length - 1, selectedIndex))
        Core.launchLaunchpadApp(list[idx].path)
        closePad()
    }

    // Independent Per-Group Sort Modes: { "All": "az", "Games": "manual", ... }
    // Changing sort in "All" ONLY affects "All" and never alters any other group!
    readonly property var groupSortModes: presentation.launchpad_sort || ({})

    function currentGroupSort() {
        const m = groupSortModes[selectedGroup]
        return m === "az" || m === "za" ? m : "manual"
    }

    function cycleCurrentGroupSort() {
        const cur = currentGroupSort()
        const next = cur === "manual" ? "az" : (cur === "az" ? "za" : "manual")
        // Qt converts a null-prototype JS object to null in a QVariantMap patch.
        const copy = Object.assign({}, groupSortModes)
        if (next === "manual") delete copy[selectedGroup]
        else copy[selectedGroup] = next
        Core.updatePresentationConfig({ launchpad_sort: copy })
        selectedIndex = 0
        lpGrid.contentY = 0
    }

    function sortModeLabel(mode) {
        if (mode === "az") return "A–Z"
        if (mode === "za") return "Z–A"
        return "Manual"
    }

    function dropShortcut(target) {
        const source = dragIndex
        dragIndex = -1
        if (!manualSort || source < 0 || target < 0 || source === target
                || Math.max(source, target) >= filteredApps.length) return
        const ids = []
        const step = source < target ? 1 : -1
        for (let i = source; i !== target + step; i += step)
            ids.push(Number(filteredApps[i].id))
        Core.moveLaunchpadApp(ids)
        selectedIndex = target
    }

    function openFolder() {
        closePad()
        Core.openLaunchpadDir()
    }

    // YASB-style Add / Edit Shortcut form state
    property bool editorOpen: false
    property bool browsingDialog: false
    property real editingId: 0

    readonly property int winW: 780
    readonly property int winH: 540

    readonly property var allGroups: {
        const apps = Core.launchpadApps || []
        const seen = Object.create(null)
        seen.All = true
        let out = ["All"]
        let hasOther = false
        for (let i = 0; i < apps.length; i++) {
            const g = (apps[i].group || "").trim()
            if (g.length === 0) {
                hasOther = true
            } else if (!seen[g]) {
                seen[g] = true
                out.push(g)
            }
        }
        if (hasOther && !seen.Other) out.push("Other")
        return out
    }

    readonly property var filteredApps: {
        const apps = Core.launchpadApps || []
        const q = (lpSearchInput.text || "").trim().toLowerCase()
        let out = []
        for (let i = 0; i < apps.length; i++) {
            const a = apps[i]
            const g = (a.group || "").trim()
            const gLabel = g.length > 0 ? g : "Other"
            if (selectedGroup !== "All" && gLabel !== selectedGroup) continue
            if (q.length > 0) {
                const hay = ((a.title || "") + " " + gLabel).toLowerCase()
                if (hay.indexOf(q) === -1) continue
            }
            out.push(a)
        }
        const mode = currentGroupSort()
        if (mode !== "manual") {
            const direction = mode === "az" ? 1 : -1
            out.sort(function(a, b) {
                return direction * (a.title || "").trim().toLowerCase().localeCompare((b.title || "").trim().toLowerCase())
            })
        }
        return out
    }

    function resolveAppIcon(item) {
        if (item.icon && item.icon.length > 0) {
            return WinSurface.toFileUrl(item.icon)
        }
        if (item.path && item.path.length > 0 && item.path.toLowerCase().indexOf("explorer.exe") !== 0) {
            return "image://appicon/" + encodeURIComponent(item.path)
        }
        return ""
    }

    function openAddForm() {
        focusTimer.stop()
        editingId = 0
        edTitle.text = ""
        edPath.text = ""
        edIcon.text = ""
        edGroup.text = (selectedGroup !== "All" && selectedGroup !== "Other") ? selectedGroup : ""
        edPickSearch.text = ""
        contextAppIdStr = ""
        editorOpen = true
        openedFromHover = false
        WinSurface.configureShellWindow(lpWin, false, false)
        WinSurface.focusShellWindow(lpWin)
        Core.searchApps("")
        edTitle.forceActiveFocus()
    }

    function openEditForm(item) {
        focusTimer.stop()
        editingId = Number(item.id)
        edTitle.text = item.title || ""
        edPath.text = item.path || ""
        edIcon.text = item.icon || ""
        edGroup.text = item.group || ""
        edPickSearch.text = ""
        contextAppIdStr = ""
        editorOpen = true
        openedFromHover = false
        WinSurface.configureShellWindow(lpWin, false, false)
        WinSurface.focusShellWindow(lpWin)
        edTitle.forceActiveFocus()
    }

    function saveEditorForm() {
        const t = edTitle.text.trim()
        const p = edPath.text.trim()
        if (t.length === 0 || p.length === 0) return
        if (editingId > 0) {
            Core.updateLaunchpadApp(editingId, t, p, edIcon.text.trim(), edGroup.text.trim())
        } else {
            Core.addLaunchpadApp(t, p, edIcon.text.trim(), edGroup.text.trim())
        }
        editorOpen = false
    }

    function syncPosition() {
        const m = WinSurface.monitorMetrics(lpWin, screenName, Core.taskbarHidden)
        const ins = SurfaceLayout.insets(barEdge, barSize, Core.frameStyle || "full",
                                         Core.borderEnabled, Core.borderThickness, dashboardEdge)
        const workX = m.workX === undefined ? 0 : m.workX
        const workY = m.workY === undefined ? 0 : m.workY
        const workWidth = m.workWidth === undefined ? m.width : m.workWidth
        const workHeight = m.workHeight === undefined ? m.height : m.workHeight
        // Merge the AppBar reservation with the frame rather than counting it twice.
        ins.left = Math.max(ins.left, workX)
        ins.top = Math.max(ins.top, workY)
        ins.right = Math.max(ins.right, m.width - workX - workWidth)
        ins.bottom = Math.max(ins.bottom, m.height - workY - workHeight)
        const r = drawerMode
                ? SurfaceLayout.edgeRect(surfaceEdge, launchpadPosition === "widget" ? anchorCoord : -1,
                                         winW, winH, m.width, m.height, ins)
                : { x: Math.round((m.width - winW) * 0.5), y: Math.round((m.height - winH) * 0.5), width: winW, height: winH }
        panelRect = Qt.rect(Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height))
        lpWin.x = m.x + panelRect.x
        lpWin.y = m.y + panelRect.y
        lpWin.width = panelRect.width
        lpWin.height = panelRect.height
        WinSurface.placeFlushOnScreen(lpWin, screenName, panelRect.x, panelRect.y, panelRect.width, panelRect.height)
    }

    function updateHoverAutoClose() {
        if (!componentReady) return
        if (!hoverAutoCloseEnabled || !open || takeoverPinned || barTriggerHovered || lpHover.hovered || interactionHeld) {
            hoverAutoCloseTimer.stop()
        } else {
            hoverAutoCloseTimer.restart()
        }
    }

    onAnchorCoordChanged: if (componentReady && surfaceOpen && drawerMode) syncPosition()
    onDrawerModeChanged: {
        if (componentReady) {
            syncPosition()
            updateHoverAutoClose()
        }
    }
    onLaunchpadPositionChanged: if (componentReady && drawerMode) syncPosition()
    onSurfaceEdgeChanged: if (componentReady && drawerMode) syncPosition()
    onScreenNameChanged: if (componentReady) syncPosition()
    onScreenWidthChanged: if (componentReady) syncPosition()
    onScreenHeightChanged: if (componentReady) syncPosition()
    onBarTriggerHoveredChanged: updateHoverAutoClose()
    onHoverAutoCloseEnabledChanged: updateHoverAutoClose()
    onInteractionHeldChanged: updateHoverAutoClose()
    onEditorOpenChanged: {
        if (!editorOpen && open && active && !browsingDialog) lpSearchInput.forceActiveFocus()
    }

    function toggle() {
        if (open) {
            if (openedFromHover) openPad()
            else closePad()
            return
        }
        if ((Date.now() - lastClosedMs) < 340) return
        openPad()
    }

    function toggleTakeover() {
        if (open) {
            closePad()
            return
        }
        openPad(true, true)
    }

    function openFromHover() {
        if (!hoverAutoCloseEnabled) return
        if (!open) openPad(true)
        else updateHoverAutoClose()
    }

    function openPad(takeFocus, pinUntilToggle) {
        if (Core.fullscreenActive) return
        const focusRequested = takeFocus !== false
        lpGpuReleaseTimer.stop()
        hoverAutoCloseTimer.stop()
        if (!open) {
            takeoverPinned = pinUntilToggle === true && drawerMode
            openedFromHover = !focusRequested
            WinSurface.configureShellWindow(lpWin, !focusRequested, false)
            syncPosition()
            contextAppIdStr = ""
            editorOpen = false
            lpSearchInput.text = ""
            selectedIndex = 0
            open = true
            justOpened = true
            guardTimer.restart()
        }
        if (focusRequested) {
            openedFromHover = false
            WinSurface.configureShellWindow(lpWin, false, false)
            WinSurface.focusShellWindow(lpWin)
            if (editorOpen) edTitle.forceActiveFocus()
            else lpSearchInput.forceActiveFocus()
            focusTimer.restart()
        }
        updateHoverAutoClose()
    }

    onClosing: event => {
        event.accepted = false
        closePad()
    }

    function closePad() {
        if (!open || browsingDialog) return
        hoverAutoCloseTimer.stop()
        focusTimer.stop()
        guardTimer.stop()
        justOpened = false
        lastClosedMs = Date.now()
        open = false
        dragIndex = -1
        openedFromHover = false
        takeoverPinned = false
        contextAppIdStr = ""
        editorOpen = false
    }

    onSurfaceOpenChanged: if (!surfaceOpen && Core.lowMemoryRenderLoop) lpGpuReleaseTimer.restart()

    Timer {
        id: hoverAutoCloseTimer
        interval: 320
        onTriggered: {
            if (lpWin.hoverAutoCloseEnabled && lpWin.open && !lpWin.barTriggerHovered
                    && !lpWin.takeoverPinned && !lpHover.hovered && !lpWin.interactionHeld) {
                lpWin.closePad()
            }
        }
    }

    Timer {
        id: focusTimer
        interval: 45
        onTriggered: {
            if (lpWin.open && lpWin.active && !lpWin.openedFromHover && !lpWin.interactionHeld) {
                lpSearchInput.forceActiveFocus()
            }
        }
    }

    Timer {
        id: lpGpuReleaseTimer
        interval: 2500
        repeat: false
        onTriggered: {
            if (Core.lowMemoryRenderLoop && !lpWin.open && !lpWin.surfaceOpen) {
                WinSurface.releaseWindowResources(lpWin)
            }
        }
    }

    screen: targetScreen
    visible: (open || surfaceOpen) && !Core.fullscreenActive
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    width: winW
    height: winH

    function handleActivationLost() {
        dragIndex = -1
        if (!open || (justOpened && !takeoverPinned)) return
        if (takeoverPinned) {
            if (!browsingDialog) closePad()
        } else if (!interactionHeld) {
            if (hoverAutoCloseEnabled) updateHoverAutoClose()
            else closePad()
        }
    }

    onActiveChanged: {
        if (active) {
            openedFromHover = false
        }
        else handleActivationLost()
    }

    Timer {
        id: guardTimer
        interval: 260
        onTriggered: lpWin.justOpened = false
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(lpWin, false, false)
        WinSurface.registerShellLayer(lpWin, screenName, "launchpad")
        syncPosition()
        componentReady = true
    }

    Connections {
        target: Core
        function onLayoutConfigChanged() {
            lpWin.syncPosition()
            lpWin.updateHoverAutoClose()
        }
    }

    HoverHandler {
        id: lpHover
        parent: lpWin.contentItem
        onHoveredChanged: lpWin.updateHoverAutoClose()
    }

    TapHandler {
        parent: lpWin.contentItem
        enabled: lpWin.open
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPressedChanged: {
            if (pressed && lpWin.openedFromHover) {
                lpWin.openedFromHover = false
                WinSurface.configureShellWindow(lpWin, false, false)
                WinSurface.focusShellWindow(lpWin)
            }
        }
    }

    RoundedSurface {
        id: contentClip
        objectName: "surfaceBackground"
        textureBounds: Qt.size(lpWin.panelRect.width, lpWin.panelRect.height)
        x: lpWin.visualX - lpWin.panelRect.x
        y: lpWin.visualY - lpWin.panelRect.y
        width: lpWin.visualWidth
        height: lpWin.visualHeight
        radius: lpWin.drawerMode ? 0 : 22
        cornerRadii: lpWin.drawerMode ? lpWin.surfaceRadii : Qt.vector4d(22, 22, 22, 22)
        color: lpWin.drawerMode ? "transparent" : Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, Theme.darkMode ? 0.95 : 0.97)
        fillColor: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, lpWin.drawerMode ? Theme.surfaceOpacity : 0)
        fillOrigin: Qt.point(lpWin.visualX, lpWin.visualY)
        fillOccluders: lpWin.backgroundOccluders
        border.width: lpWin.drawerMode ? 0 : 1
        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.48)
        clip: true

        Keys.onEscapePressed: {
            if (lpWin.dragIndex >= 0) lpWin.dragIndex = -1
            else if (lpWin.editorOpen) lpWin.editorOpen = false
            else if (lpWin.contextAppIdStr.length > 0) lpWin.contextAppIdStr = ""
            else lpWin.closePad()
        }

        ColumnLayout {
            opacity: lpWin.drawerMode ? lpWin.reveal : 1
            x: lpWin.panelRect.x - lpWin.visualX + 18
            y: lpWin.panelRect.y - lpWin.visualY + 18
            width: Math.max(0, lpWin.panelRect.width - 36)
            height: Math.max(0, lpWin.panelRect.height - 36)
            spacing: 11

            // Top Header: Launchpad + Search + Add Shortcut + Sync YASB + Folder + Close
            RowLayout {
                Layout.fillWidth: true
                spacing: 7

                FluentIcon { glyph: "\uF0E2"; size: 16; color: Theme.accent }
                Text {
                    text: "Launchpad"
                    font.pixelSize: 15
                    font.bold: true
                    color: Theme.textPrimary
                }

                // Search Box
                StyledRect {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 34
                    radius: 10
                    color: Theme.surfaceContainer
                    border.width: lpSearchInput.activeFocus ? 1.5 : 1
                    border.color: lpSearchInput.activeFocus ? Theme.accent : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        spacing: 6
                        FluentIcon { glyph: "\uE721"; size: 12; color: Theme.textSecondary }
                        TextInput {
                            id: lpSearchInput
                            Layout.fillWidth: true
                            font.pixelSize: 12
                            color: Theme.textPrimary
                            selectionColor: Theme.accent
                            clip: true
                            onTextChanged: lpWin.selectedIndex = 0
                            onAccepted: lpWin.launchSelected()
                            Keys.onPressed: function(event) {
                                if (lpWin.editorOpen) return
                                const total = lpWin.filteredApps ? lpWin.filteredApps.length : 0
                                if (total <= 0) return
                                const cols = 5
                                if (event.key === Qt.Key_Down) {
                                    lpWin.moveSelection((lpWin.selectedIndex + cols < total) ? cols : 1)
                                    event.accepted = true
                                } else if (event.key === Qt.Key_Up) {
                                    lpWin.moveSelection((lpWin.selectedIndex - cols >= 0) ? -cols : -1)
                                    event.accepted = true
                                } else if (event.key === Qt.Key_Right) {
                                    if (text.length === 0 || cursorPosition >= text.length || lpWin.selectedIndex > 0) {
                                        lpWin.moveSelection(1)
                                        event.accepted = true
                                    }
                                } else if (event.key === Qt.Key_Left) {
                                    if (lpWin.selectedIndex > 0) {
                                        lpWin.moveSelection(-1)
                                        event.accepted = true
                                    }
                                } else if (event.key === Qt.Key_Tab) {
                                    lpWin.moveSelection(1)
                                    event.accepted = true
                                } else if (event.key === Qt.Key_Backtab) {
                                    lpWin.moveSelection(-1)
                                    event.accepted = true
                                }
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: "Search " + (Core.launchpadApps ? Core.launchpadApps.length : 0) + " shortcuts..."
                                font.pixelSize: 11
                                color: Theme.textSecondary
                                opacity: 0.65
                                visible: lpSearchInput.text.length === 0
                            }
                        }
                    }
                }

                // + Add Shortcut Button (YASB style!)
                StyledRect {
                    Layout.preferredWidth: 74
                    Layout.preferredHeight: 34
                    radius: 10
                    color: lpWin.editorOpen ? Theme.surfaceContainerHigh : (addBtnMa.containsMouse ? Theme.accent : Theme.accent)
                    Text {
                        anchors.centerIn: parent
                        text: lpWin.editorOpen ? "Back" : "+ Add"
                        font.pixelSize: 11
                        font.bold: true
                        color: lpWin.editorOpen ? Theme.textPrimary : Theme.textOnAccent
                    }
                    MouseArea {
                        id: addBtnMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: {
                            if (lpWin.editorOpen) lpWin.editorOpen = false
                            else lpWin.openAddForm()
                        }
                    }
                }

                StyledRect {
                    Layout.preferredWidth: 76
                    Layout.preferredHeight: 34
                    radius: 10
                    color: impMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                    Text {
                        anchors.centerIn: parent
                        text: "Sync YASB"
                        font.pixelSize: 10
                        font.bold: true
                        color: impMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                    }
                    MouseArea {
                        id: impMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: Core.importYasbLaunchpad()
                    }
                }

                StyledRect {
                    Layout.preferredWidth: 34
                    Layout.preferredHeight: 34
                    radius: 10
                    color: fldMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: "\uE8B7"
                        size: 13
                        color: fldMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                    }
                    MouseArea {
                        id: fldMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: lpWin.openFolder()
                    }
                }

                StyledRect {
                    Layout.preferredWidth: 32
                    Layout.preferredHeight: 34
                    radius: 10
                    color: clsLpMa.containsMouse ? Theme.error : Theme.surfaceContainerHigh
                    FluentIcon {
                        anchors.centerIn: parent
                        glyph: "\uE711"
                        size: 10
                        color: clsLpMa.containsMouse ? Theme.background : Theme.textSecondary
                    }
                    MouseArea {
                        id: clsLpMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: lpWin.closePad()
                    }
                }
            }

            // =================================================================
            // YASB-STYLE ADD / EDIT SHORTCUT PANEL
            // =================================================================
            StyledRect {
                visible: lpWin.editorOpen
                Layout.fillWidth: true
                Layout.fillHeight: true
                radius: 16
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.82)

                RowLayout {
                    anchors.fill: parent
                    anchors.margins: 14
                    spacing: 14

                    // Left Column: Manual / Browse Shortcut Form
                    ColumnLayout {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 9

                        Text {
                            text: lpWin.editingId > 0 ? "EDIT SHORTCUT" : "ADD NEW SHORTCUT"
                            font.pixelSize: 11
                            font.bold: true
                            color: Theme.accent
                        }

                        // Title
                        Text { text: "App Title"; font.pixelSize: 10; color: Theme.textSecondary }
                        StyledRect {
                            Layout.fillWidth: true; Layout.preferredHeight: 34; radius: 8; color: Theme.surfaceContainerHigh
                            TextInput {
                                id: edTitle
                                anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                                verticalAlignment: TextInput.AlignVCenter
                                font.pixelSize: 12; color: Theme.textPrimary; clip: true
                                Text { anchors.verticalCenter: parent.verticalCenter; text: "e.g. Discord, Valorant, Notepad..."; font.pixelSize: 11; color: Theme.textSecondary; opacity: 0.6; visible: edTitle.text.length === 0 }
                            }
                        }

                        // Executable / Shortcut Path + Browse Button
                        Text { text: "Target Path (.exe / .lnk / URL / shell:AppsFolder)"; font.pixelSize: 10; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 34; radius: 8; color: Theme.surfaceContainerHigh
                                TextInput {
                                    id: edPath
                                    anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                                    verticalAlignment: TextInput.AlignVCenter
                                    font.pixelSize: 11; color: Theme.textPrimary; clip: true
                                    Text { anchors.verticalCenter: parent.verticalCenter; text: "C:\\Path\\To\\App.exe or .lnk..."; font.pixelSize: 10; color: Theme.textSecondary; opacity: 0.6; visible: edPath.text.length === 0 }
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 70; Layout.preferredHeight: 34; radius: 8; color: Theme.accent
                                Text { anchors.centerIn: parent; text: "Browse"; font.pixelSize: 10; font.bold: true; color: Theme.textOnAccent }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        lpWin.browsingDialog = true
                                        let picked = ""
                                        try {
                                            picked = WinSurface.pickFileDialog("Select App or Shortcut", "Apps & Shortcuts (*.exe;*.lnk;*.bat;*.url)", "*.exe;*.lnk;*.bat;*.url")
                                        } finally {
                                            if (lpWin.open) {
                                                WinSurface.focusShellWindow(lpWin)
                                                edPath.forceActiveFocus()
                                            }
                                            lpWin.browsingDialog = false
                                        }
                                        if (picked && picked.length > 0) {
                                            edPath.text = picked
                                            if (edTitle.text.trim().length === 0) {
                                                const parts = picked.replace(/\\/g, "/").split("/")
                                                const fname = parts[parts.length - 1] || ""
                                                edTitle.text = fname.replace(/\.(exe|lnk|bat|url)$/i, "")
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Optional Custom Icon + Browse
                        Text { text: "Custom Icon (optional — auto-detects app icon if empty)"; font.pixelSize: 10; color: Theme.textSecondary }
                        RowLayout {
                            Layout.fillWidth: true; spacing: 6
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 34; radius: 8; color: Theme.surfaceContainerHigh
                                TextInput {
                                    id: edIcon
                                    anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                                    verticalAlignment: TextInput.AlignVCenter
                                    font.pixelSize: 11; color: Theme.textPrimary; clip: true
                                    Text { anchors.verticalCenter: parent.verticalCenter; text: "Optional .png / .ico path..."; font.pixelSize: 10; color: Theme.textSecondary; opacity: 0.6; visible: edIcon.text.length === 0 }
                                }
                            }
                            StyledRect {
                                Layout.preferredWidth: 70; Layout.preferredHeight: 34; radius: 8; color: Theme.surfaceContainerHigh
                                Text { anchors.centerIn: parent; text: "Icon..."; font.pixelSize: 10; color: Theme.textPrimary }
                                MouseArea {
                                    anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        lpWin.browsingDialog = true
                                        let picked = ""
                                        try {
                                            picked = WinSurface.pickFileDialog("Select Custom Icon", "Images (*.png;*.ico;*.jpg;*.webp)", "*.png;*.ico;*.jpg;*.webp")
                                        } finally {
                                            if (lpWin.open) {
                                                WinSurface.focusShellWindow(lpWin)
                                                edIcon.forceActiveFocus()
                                            }
                                            lpWin.browsingDialog = false
                                        }
                                        if (picked && picked.length > 0) edIcon.text = picked
                                    }
                                }
                            }
                        }

                        // Group Name + Clickable Existing Group Preset Chips (or type new group!)
                        Text { text: "Group (pick existing or type a new name)"; font.pixelSize: 10; color: Theme.textSecondary }
                        StyledRect {
                            Layout.fillWidth: true; Layout.preferredHeight: 34; radius: 8; color: Theme.surfaceContainerHigh
                            TextInput {
                                id: edGroup
                                anchors.fill: parent; anchors.leftMargin: 10; anchors.rightMargin: 10
                                verticalAlignment: TextInput.AlignVCenter
                                font.pixelSize: 11; color: Theme.textPrimary; clip: true
                                Text { anchors.verticalCenter: parent.verticalCenter; text: "Pick below or type new group name..."; font.pixelSize: 10; color: Theme.textSecondary; opacity: 0.6; visible: edGroup.text.length === 0 }
                            }
                        }

                        Flow {
                            Layout.fillWidth: true
                            spacing: 5

                            StyledRect {
                                width: noneGrpLbl.implicitWidth + 14
                                height: 22
                                radius: 7
                                readonly property bool sel: edGroup.text.trim().length === 0
                                color: sel ? Theme.accent : Theme.surfaceContainerHigh
                                Text {
                                    id: noneGrpLbl
                                    anchors.centerIn: parent
                                    text: "No Group"
                                    font.pixelSize: 9
                                    font.bold: parent.sel
                                    color: parent.sel ? Theme.textOnAccent : Theme.textSecondary
                                }
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: edGroup.text = ""
                                }
                            }

                            Repeater {
                                model: {
                                    let out = []
                                    const g = lpWin.allGroups || []
                                    for (let i = 0; i < g.length; i++) {
                                        if (g[i] !== "All") out.push(g[i])
                                    }
                                    return out
                                }
                                delegate: StyledRect {
                                    required property string modelData
                                    width: chipLbl.implicitWidth + 14
                                    height: 22
                                    radius: 7
                                    readonly property bool sel: edGroup.text.trim().toLowerCase() === modelData.toLowerCase()
                                    color: sel ? Theme.accent : Theme.surfaceContainerHigh
                                    Text {
                                        id: chipLbl
                                        anchors.centerIn: parent
                                        text: modelData
                                        font.pixelSize: 9
                                        font.bold: parent.sel
                                        color: parent.sel ? Theme.textOnAccent : Theme.textPrimary
                                    }
                                    MouseArea {
                                        anchors.fill: parent
                                        cursorShape: Qt.PointingHandCursor
                                        onClicked: edGroup.text = modelData
                                    }
                                }
                            }
                        }

                        Item { Layout.fillHeight: true }

                        RowLayout {
                            Layout.fillWidth: true; spacing: 8
                            StyledRect {
                                Layout.fillWidth: true; Layout.preferredHeight: 36; radius: 10; color: Theme.accent
                                Text { anchors.centerIn: parent; text: lpWin.editingId > 0 ? "Save Changes" : "Add to Launchpad"; font.pixelSize: 12; font.bold: true; color: Theme.textOnAccent }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: lpWin.saveEditorForm() }
                            }
                            StyledRect {
                                Layout.preferredWidth: 88; Layout.preferredHeight: 36; radius: 10; color: Theme.surfaceContainerHigh
                                Text { anchors.centerIn: parent; text: "Cancel"; font.pixelSize: 11; color: Theme.textSecondary }
                                MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: lpWin.editorOpen = false }
                            }
                        }
                    }

                    Rectangle { Layout.fillHeight: true; width: 1; color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30) }

                    // Right Column: Quick Pick from Installed Windows Start Menu Apps!
                    ColumnLayout {
                        Layout.preferredWidth: 270
                        Layout.fillHeight: true
                        spacing: 7

                        Text { text: "QUICK PICK INSTALLED APPS"; font.pixelSize: 10; font.bold: true; color: Theme.textSecondary }

                        StyledRect {
                            Layout.fillWidth: true; Layout.preferredHeight: 30; radius: 8; color: Theme.surfaceContainerHigh
                            TextInput {
                                id: edPickSearch
                                anchors.fill: parent; anchors.leftMargin: 9; anchors.rightMargin: 9
                                verticalAlignment: TextInput.AlignVCenter
                                font.pixelSize: 11; color: Theme.textPrimary; clip: true
                                onTextChanged: Core.searchApps(text)
                                Text { anchors.verticalCenter: parent.verticalCenter; text: "Filter installed apps..."; font.pixelSize: 10; color: Theme.textSecondary; opacity: 0.6; visible: edPickSearch.text.length === 0 }
                            }
                        }

                        ListView {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            clip: true
                            spacing: 4
                            model: Core.launcherResults
                            delegate: StyledRect {
                                required property var modelData
                                visible: !modelData.is_calc
                                width: ListView.view.width
                                height: visible ? 36 : 0
                                radius: 8
                                color: pkMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                                RowLayout {
                                    anchors.fill: parent; anchors.leftMargin: 8; anchors.rightMargin: 8; spacing: 8
                                    Image {
                                        Layout.preferredWidth: 20; Layout.preferredHeight: 20
                                        sourceSize.width: 24; sourceSize.height: 24
                                        smooth: true; asynchronous: true
                                        source: modelData.path ? ("image://appicon/" + encodeURIComponent(modelData.path)) : ""
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        text: modelData.name
                                        font.pixelSize: 11; font.bold: true
                                        color: pkMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                                        elide: Text.ElideRight
                                    }
                                }
                                MouseArea {
                                    id: pkMa
                                    anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        edTitle.text = modelData.name
                                        edPath.text = modelData.path
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Group Filter Pills (Larger readable text) + Per-Group Sort By Selector
            RowLayout {
                visible: !lpWin.editorOpen
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.preferredHeight: 34
                Layout.minimumHeight: 34
                Layout.maximumHeight: 34
                spacing: 8

                ListView {
                    id: groupPillsList
                    Layout.fillWidth: true
                    Layout.fillHeight: false
                    Layout.preferredHeight: 32
                    Layout.alignment: Qt.AlignVCenter
                    orientation: ListView.Horizontal
                    clip: true
                    spacing: 7
                    boundsBehavior: Flickable.StopAtBounds
                    model: lpWin.allGroups

                    WheelHandler {
                        onWheel: function(ev) {
                            const maxX = Math.max(0, groupPillsList.contentWidth - groupPillsList.width)
                            const delta = ev.angleDelta.y !== 0 ? -ev.angleDelta.y : -ev.angleDelta.x
                            groupPillsList.contentX = Math.max(0, Math.min(maxX, groupPillsList.contentX + delta * 0.6))
                        }
                    }

                    delegate: StyledRect {
                        required property string modelData
                        height: 32
                        width: grpTxt.implicitWidth + 24
                        radius: 10
                        readonly property bool active: lpWin.selectedGroup === modelData
                        color: active
                               ? Theme.accent
                               : (grpMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
                        border.width: active ? 0 : 1
                        border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                        Text {
                            id: grpTxt
                            anchors.centerIn: parent
                            text: modelData
                            font.pixelSize: 12
                            font.weight: active ? Font.Bold : Font.DemiBold
                            color: active ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: grpMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                lpWin.selectedGroup = modelData
                                lpWin.selectedIndex = 0
                                lpGrid.contentY = 0
                            }
                        }
                    }
                }

                // Per-Group Sort By Button (Applies ONLY to currently selected group!)
                StyledRect {
                    readonly property string curMode: lpWin.currentGroupSort()
                    Layout.preferredWidth: sortRow.implicitWidth + 18
                    Layout.preferredHeight: 32
                    Layout.alignment: Qt.AlignVCenter
                    radius: 10
                    color: curMode !== "manual"
                           ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                           : (sortMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
                    border.width: 1
                    border.color: curMode !== "manual"
                                  ? Theme.accent
                                  : Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.35)

                    Row {
                        id: sortRow
                        anchors.centerIn: parent
                        spacing: 5
                        FluentIcon {
                            anchors.verticalCenter: parent.verticalCenter
                            glyph: "\uE8CB"
                            size: 12
                            color: parent.parent.curMode !== "manual" ? Theme.accent : Theme.textSecondary
                        }
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: !lpWin.manualSort && dragArea.moved && dragArea.pressed
                                  ? "Select Manual to reorder" : "Sort: " + lpWin.sortModeLabel(parent.parent.curMode)
                            font.pixelSize: 11
                            font.bold: parent.parent.curMode !== "manual"
                            color: parent.parent.curMode !== "manual" ? Theme.accent : Theme.textPrimary
                        }
                    }

                    MouseArea {
                        id: sortMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: lpWin.cycleCurrentGroupSort()
                    }
                }
            }

            // 5-Column App Shortcuts Grid + Interactive Right Scrollbar (Up/Down Arrow Buttons + Draggable Thumb!)
            RowLayout {
                visible: !lpWin.editorOpen
                Layout.fillWidth: true
                Layout.fillHeight: true
                spacing: 6

                GridView {
                    id: lpGrid
                    objectName: "launchpadGrid"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    cellWidth: Math.floor(width / 5)
                    cellHeight: 98
                    boundsBehavior: Flickable.StopAtBounds
                    model: lpWin.filteredApps

                    // Keep the grab on the viewport even when auto-scroll recycles the source tile.
                    MouseArea {
                        id: dragArea
                        parent: lpGrid
                        anchors.fill: parent
                        z: 2
                        enabled: lpWin.open && !lpWin.editorOpen
                        acceptedButtons: Qt.LeftButton
                        preventStealing: true
                        property point start
                        property int sourceIndex: -1
                        property bool moved: false
                        readonly property int targetIndex: lpWin.dragIndex >= 0 && containsMouse
                            ? lpGrid.indexAt(mouseX + lpGrid.contentX, mouseY + lpGrid.contentY) : -1
                        cursorShape: !moved || !pressed ? Qt.PointingHandCursor
                                   : targetIndex < 0 ? Qt.ForbiddenCursor : Qt.ClosedHandCursor
                        onPressed: function(mouse) {
                            start = Qt.point(mouse.x, mouse.y)
                            sourceIndex = lpGrid.indexAt(mouse.x + lpGrid.contentX, mouse.y + lpGrid.contentY)
                            moved = false
                            if (sourceIndex < 0 || lpWin.contextAppIdStr === String(lpWin.filteredApps[sourceIndex].id)) {
                                mouse.accepted = false
                                return
                            }
                            lpWin.contextAppIdStr = ""
                            lpWin.selectedIndex = sourceIndex
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed || moved) return
                            if (Math.abs(mouse.x - start.x) + Math.abs(mouse.y - start.y) < Qt.styleHints.startDragDistance) return
                            moved = true
                            if (lpWin.manualSort) lpWin.dragIndex = sourceIndex
                        }
                        onCanceled: lpWin.dragIndex = -1
                        onReleased: function(mouse) {
                            if (!moved) return
                            const inside = mouse.x >= 0 && mouse.x < width && mouse.y >= 0 && mouse.y < height
                            lpWin.dropShortcut(inside ? lpGrid.indexAt(mouse.x + lpGrid.contentX, mouse.y + lpGrid.contentY) : -1)
                        }
                        onClicked: function(mouse) {
                            if (!moved && sourceIndex === lpGrid.indexAt(mouse.x + lpGrid.contentX, mouse.y + lpGrid.contentY)) {
                                lpWin.selectedIndex = sourceIndex
                                lpWin.launchSelected()
                            }
                        }
                        Timer {
                            interval: 16
                            repeat: true
                            running: lpWin.dragIndex >= 0 && dragArea.containsMouse
                                     && (dragArea.mouseY < 26 || dragArea.mouseY > dragArea.height - 26)
                            onTriggered: lpGrid.scrollByStep(dragArea.mouseY < 26 ? -8 : 8)
                        }
                        Image {
                            visible: lpWin.dragIndex >= 0
                            source: visible ? lpWin.resolveAppIcon(lpWin.filteredApps[lpWin.dragIndex]) : ""
                            x: dragArea.mouseX - width / 2
                            y: dragArea.mouseY - height / 2
                            width: 46; height: 46
                            sourceSize: Qt.size(128, 128)
                            fillMode: Image.PreserveAspectFit
                            opacity: 0.85
                        }
                    }

                    function scrollByStep(deltaY) {
                        const maxY = Math.max(0, contentHeight - height)
                        contentY = Math.max(0, Math.min(maxY, contentY + deltaY))
                    }

                    Column {
                        anchors.centerIn: parent
                        visible: parent.count === 0
                        spacing: 6
                        FluentIcon { anchors.horizontalCenter: parent.horizontalCenter; glyph: "\uF0E2"; size: 24; color: Theme.textSecondary; opacity: 0.6 }
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: "No shortcuts found — click '+ Add' or 'Sync YASB'"
                            font.pixelSize: 11
                            color: Theme.textSecondary
                        }
                    }

                    delegate: Item {
                        required property var modelData
                        required property int index
                        width: GridView.view.cellWidth
                        height: GridView.view.cellHeight
                        // 64-bit safe string comparison (prevents 32-bit int overflow on ms timestamp IDs!)
                        readonly property bool menuOpen: lpWin.contextAppIdStr === String(modelData.id)
                        readonly property bool isSelected: index === lpWin.selectedIndex && !lpWin.editorOpen
                        readonly property bool dropTarget: index === dragArea.targetIndex && index !== lpWin.dragIndex
                        opacity: index === lpWin.dragIndex ? 0.35 : 1
                        Behavior on opacity { Anim { duration: 100 } }

                        StyledRect {
                            anchors.fill: parent
                            anchors.margins: 5
                            radius: 14
                            color: appTileMa.containsMouse || menuOpen
                                   ? Theme.surfaceContainerHigh
                                   : (isSelected
                                      ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.20)
                                      : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72))
                            scale: dropTarget ? 0.92 : 1
                            Behavior on scale { Anim { duration: 110 } }
                            border.width: isSelected || dropTarget ? 2 : (appTileMa.containsMouse || menuOpen ? 1 : 0)
                            border.color: isSelected || dropTarget
                                          ? Theme.accent
                                          : Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                            Column {
                                visible: !menuOpen
                                anchors.centerIn: parent
                                width: parent.width - 12
                                spacing: 6

                                Item {
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    width: 42
                                    height: 42

                                    Image {
                                        id: lpAppImg
                                        anchors.centerIn: parent
                                        width: 38
                                        height: 38
                                        sourceSize.width: 128
                                        sourceSize.height: 128
                                        mipmap: true
                                        fillMode: Image.PreserveAspectFit
                                        smooth: true
                                        asynchronous: true
                                        source: lpWin.resolveAppIcon(modelData)
                                        visible: status === Image.Ready
                                    }
                                    FluentIcon {
                                        anchors.centerIn: parent
                                        visible: lpAppImg.status !== Image.Ready
                                        glyph: "\uE737"
                                        size: 24
                                        color: Theme.accent
                                    }
                                }

                                Text {
                                    width: parent.width
                                    horizontalAlignment: Text.AlignHCenter
                                    text: modelData.title
                                    font.pixelSize: 10
                                    font.bold: true
                                    color: Theme.textPrimary
                                    elide: Text.ElideRight
                                }
                            }

                            MouseArea {
                                id: appTileMa
                                visible: !menuOpen
                                anchors.fill: parent
                                hoverEnabled: true
                                acceptedButtons: Qt.RightButton
                                cursorShape: Qt.PointingHandCursor
                                onEntered: lpWin.selectedIndex = index
                                onClicked: lpWin.contextAppIdStr = String(modelData.id)
                            }

                            // Inline Right-Click Context Menu: Run Admin / Open Location / Edit / Remove!
                            ColumnLayout {
                                visible: menuOpen
                                anchors.fill: parent
                                anchors.margins: 5
                                spacing: 3

                                RowLayout {
                                    Layout.fillWidth: true; Layout.fillHeight: true; spacing: 3
                                    StyledRect {
                                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 6; color: Theme.accent
                                        Text { anchors.centerIn: parent; text: "Admin"; font.pixelSize: 9; font.bold: true; color: Theme.textOnAccent }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: { Core.launchAppAdmin(modelData.path); lpWin.closePad() }
                                        }
                                    }
                                    StyledRect {
                                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 6; color: Theme.surfaceContainer
                                        Text { anchors.centerIn: parent; text: "Edit"; font.pixelSize: 9; font.bold: true; color: Theme.textPrimary }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: lpWin.openEditForm(modelData)
                                        }
                                    }
                                }

                                RowLayout {
                                    Layout.fillWidth: true; Layout.fillHeight: true; spacing: 3
                                    StyledRect {
                                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 6; color: Theme.surfaceContainer
                                        Text { anchors.centerIn: parent; text: "Folder"; font.pixelSize: 9; color: Theme.textSecondary }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: { Core.openFileLocation(modelData.path); lpWin.closePad() }
                                        }
                                    }
                                    StyledRect {
                                        Layout.fillWidth: true; Layout.fillHeight: true; radius: 6; color: Theme.surfaceContainer
                                        Text { anchors.centerIn: parent; text: "Del"; font.pixelSize: 9; font.bold: true; color: Theme.error }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: { Core.removeLaunchpadApp(Number(modelData.id)); lpWin.contextAppIdStr = "" }
                                        }
                                    }
                                    StyledRect {
                                        Layout.preferredWidth: 20; Layout.fillHeight: true; radius: 6; color: Theme.surfaceContainer
                                        Text { anchors.centerIn: parent; text: "×"; font.pixelSize: 10; color: Theme.textSecondary }
                                        MouseArea {
                                            anchors.fill: parent; cursorShape: Qt.PointingHandCursor
                                            onClicked: lpWin.contextAppIdStr = ""
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Right-Side Interactive Scrollbar Rail: Up Arrow + Draggable Track Thumb + Down Arrow
                StyledRect {
                    id: lpScrollRail
                    readonly property bool canScroll: lpGrid.contentHeight > lpGrid.height + 2
                    visible: canScroll
                    Layout.preferredWidth: 24
                    Layout.fillHeight: true
                    radius: 10
                    color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72)
                    border.width: 1
                    border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.28)

                    Timer {
                        id: scrollUpRepeat
                        interval: 110
                        repeat: true
                        onTriggered: lpGrid.scrollByStep(-lpGrid.cellHeight)
                    }
                    Timer {
                        id: scrollDownRepeat
                        interval: 110
                        repeat: true
                        onTriggered: lpGrid.scrollByStep(lpGrid.cellHeight)
                    }

                    ColumnLayout {
                        anchors.fill: parent
                        anchors.margins: 2
                        spacing: 3

                        // Up Arrow Button
                        StyledRect {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 22
                            radius: 7
                            color: upBtnMa.pressed ? Theme.accent : (upBtnMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: "\uE70E"
                                size: 9
                                color: upBtnMa.pressed ? Theme.textOnAccent : Theme.textPrimary
                            }
                            MouseArea {
                                id: upBtnMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onPressed: {
                                    lpGrid.scrollByStep(-lpGrid.cellHeight)
                                    scrollUpRepeat.restart()
                                }
                                onReleased: scrollUpRepeat.stop()
                                onCanceled: scrollUpRepeat.stop()
                            }
                        }

                        // Center Draggable Scrollable Track
                        Item {
                            id: scrollTrack
                            Layout.fillWidth: true
                            Layout.fillHeight: true

                            readonly property real ratioH: Math.max(0.14, Math.min(1.0, lpGrid.visibleArea.heightRatio || 0.25))
                            readonly property real thumbH: Math.max(28, height * ratioH)
                            readonly property real maxTravel: Math.max(1, height - thumbH)
                            readonly property real maxContentY: Math.max(1, lpGrid.contentHeight - lpGrid.height)
                            readonly property real normY: Math.max(0.0, Math.min(1.0, lpGrid.contentY / maxContentY))

                            // Track groove
                            Rectangle {
                                anchors.horizontalCenter: parent.horizontalCenter
                                anchors.top: parent.top
                                anchors.bottom: parent.bottom
                                width: 4
                                radius: 2
                                color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.25)
                            }

                            // Interactive Thumb
                            Rectangle {
                                id: scrollThumb
                                anchors.horizontalCenter: parent.horizontalCenter
                                width: trackMa.containsMouse || trackMa.pressed ? 10 : 7
                                height: scrollTrack.thumbH
                                y: scrollTrack.normY * scrollTrack.maxTravel
                                radius: width * 0.5
                                color: trackMa.pressed
                                       ? Theme.accent
                                       : (trackMa.containsMouse ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.85) : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.65))
                                Behavior on width { Anim { duration: 110 } }
                            }

                            MouseArea {
                                id: trackMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                function applyY(my) {
                                    const frac = Math.max(0.0, Math.min(1.0, (my - scrollTrack.thumbH * 0.5) / scrollTrack.maxTravel))
                                    lpGrid.contentY = frac * scrollTrack.maxContentY
                                }
                                onPressed: function(mouse) { applyY(mouse.y) }
                                onPositionChanged: function(mouse) { if (pressed) applyY(mouse.y) }
                            }
                        }

                        // Down Arrow Button
                        StyledRect {
                            Layout.fillWidth: true
                            Layout.preferredHeight: 22
                            radius: 7
                            color: dnBtnMa.pressed ? Theme.accent : (dnBtnMa.containsMouse ? Theme.surfaceContainerHigh : "transparent")
                            FluentIcon {
                                anchors.centerIn: parent
                                glyph: "\uE70D"
                                size: 9
                                color: dnBtnMa.pressed ? Theme.textOnAccent : Theme.textPrimary
                            }
                            MouseArea {
                                id: dnBtnMa
                                anchors.fill: parent
                                hoverEnabled: true
                                cursorShape: Qt.PointingHandCursor
                                onPressed: {
                                    lpGrid.scrollByStep(lpGrid.cellHeight)
                                    scrollDownRepeat.restart()
                                }
                                onReleased: scrollDownRepeat.stop()
                                onCanceled: scrollDownRepeat.stop()
                            }
                        }
                    }
                }
            }
        }
    }
}
