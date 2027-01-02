pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import CelestiaUI
import "TrafficFormat.js" as TrafficFormat

Flickable {
    id: root
    objectName: "internetUsageView"
    clip: true
    contentWidth: width
    contentHeight: body.implicitHeight + 4
    boundsBehavior: Flickable.StopAtBounds

    property int days: 7
    property int clearRequest: 0
    property string clearError: ""
    property int watchedDays: 0
    property bool loaded: false
    readonly property bool watching: visible && !!Window.window
        && Window.window.visibility !== Window.Minimized && Window.window.visibility !== Window.Hidden
    property var usage: ({})
    property var apps: []
    property var connection: ({})
    readonly property var buckets: usage.buckets || []
    readonly property var totals: {
        let total = {download: 0, upload: 0, max: 1, measured: false}
        for (const bucket of buckets) {
            if (!bucket.bytes) continue
            total.measured = true
            total.download += bucket.bytes.download
            total.upload += bucket.bytes.upload
            total.max = Math.max(total.max, bucket.bytes.download, bucket.bytes.upload)
        }
        return total
    }
    readonly property color downloadColor: Theme.darkMode ? "#D6C4FF" : "#60458C"
    readonly property color uploadColor: Theme.darkMode ? "#A8D5FF" : "#215D91"
    readonly property string dateRange: buckets.length ? rangeText(buckets[0].start, buckets[buckets.length - 1].end) : ""
    readonly property string networkStatus: connection.kind === "offline" ? "Disconnected"
        : !connection.kind || connection.kind === "unknown" ? "Status unavailable" : "Connected · default route"

    function localDate(iso) {
        const parts = iso.split("-")
        return new Date(Number(parts[0]), Number(parts[1]) - 1, Number(parts[2]))
    }

    function rangeText(start, end) {
        const first = Qt.formatDate(localDate(start), "d MMM yyyy")
        return start === end ? first : first + " – " + Qt.formatDate(localDate(end), "d MMM yyyy")
    }

    function formatBytes(bytes) {
        const units = ["B", "KB", "MB", "GB", "TB", "PB", "EB"]
        let unit = 0
        while (bytes >= 1024 && unit < units.length - 1) {
            bytes /= 1024
            ++unit
        }
        return bytes.toFixed(unit === 0 ? 0 : 2) + " " + units[unit]
    }

    function bucketDetails(bucket) {
        return rangeText(bucket.start, bucket.end) + (bucket.bytes
            ? "  ↓ " + formatBytes(bucket.bytes.download) + "  ↑ " + formatBytes(bucket.bytes.upload)
            : "  ·  No recorded data")
    }

    function followFocus(item) {
        const y = item.mapToItem(contentItem, 0, 0).y
        const target = y < contentY ? y - 4 : y + item.height + 4 > contentY + height
            ? y + item.height + 4 - height : contentY
        contentY = Math.max(0, Math.min(contentHeight - height, target))
    }

    function updateWatch() {
        if (!loaded) return
        const next = watching && Core.connected ? days : 0
        if (next !== watchedDays && Core.connected) Core.watchInternetUsage(next)
        watchedDays = next
    }

    onDaysChanged: updateWatch()
    onWatchingChanged: updateWatch()
    Component.onCompleted: { loaded = true; updateWatch() }
    Component.onDestruction: if (watchedDays && Core.connected) Core.watchInternetUsage(0)

    Connections {
        target: Core
        function onInternetUsageChanged() {
            if (!Core.connected) return
            const snapshot = Core.internetUsage
            root.connection = snapshot.connection || ({})
            // Keep the last complete range until Core replies for the selected one.
            if (snapshot.days === root.days) {
                if (snapshot.apps !== undefined) root.apps = snapshot.apps
                root.usage = snapshot
            }
        }
        function onConnectedChanged() {
            root.updateWatch()
            if (Core.connected) return
            root.usage = ({})
            root.apps = []
            root.connection = ({})
            if (root.clearRequest) {
                root.clearRequest = 0
                root.clearError = "Core disconnected before confirming the result. Reopen this tab to check the history."
            }
        }
        function onUsageClearFinished(requestId, success) {
            if (requestId !== root.clearRequest) return
            if (success) { root.usage = ({}); root.apps = [] }
            root.clearRequest = 0
            root.clearError = success ? "" : "Could not clear usage history. Check local storage and try again."
        }
    }

    component UsageCard: ColumnLayout {
        Layout.fillWidth: true
        spacing: 8
    }

    component DirectionPair: GridLayout {
        id: pair
        required property var values
        Layout.fillWidth: true
        columns: 2
        uniformCellWidths: true
        columnSpacing: 10

        Repeater {
            model: ["Download", "Upload"]
            delegate: Rectangle {
                id: direction
                required property int index
                required property string modelData
                readonly property color ink: index === 0 ? root.downloadColor : root.uploadColor
                Layout.fillWidth: true
                implicitHeight: pairText.implicitHeight + 20
                radius: Theme.radiusMedium
                color: Theme.surfaceContainer

                ColumnLayout {
                    id: pairText
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 10
                    spacing: 3
                    RowLayout {
                        Layout.fillWidth: true
                        FluentIcon { glyph: direction.index === 0 ? "" : ""; size: 13; color: direction.ink }
                        SettingsText { Layout.fillWidth: true; text: direction.modelData; color: direction.ink; elide: Text.ElideRight }
                    }
                    SettingsText {
                        Layout.fillWidth: true
                        level: SettingsText.Subheader
                        font.bold: true
                        text: pair.values[direction.index]
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }

    component UsageButton: Button {
        id: control
        property bool selected: false
        property bool destructive: false
        implicitHeight: Math.max(34, contentItem.implicitHeight + 12)
        leftPadding: 12
        rightPadding: 12
        hoverEnabled: true
        activeFocusOnTab: true
        opacity: enabled ? 1 : 0.55
        contentItem: SettingsText {
            text: control.text
            elide: Text.ElideRight
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            font.bold: control.selected
            color: control.selected ? Theme.textOnAccent : control.destructive ? Theme.error : Theme.textPrimary
        }
        background: Rectangle {
            radius: height / 2
            color: control.selected ? Theme.accent
                : control.down || control.hovered ? Theme.surfaceContainerHigh : Theme.surfaceContainer
            border.width: control.activeFocus ? 2 : 0
            border.color: control.selected ? Theme.textOnAccent : Theme.accent
        }
    }

    ColumnLayout {
        id: body
        width: root.width
        spacing: 14

        RowLayout {
            Layout.fillWidth: true
            SettingsText { text: "Internet Usage"; level: SettingsText.Header; font.bold: true }
            FluentIcon {
                glyph: root.connection.kind === "wifi" ? "" : root.connection.kind === "ethernet" ? ""
                    : root.connection.kind === "offline" ? "" : ""
                size: 18
                color: Theme.accent
            }
        }

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: connectionText.implicitHeight + 24
            radius: Theme.radiusMedium
            color: Theme.surfaceContainer
            ColumnLayout {
                id: connectionText
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.top: parent.top
                anchors.margins: 12
                spacing: 4
                SettingsText {
                    Layout.fillWidth: true
                    level: SettingsText.Subheader
                    font.bold: true
                    text: root.connection.name || (root.connection.kind === "offline" ? "No default connection" : "Connection name unavailable")
                    elide: Text.ElideRight
                }
                SettingsText {
                    Layout.fillWidth: true
                    text: root.connection.adapter || "Adapter unavailable"
                    elide: Text.ElideRight
                    color: Theme.textSecondary
                }
                Rectangle {
                    Layout.maximumWidth: connectionText.width
                    implicitWidth: chip.implicitWidth + 16
                    implicitHeight: chip.implicitHeight + 8
                    radius: height / 2
                    color: Theme.surfaceContainerHigh
                    SettingsText {
                        id: chip
                        anchors.fill: parent
                        anchors.leftMargin: 8
                        anchors.rightMargin: 8
                        text: root.networkStatus
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                    }
                }
            }
        }

        UsageCard {
            SettingsText { text: "Total usage"; level: SettingsText.Subheader; font.bold: true }
            SettingsText {
                Layout.fillWidth: true
                text: root.dateRange
                wrapMode: Text.WordWrap
                color: Theme.textSecondary
            }
            DirectionPair {
                values: root.totals.measured ? [root.formatBytes(root.totals.download), root.formatBytes(root.totals.upload)] : ["—", "—"]
            }
        }

        UsageCard {
            SettingsText { text: "Usage history"; level: SettingsText.Subheader; font.bold: true }
            RowLayout {
                Layout.fillWidth: true
                spacing: 6
                Repeater {
                    model: [7, 30, 90]
                    delegate: UsageButton {
                        required property int modelData
                        Layout.preferredWidth: implicitWidth
                        Layout.minimumWidth: 0
                        objectName: "internetUsageRange" + modelData
                        text: modelData === 90 ? "3 Months" : modelData + " Days"
                        selected: modelData === root.days
                        Accessible.checkable: true
                        Accessible.checked: selected
                        onClicked: root.days = modelData
                        onActiveFocusChanged: if (activeFocus) root.followFocus(this)
                    }
                }
                Item { Layout.fillWidth: true; Layout.minimumWidth: 0 }
            }

            Rectangle {
                Layout.fillWidth: true
                implicitHeight: graphBody.implicitHeight + 20
                radius: Theme.radiusMedium
                color: Theme.surfaceContainer

                ColumnLayout {
                    id: graphBody
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.top: parent.top
                    anchors.margins: 10
                    spacing: 6
                    property int focusedBucket: -1
                    property int hoveredBucket: -1
                    readonly property int detailIndex: hoveredBucket >= 0 ? hoveredBucket : focusedBucket
                    readonly property var detailBucket: root.buckets[detailIndex]

                    SettingsText {
                        Layout.fillWidth: true
                        visible: !root.totals.measured
                        text: !Core.connected ? "Core is disconnected" : root.buckets.length
                            ? "No usage data for this period" : "Loading usage history…"
                        color: Theme.textSecondary
                        wrapMode: Text.WordWrap
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 14
                        visible: root.totals.measured
                        SettingsText { text: "↓ Download"; color: root.downloadColor }
                        SettingsText { text: "↑ Upload"; color: root.uploadColor }
                    }
                    Row {
                        id: chart
                        Layout.fillWidth: true
                        visible: root.totals.measured
                        spacing: root.usage.days === 30 ? 1 : 4

                        Repeater {
                            model: root.buckets.length
                            delegate: Item {
                                id: bar
                                required property int index
                                readonly property var bucket: root.buckets[index]
                                readonly property string description: bucket ? root.bucketDetails(bucket) : ""
                                width: (chart.width - chart.spacing * (root.buckets.length - 1)) / root.buckets.length
                                height: 104
                                activeFocusOnTab: chart.visible
                                Accessible.role: Accessible.StaticText
                                Accessible.name: description
                                HoverHandler { onHoveredChanged: graphBody.hoveredBucket = hovered ? bar.index
                                    : graphBody.hoveredBucket === bar.index ? -1 : graphBody.hoveredBucket }
                                onActiveFocusChanged: {
                                    if (activeFocus) {
                                        graphBody.focusedBucket = index
                                        root.followFocus(graphBody)
                                    } else if (graphBody.focusedBucket === index) {
                                        graphBody.focusedBucket = -1
                                    }
                                }
                                Rectangle {
                                    anchors.fill: parent
                                    radius: 4
                                    color: graphBody.detailIndex === bar.index ? Theme.surfaceContainerHigh : "transparent"
                                    border.width: bar.activeFocus ? 1 : 0
                                    border.color: Theme.accent
                                }
                                Row {
                                    id: barPair
                                    anchors.horizontalCenter: parent.horizontalCenter
                                    anchors.bottom: parent.bottom
                                    anchors.bottomMargin: 19
                                    height: 80
                                    spacing: bar.width >= 12 ? 2 : 1
                                    Repeater {
                                        model: 2
                                        delegate: Rectangle {
                                            required property int index
                                            readonly property var bytes: bar.bucket ? bar.bucket.bytes : null
                                            readonly property real value: bytes ? (index === 0 ? bytes.download : bytes.upload) : 0
                                            y: barPair.height - height
                                            width: Math.max(0, Math.min(22, (bar.width - barPair.spacing) / 2))
                                            height: bytes ? Math.max(2, 80 * value / root.totals.max) : 1
                                            radius: Math.min(width / 2, 4)
                                            color: !bytes ? Theme.outline : index === 0 ? root.downloadColor : root.uploadColor
                                        }
                                    }
                                }
                                SettingsText {
                                    anchors.bottom: parent.bottom
                                    width: root.usage.days === 30 ? 4 * (bar.width + chart.spacing) : bar.width
                                    x: root.usage.days !== 30 || bar.index === 0 ? 0
                                        : bar.index === 29 ? bar.width - width : (bar.width - width) / 2
                                    horizontalAlignment: Text.AlignHCenter
                                    elide: Text.ElideRight
                                    color: Theme.textSecondary
                                    visible: !!bar.bucket && (root.usage.days !== 30 || bar.index % 6 === 0 || bar.index === 29)
                                    text: !bar.bucket ? "" : Qt.formatDate(root.localDate(bar.bucket.end), root.usage.days === 90 ? "MMM" : "d")
                                }
                            }
                        }
                    }
                    SettingsText {
                        Layout.fillWidth: true
                        visible: root.totals.measured
                        text: graphBody.detailBucket ? root.bucketDetails(graphBody.detailBucket)
                            : "Hover or focus a bar for details. Muted markers show untracked dates."
                        color: Theme.textSecondary
                        wrapMode: Text.WordWrap
                    }
                }
            }
        }

        UsageCard {
            SettingsText { text: "Live traffic"; level: SettingsText.Subheader; font.bold: true }
            DirectionPair {
                readonly property var traffic: Core.traffic
                values: Core.connected && !Core.gamingModeActive && traffic.available
                    ? [TrafficFormat.rate(traffic.down_kbps), TrafficFormat.rate(traffic.up_kbps)] : ["—", "—"]
            }
            SettingsText {
                Layout.fillWidth: true
                text: "Usage and live rates cover active physical adapters, including local network traffic. The connection above shows the default route. History records only while Celestia Core runs."
                wrapMode: Text.WordWrap
                color: Theme.textSecondary
            }
        }

        UsageCard {
            id: byApp
            SettingsText { text: "Usage by app"; level: SettingsText.Subheader; font.bold: true }
            SettingsText {
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                color: Theme.textSecondary
                text: "App totals are separate from Network Traffic. Windows reports may be delayed or include time while Core was off. Local counters can include loopback, VPN and virtual adapters, and may miss short-lived or protected processes."
            }
            SettingsText {
                objectName: "appUsageStatus"
                Layout.fillWidth: true
                wrapMode: Text.WordWrap
                color: Theme.textSecondary
                visible: text.length > 0
                text: {
                    if (!Core.connected) return "Core is disconnected."
                    switch (root.usage.app_status) {
                    case "etw": return "Local TCP/UDP counters active · This Windows session only."
                    case "etw_failed": return "Local counters disconnected. Check the helper and try again."
                    case "dps_stopped": return "Windows Diagnostic Policy Service (DPS) is stopped. Start local counters if they do not connect automatically."
                    case "denied": return "Windows denied access to app usage."
                    case "timeout": return "Windows did not respond. App usage will retry later."
                    case "storage_error": return "Could not read or save app history."
                    case "unavailable": return "Windows app usage is unavailable."
                    case "ready": return root.apps.length ? "" : "No app data reported for this period."
                    default: return "Waiting for Windows app data. After a clear, app reporting resumes from the next full hour."
                    }
                }
            }
            UsageButton {
                objectName: "startUsageHelper"
                property bool failed: false
                visible: Core.connected && ["dps_stopped", "timeout", "denied", "unavailable", "etw_failed"].includes(root.usage.app_status)
                text: failed ? "Retry local counters (admin)" : "Start local counters (admin)"
                onClicked: failed = !Core.startUsageHelper()
                onActiveFocusChanged: if (activeFocus) root.followFocus(this)
            }
            Repeater {
                model: root.apps.length
                delegate: Rectangle {
                    id: appRow
                    required property int index
                    readonly property var app: root.apps[index] || ({})
                    readonly property real rowTop: byApp.y + y
                    readonly property string total: root.formatBytes((app.download || 0) + (app.upload || 0))
                    Layout.fillWidth: true
                    implicitHeight: appBody.implicitHeight + 20
                    radius: Theme.radiusMedium
                    color: Theme.surfaceContainer
                    border.color: Theme.accent
                    border.width: activeFocus ? 2 : 0
                    activeFocusOnTab: true
                    onActiveFocusChanged: if (activeFocus) root.followFocus(this)
                    Accessible.role: Accessible.ListItem
                    Accessible.name: (app.name || "") + ", download " + root.formatBytes(app.download || 0)
                        + ", upload " + root.formatBytes(app.upload || 0) + ", total " + total
                    ColumnLayout {
                        id: appBody
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.margins: 12
                        spacing: 5
                        RowLayout {
                            Layout.fillWidth: true
                            Item {
                                Layout.preferredWidth: 24
                                Layout.preferredHeight: 24
                                Image {
                                    id: appIcon
                                    anchors.fill: parent
                                    asynchronous: true
                                    sourceSize: Qt.size(32, 32)
                                    source: root.watching && appRow.app.icon && appRow.rowTop < root.contentY + root.height + 120
                                        && appRow.rowTop + appRow.height > root.contentY - 120
                                        ? "image://appicon/" + encodeURIComponent(appRow.app.icon) : ""
                                }
                                FluentIcon { anchors.centerIn: parent; visible: appIcon.status !== Image.Ready; glyph: "\uE71D"; size: 18; color: Theme.textSecondary }
                            }
                            SettingsText {
                                Layout.fillWidth: true
                                font.bold: true
                                text: appRow.app.name || ""
                                elide: Text.ElideRight
                                HoverHandler { id: nameHover }
                                ToolTip.visible: truncated && (nameHover.hovered || appRow.activeFocus)
                                ToolTip.text: text
                            }
                            SettingsText { text: "Total  " + appRow.total; font.bold: true }
                        }
                        GridLayout {
                            Layout.fillWidth: true
                            columns: width < 322 ? 1 : 2
                            uniformCellWidths: true
                            SettingsText {
                                Layout.fillWidth: true
                                text: "↓ Download  " + root.formatBytes(appRow.app.download || 0)
                                color: root.downloadColor
                            }
                            SettingsText {
                                Layout.fillWidth: true
                                text: "↑ Upload  " + root.formatBytes(appRow.app.upload || 0)
                                color: root.uploadColor
                            }
                        }
                    }
                }
            }
        }

        SettingsText {
            Layout.fillWidth: true
            visible: text.length > 0
            text: root.clearError || (root.usage.storage_error ? "Local history could not be saved or loaded. Recent data may be lost when Core exits." : "")
            color: Theme.error
            wrapMode: Text.WordWrap
        }
        UsageButton {
            id: clearButton
            objectName: "internetUsageClearButton"
            text: root.clearRequest ? "Clearing…" : "Clear Usage History"
            enabled: Core.connected && !root.clearRequest
            destructive: true
            onClicked: confirmClear.open()
            onActiveFocusChanged: if (activeFocus) root.followFocus(this)
        }
    }

    Popup {
        id: confirmClear
        objectName: "internetUsageClearDialog"
        anchors.centerIn: Overlay.overlay
        width: Math.min(440, (Overlay.overlay ? Overlay.overlay.width : root.width) - 24)
        padding: 18
        modal: true
        focus: true
        closePolicy: Popup.CloseOnEscape
        onOpened: cancelButton.forceActiveFocus(Qt.PopupFocusReason)
        onClosed: if (clearButton.enabled) clearButton.forceActiveFocus(Qt.PopupFocusReason)
        background: Rectangle { color: Theme.surface; radius: Theme.radiusLarge; border.color: Theme.outline }
        contentItem: ColumnLayout {
            spacing: 12
            SettingsText { text: "Clear Usage History?"; level: SettingsText.Subheader; font.bold: true }
            SettingsText {
                Layout.fillWidth: true
                text: "This permanently deletes all Internet Usage history on this device for this user, including every app, today and all periods. Windows data is unchanged."
                wrapMode: Text.WordWrap
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                UsageButton { id: cancelButton; objectName: "internetUsageCancelClear"; text: "Cancel"; onClicked: confirmClear.close() }
                UsageButton {
                    objectName: "internetUsageConfirmClear"
                    text: "Clear History"
                    destructive: true
                    enabled: Core.connected && !root.clearRequest
                    onClicked: {
                        root.clearRequest = Core.clearUsageHistory()
                        root.clearError = root.clearRequest ? "" : "Could not send the clear request. Try again."
                        confirmClear.close()
                    }
                }
            }
        }
    }
}
