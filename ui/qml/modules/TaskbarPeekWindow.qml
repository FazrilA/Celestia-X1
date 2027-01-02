import QtQuick
import QtQuick.Layouts
import CelestiaUI

// YASB-Style Native Windows DWM Live Window Thumbnail Peek Card (with Multi-Window Grouping!):
// - Single window: Live 60fps DWM GPU preview + live WM_GETICON profile badge + media controls (ytm-rs / Spotify)
// - Grouped app (2+ windows): Clickable/hoverable window tabs strip at bottom to inspect, switch, or close ANY window in group!
Window {
    id: peekWin

    required property var targetScreen
    readonly property string screenName: targetScreen ? targetScreen.name : ""

    property bool shown: false
    property var groupWindows: []
    property var windowOrder: []
    property int selectedIndex: 0
    property real requestedAnchorY: 200
    property bool thumbReady: false

    readonly property var currentWin: (groupWindows && groupWindows.length > 0)
                                      ? groupWindows[Math.max(0, Math.min(groupWindows.length - 1, selectedIndex))]
                                      : null
    readonly property real targetHwnd: currentWin ? currentWin.hwnd : 0
    readonly property string targetTitle: currentWin ? (currentWin.title || "") : ""
    readonly property string targetExeName: currentWin ? (currentWin.exe_name || "") : ""
    readonly property string targetExePath: currentWin ? (currentWin.exe_path || "") : ""
    readonly property double targetPid: currentWin ? (currentWin.pid || 0) : 0
    readonly property string targetProcessCreated: currentWin ? (currentWin.process_created || "") : ""
    readonly property bool isGrouped: groupWindows && groupWindows.length > 1

    readonly property bool isMediaApp: {
        if (!Core.hasMedia || !targetExeName) return false
        const exeL = targetExeName.toLowerCase()
        const appL = (Core.mediaApp || "").toLowerCase()
        if (appL.length > 0 && (exeL.indexOf(appL) !== -1 || appL.indexOf(exeL) !== -1)) {
            return true
        }
        return exeL === "ytm-rs" || exeL === "spotify" || exeL === "musicbee" || exeL === "foobar2000"
    }

    readonly property string barEdge: Core.barPosition || "left"
    readonly property int barSize: Math.max(40, Math.min(72, Core.barWidth || 52))
    readonly property int leftOffset: barSize + 10
    readonly property int cardW: 278
    readonly property int thumbBoxX: 12
    readonly property int thumbBoxY: 42
    readonly property int thumbBoxW: 254
    readonly property int thumbBoxH: 138
    readonly property int groupListH: isGrouped ? Math.min(114, groupWindows.length * 28 + 8) : 0
    readonly property int mediaBarH: isMediaApp ? 52 : 0
    readonly property int cardH: 192 + groupListH + mediaBarH
    readonly property real visualX: x - (targetScreen ? targetScreen.virtualX : 0)
    readonly property real visualY: y - (targetScreen ? targetScreen.virtualY : 0)

    screen: targetScreen
    readonly property bool fullscreen: Core.fullscreenActive
    visible: shown && !fullscreen
    onFullscreenChanged: if (fullscreen && shown) hideNow()
    onClosing: event => {
        event.accepted = false
        hideNow()
    }
    color: "transparent"
    flags: Qt.FramelessWindowHint | Qt.WindowStaysOnTopHint | Qt.Tool

    width: cardW
    height: cardH

    function windowKey(win) {
        return JSON.stringify([win.hwnd, win.pid || 0, win.process_created || "", win.exe_path || ""])
    }

    function moveWindow(from, to) {
        if (from < 0 || to < 0 || from >= groupWindows.length || to >= groupWindows.length || from === to) return false
        const selected = windowKey(currentWin)
        const windows = groupWindows.slice()
        windows.splice(to, 0, windows.splice(from, 1)[0])
        const keys = windows.map(windowKey)
        const scrollOffset = windowList.contentY - windowList.originY
        windowOrder = windowOrder.filter(key => keys.indexOf(key) < 0).concat(keys)
        groupWindows = windows
        selectedIndex = keys.indexOf(selected)
        windowList.forceLayout()
        windowList.contentY = windowList.originY + Math.max(0, Math.min(scrollOffset, windowList.contentHeight - windowList.height))
        return true
    }

    function showForGroup(windowsJson, anchorCoord) {
        if (Core.fullscreenActive || windowList.pressedIndex >= 0) return
        let arr = []
        try { arr = JSON.parse(windowsJson) } catch (e) { arr = [] }
        if (!Array.isArray(arr) || arr.length === 0) {
            hideNow()
            return
        }
        hideTimer.stop()
        const saved = windowOrder.map(key => arr.find(win => windowKey(win) === key)).filter(win => win)
        arr = saved.concat(arr.filter(win => windowOrder.indexOf(windowKey(win)) < 0))

        // Prefer active window inside group as default preview
        let sel = 0
        for (let i = 0; i < arr.length; i++) {
            if (arr[i].active) { sel = i; break }
        }
        groupWindows = arr
        selectedIndex = sel
        requestedAnchorY = anchorCoord
        shown = true
        syncPosition()
        thumbRefreshTimer.restart()
    }

    function scheduleHide() {
        if (windowList.pressedIndex < 0) hideTimer.restart()
    }

    function hideNow() {
        windowList.endGesture()
        hideTimer.stop()
        thumbRefreshTimer.stop()
        WinSurface.clearWindowThumbnail(peekWin)
        thumbReady = false
        shown = false
    }

    function syncPosition() {
        const m = WinSurface.monitorMetrics(peekWin, screenName, Core.taskbarHidden)
        const edgePad = Math.max(16, Core.borderThickness + 10)
        let rx = leftOffset
        let ry = edgePad
        if (barEdge === "left") {
            rx = barSize + 10
            ry = Math.max(edgePad, Math.min(m.height - cardH - edgePad, Math.round(requestedAnchorY - cardH * 0.5)))
        } else if (barEdge === "right") {
            rx = Math.max(edgePad, m.width - barSize - cardW - 10)
            ry = Math.max(edgePad, Math.min(m.height - cardH - edgePad, Math.round(requestedAnchorY - cardH * 0.5)))
        } else if (barEdge === "top") {
            rx = Math.max(edgePad, Math.min(m.width - cardW - edgePad, Math.round(requestedAnchorY - cardW * 0.5)))
            ry = barSize + 10
        } else {
            rx = Math.max(edgePad, Math.min(m.width - cardW - edgePad, Math.round(requestedAnchorY - cardW * 0.5)))
            ry = Math.max(edgePad, m.height - barSize - cardH - 10)
        }
        peekWin.x = m.x + rx
        peekWin.y = m.y + ry
        peekWin.width = cardW
        peekWin.height = cardH
        WinSurface.placeFlushOnScreen(peekWin, screenName, rx, ry, cardW, cardH)
    }

    function attachThumb() {
        if (visible && targetHwnd > 0) {
            thumbReady = WinSurface.showWindowThumbnail(
                peekWin,
                targetHwnd,
                thumbBoxX,
                thumbBoxY,
                thumbBoxW,
                thumbBoxH
            )
        }
    }

    onCardHChanged: if (shown) {
        syncPosition()
        thumbRefreshTimer.restart()
    }

    Connections {
        target: Core
        function onLayoutConfigChanged() { if (peekWin.shown) peekWin.syncPosition() }
        function onRunningWindowsChanged() {
            const live = (Core.runningWindows || []).map(peekWin.windowKey)
            peekWin.windowOrder = peekWin.windowOrder.filter(key => live.indexOf(key) >= 0)
        }
    }

    onSelectedIndexChanged: {
        if (shown) thumbRefreshTimer.restart()
    }

    Timer {
        id: thumbRefreshTimer
        interval: 25
        repeat: false
        onTriggered: peekWin.attachThumb()
    }

    Timer {
        id: hideTimer
        interval: 260
        onTriggered: {
            if (!peekHover.hovered && windowList.pressedIndex < 0) {
                peekWin.hideNow()
            }
        }
    }

    Component.onCompleted: {
        WinSurface.configureShellWindow(peekWin, true, false)
        WinSurface.registerShellLayer(peekWin, screenName, "peek")
    }

    Component.onDestruction: {
        WinSurface.clearWindowThumbnail(peekWin)
    }

    StyledRect {
        anchors.fill: parent
        radius: 16
        color: Theme.surface
        border.width: 1
        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

        HoverHandler {
            id: peekHover
            onHoveredChanged: {
                if (hovered) {
                    hideTimer.stop()
                } else if (windowList.pressedIndex < 0) {
                    hideTimer.restart()
                }
            }
        }

        // Top Header: Live Window/Profile Icon + Title + Close Button
        RowLayout {
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.topMargin: 9
            anchors.leftMargin: 11
            anchors.rightMargin: 9
            height: 24
            spacing: 7

            Image {
                Layout.preferredWidth: 16
                Layout.preferredHeight: 16
                sourceSize.width: 24
                sourceSize.height: 24
                smooth: true
                cache: false
                source: peekWin.targetHwnd > 0
                        ? ("image://appicon/" + encodeURIComponent("hwnd:" + peekWin.targetHwnd + "|" + peekWin.targetExePath + "|" + (peekWin.currentWin.group_key || "")))
                        : ""
            }

            Text {
                Layout.fillWidth: true
                text: peekWin.targetTitle || peekWin.targetExeName
                textFormat: Text.PlainText
                font.pixelSize: 11
                font.bold: true
                color: Theme.textPrimary
                elide: Text.ElideRight
            }

            StyledRect {
                visible: peekWin.isGrouped
                Layout.preferredWidth: grpCntTxt.implicitWidth + 10
                Layout.preferredHeight: 18
                radius: 6
                color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.24)
                Text {
                    id: grpCntTxt
                    anchors.centerIn: parent
                    text: (peekWin.selectedIndex + 1) + "/" + peekWin.groupWindows.length
                    font.pixelSize: 9
                    font.bold: true
                    color: Theme.accent
                }
            }

            StyledRect {
                Layout.preferredWidth: 22
                Layout.preferredHeight: 22
                radius: 6
                color: closePeekMa.containsMouse ? Theme.error : "transparent"
                FluentIcon {
                    anchors.centerIn: parent
                    glyph: "\uE711"
                    size: 9
                    color: closePeekMa.containsMouse ? Theme.background : Theme.textSecondary
                }
                MouseArea {
                    id: closePeekMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        Core.closeWindowChecked(
                            peekWin.targetHwnd, peekWin.targetPid, peekWin.targetExePath, peekWin.targetProcessCreated
                        )
                        peekWin.hideNow()
                    }
                }
            }
        }

        // Live DWM Window Thumbnail Viewport (click to focus window!)
        Rectangle {
            x: peekWin.thumbBoxX
            y: peekWin.thumbBoxY
            width: peekWin.thumbBoxW
            height: peekWin.thumbBoxH
            radius: 10
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30)

            Column {
                visible: !peekWin.thumbReady
                anchors.centerIn: parent
                spacing: 4
                FluentIcon { anchors.horizontalCenter: parent.horizontalCenter; glyph: "\uE737"; size: 22; color: Theme.textSecondary; opacity: 0.5 }
                Text { anchors.horizontalCenter: parent.horizontalCenter; text: "Window Preview"; font.pixelSize: 10; color: Theme.textSecondary }
            }

            MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                    Core.activateWindow(peekWin.targetHwnd)
                    peekWin.hideNow()
                }
            }
        }

        // YASB-Style Multi-Window Group Switcher List (when 2+ windows belong to this app/profile!)
        ListView {
            id: windowList
            objectName: "taskbarPeekWindowList"
            visible: peekWin.isGrouped
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.topMargin: peekWin.thumbBoxY + peekWin.thumbBoxH + 8
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            height: Math.max(0, peekWin.groupListH - 4)
            clip: true
            spacing: 3
            boundsBehavior: Flickable.StopAtBounds
            model: peekWin.groupWindows
            property int pressedIndex: -1
            property int dropIndex: -1
            property bool reordering: false
            property point pointer

            function updateDrop() {
                if (pointer.x < 0 || pointer.x >= width || pointer.y < 0 || pointer.y >= height) {
                    dropIndex = -1
                    return
                }
                dropIndex = Math.min(count - 1, Math.floor((pointer.y + contentY - originY + spacing / 2) / 28))
            }

            function endGesture() {
                pressedIndex = -1
                dropIndex = -1
                reordering = false
                if (peekWin.shown && !peekHover.hovered) hideTimer.restart()
            }

            function focusRow(index) {
                positionViewAtIndex(index, ListView.Contain)
                const item = itemAtIndex(index)
                if (item) item.forceActiveFocus()
            }

            Timer {
                interval: 60
                repeat: true
                running: windowList.reordering && windowList.dropIndex >= 0
                onTriggered: {
                    const list = windowList
                    const delta = list.pointer.y < 12 ? -8 : list.pointer.y > list.height - 12 ? 8 : 0
                    if (!delta) return
                    list.contentY = Math.max(list.originY, Math.min(list.originY + Math.max(0, list.contentHeight - list.height), list.contentY + delta))
                    list.updateDrop()
                }
            }

            delegate: StyledRect {
                id: windowRow
                objectName: "taskbarPeekWindowRow_" + index
                required property var modelData
                required property int index
                activeFocusOnTab: true
                Accessible.role: Accessible.Button
                Accessible.name: modelData.title || modelData.exe_name
                Accessible.description: "Drag to reorder. Alt+Up or Alt+Down moves this window in the list."
                Keys.onPressed: function(event) {
                    if (!(event.modifiers & Qt.AltModifier) || (event.key !== Qt.Key_Up && event.key !== Qt.Key_Down)) return
                    event.accepted = true
                    const target = index + (event.key === Qt.Key_Up ? -1 : 1)
                    if (target >= 0 && target < windowList.count) {
                        Qt.callLater(peekWin.moveWindow, index, target)
                        Qt.callLater(windowList.focusRow, target)
                    }
                }
                width: ListView.view.width
                height: 25
                radius: 7
                readonly property bool isSel: index === peekWin.selectedIndex
                color: isSel
                       ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.25)
                       : (gwMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer)
                border.width: isSel || activeFocus ? 1 : 0
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)
                opacity: windowList.reordering && index === windowList.pressedIndex ? 0.55 : 1

                Rectangle {
                    visible: windowList.reordering && windowList.dropIndex === index && index !== windowList.pressedIndex
                    width: parent.width
                    height: 2
                    y: index > windowList.pressedIndex ? parent.height - height : 0
                    radius: 1
                    color: Theme.accent
                }

                MouseArea {
                    id: gwMa
                    objectName: "taskbarPeekWindowMouse_" + index
                    anchors.fill: parent
                    hoverEnabled: true
                    preventStealing: true
                    property point startPoint
                    property bool dragged: false
                    cursorShape: windowList.reordering ? Qt.ClosedHandCursor : Qt.PointingHandCursor
                    onEntered: if (windowList.pressedIndex < 0) peekWin.selectedIndex = index
                    onPressed: function(mouse) {
                        dragged = false
                        windowList.cancelFlick()
                        windowList.pressedIndex = index
                        startPoint = mapToItem(windowList, mouse.x, mouse.y)
                        hideTimer.stop()
                    }
                    onPositionChanged: function(mouse) {
                        if (!pressed) return
                        windowList.pointer = mapToItem(windowList, mouse.x, mouse.y)
                        const p = windowList.pointer
                        if (!dragged && Math.abs(p.x - startPoint.x) + Math.abs(p.y - startPoint.y) < Math.max(8, Qt.styleHints.startDragDistance)) return
                        dragged = true
                        windowList.reordering = true
                        windowList.updateDrop()
                    }
                    onCanceled: windowList.endGesture()
                    onReleased: function(mouse) {
                        if (dragged) {
                            windowList.pointer = mapToItem(windowList, mouse.x, mouse.y)
                            windowList.updateDrop()
                            // Defer replacing the array until the pressed delegate finishes its events.
                            Qt.callLater(peekWin.moveWindow, windowList.pressedIndex, windowList.dropIndex)
                        }
                        windowList.endGesture()
                    }
                    onClicked: {
                        if (dragged) return
                        Core.activateWindow(modelData.hwnd)
                        peekWin.hideNow()
                    }
                }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    anchors.rightMargin: 4
                    spacing: 5

                    Rectangle {
                        width: 5
                        height: 5
                        radius: 2.5
                        color: modelData.active ? Theme.accent : (modelData.minimized ? Theme.textSecondary : Theme.positive)
                    }

                    Text {
                        Layout.fillWidth: true
                        text: modelData.title || modelData.exe_name
                        textFormat: Text.PlainText
                        font.pixelSize: 10
                        font.bold: isSel
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                    }

                    StyledRect {
                        Layout.preferredWidth: 18
                        Layout.preferredHeight: 18
                        radius: 5
                        color: gwCloseMa.containsMouse ? Theme.error : "transparent"
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE711"
                            size: 8
                            color: gwCloseMa.containsMouse ? Theme.background : Theme.textSecondary
                        }
                        MouseArea {
                            id: gwCloseMa
                            objectName: "taskbarPeekWindowClose_" + windowRow.index
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: {
                                Core.closeWindowChecked(
                                    modelData.hwnd, modelData.pid, modelData.exe_path, modelData.process_created
                                )
                                peekWin.hideNow()
                            }
                        }
                    }
                }
            }
        }

        // Built-in Media Player Controls Bar (for ytm-rs, Spotify, or active GSMTC media app!)
        StyledRect {
            visible: peekWin.isMediaApp
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: 10
            height: 44
            radius: 11
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.90)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 9
                anchors.rightMargin: 8
                spacing: 6

                Column {
                    Layout.fillWidth: true
                    spacing: 0
                    Text {
                        width: parent.width
                        text: Core.mediaTitle || peekWin.targetExeName
                        font.pixelSize: 10
                        font.bold: true
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                    }
                    Text {
                        width: parent.width
                        text: Core.mediaArtist || (Core.mediaPlaying ? "Playing" : "Paused")
                        font.pixelSize: 9
                        color: Theme.accent
                        elide: Text.ElideRight
                    }
                }

                StyledRect {
                    Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 8
                    color: pPrevMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                    MediaGlyph { anchors.centerIn: parent; kind: "prev"; size: 13; color: Theme.textPrimary }
                    MouseArea { id: pPrevMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("prev") }
                }

                StyledRect {
                    Layout.preferredWidth: 30; Layout.preferredHeight: 26; radius: 8
                    color: Theme.accent
                    MediaGlyph { anchors.centerIn: parent; kind: Core.mediaPlaying ? "pause" : "play"; size: 13; color: Theme.textOnAccent }
                    MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("play_pause") }
                }

                StyledRect {
                    Layout.preferredWidth: 26; Layout.preferredHeight: 26; radius: 8
                    color: pNextMa.containsMouse ? Theme.surfaceContainerHigh : "transparent"
                    MediaGlyph { anchors.centerIn: parent; kind: "next"; size: 13; color: Theme.textPrimary }
                    MouseArea { id: pNextMa; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor; onClicked: Core.mediaAction("next") }
                }
            }
        }
    }
}
