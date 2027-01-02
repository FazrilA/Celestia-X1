import QtQuick
import QtQuick.Layouts
import CelestiaUI

ListView {
    id: menu
    required property var panel
    readonly property var dataSet: panel.taskMenu
    readonly property string page: panel.taskPage
    readonly property var actions: {
        const rows = ["windows", "processes"]
        if (dataSet.recent.length) rows.push("recent")
        return panel.barEdge === "bottom" ? rows.reverse() : rows
    }
    model: page ? dataSet[page] : actions
    spacing: 6
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    interactive: contentHeight > height
    enabled: panel.expanded
    onModelChanged: positionViewAtBeginning()

    delegate: StyledRect {
        id: row
        required property int index
        required property var modelData
        readonly property string action: menu.page || modelData
        readonly property bool endTask: action === "processes"
        readonly property bool recent: action === "recent"
        readonly property bool more: !menu.page && (recent || menu.dataSet[action].length > 1)
        readonly property var entry: more || recent ? null : menu.dataSet[action][menu.page ? index : 0]
        readonly property bool highlight: hover.hovered && enabled
        property bool failed: false
        width: menu.width
        height: 36
        radius: 9
        enabled: !failed && (!endTask || more || (entry && entry.canEnd))
        opacity: enabled || failed ? 1 : 0.45
        color: highlight ? (endTask ? Theme.surfaceContainerHigh : Theme.accent)
                         : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)
        HoverHandler { id: hover }
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 9
            FluentIcon {
                glyph: row.endTask ? "\uE71A" : row.recent ? "\uE81C" : "\uE8BB"
                size: 14
                color: row.endTask ? Theme.error : row.highlight ? Theme.textOnAccent : Theme.accent
            }
            Text {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                text: row.failed ? (row.endTask ? "Unable to end task" : "Item unavailable")
                      : !menu.page ? (row.endTask ? "End Task" : row.recent ? "Recent" : "Close Window")
                      : row.recent ? row.modelData : row.modelData.title || row.modelData.exe_name
                textFormat: Text.PlainText
                elide: Text.ElideRight
                font.pixelSize: 12
                font.bold: !menu.page
                color: row.endTask || row.failed ? Theme.error : row.highlight ? Theme.textOnAccent : Theme.textPrimary
            }
            Text {
                visible: menu.page === "processes"
                text: visible ? "PID " + row.modelData.pid : ""
                font.pixelSize: 10
                color: Theme.textSecondary
            }
            FluentIcon {
                visible: row.more
                glyph: "\uE76C"
                size: 10
                color: row.highlight && !row.endTask ? Theme.textOnAccent : Theme.textSecondary
            }
        }
        MouseArea {
            anchors.fill: parent
            enabled: !row.endTask || row.more
            cursorShape: Qt.PointingHandCursor
            onClicked: {
                if (row.more) {
                    menu.panel.taskPage = row.action
                    return
                }
                if (row.recent) {
                    const target = WinSurface.taskbarRecentTarget(menu.panel, row.index)
                    if (!target) {
                        row.failed = true
                        return
                    }
                    Core.launchApp(target)
                } else {
                    const w = row.entry
                    Core.closeWindowChecked(w.hwnd, w.pid, w.exe_path, w.process_created)
                }
                menu.panel.close()
            }
        }
        TaskbarEndButton {
            anchors.fill: parent
            visible: row.endTask && !row.more
            target: visible && row.entry ? row.entry : ({})
            onFinished: function(success) {
                if (success) menu.panel.close()
                else row.failed = true
            }
        }
    }
}
