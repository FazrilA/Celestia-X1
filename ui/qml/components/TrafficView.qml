import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import CelestiaUI
import "TrafficFormat.js" as TrafficFormat

// Live Network Traffic Monitor Popout (YASB Traffic parity):
// - Real-time Download & Upload speeds (KB/s / MB/s), Peak rates, Session Totals,
//   24-point dual sparkline graph, usage history, and session controls.
Item {
    id: root

    signal closeRequested()
    signal openInternetUsageRequested()

    readonly property var tr: Core.traffic || ({})
    readonly property real downKbps: tr.down_kbps || 0
    readonly property real upKbps: tr.up_kbps || 0
    readonly property real peakDown: tr.peak_down_kbps || 0
    readonly property real peakUp: tr.peak_up_kbps || 0
    readonly property real sessDownMb: tr.session_down_mb || 0
    readonly property real sessUpMb: tr.session_up_mb || 0
    readonly property var downHist: tr.down_history || []
    readonly property var upHist: tr.up_history || []

    function fmtRate(kbps) {
        return TrafficFormat.rate(kbps)
    }

    function fmtTotal(mb) {
        if (mb >= 1024) return (mb / 1024.0).toFixed(2) + " GB"
        return mb.toFixed(mb >= 100 ? 0 : 1) + " MB"
    }

    onDownHistChanged: sparkCanvas.requestPaint()
    onUpHistChanged: sparkCanvas.requestPaint()

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // Live Connectivity Status Banner (immediately highlights ISP / router offline!)
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: Core.networkConnected ? 26 : 34
            radius: 8
            color: Core.networkConnected
                   ? Qt.rgba(Theme.positive.r, Theme.positive.g, Theme.positive.b, 0.14)
                   : Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.22)
            border.width: Core.networkConnected ? 0 : 1
            border.color: Qt.rgba(Theme.error.r, Theme.error.g, Theme.error.b, 0.65)

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 9
                anchors.rightMargin: 9
                spacing: 6
                FluentIcon {
                    glyph: Core.networkConnected ? "\uE774" : "\uF384"
                    size: 12
                    color: Core.networkConnected ? Theme.positive : Theme.error
                }
                Text {
                    Layout.fillWidth: true
                    text: Core.networkConnected
                          ? ("Internet Connected (" + (Core.networkLabel || "Online") + ")")
                          : "Disconnected — No Internet Access (ISP / Network Down)"
                    font.pixelSize: 10
                    font.bold: true
                    color: Core.networkConnected ? Theme.positive : Theme.error
                    elide: Text.ElideRight
                }
            }
        }

        // Live Download & Upload Speed Cards
        RowLayout {
            Layout.fillWidth: true
            spacing: 8

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 84
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 3

                    RowLayout {
                        spacing: 5
                        FluentIcon { glyph: "\uE896"; size: 12; color: Theme.positive }
                        Text { text: "DOWNLOAD"; font.pixelSize: 9; font.bold: true; color: Theme.textSecondary }
                    }
                    Text {
                        text: root.fmtRate(root.downKbps)
                        font.pixelSize: 16
                        font.bold: true
                        color: Theme.positive
                    }
                    Text {
                        text: "Peak " + root.fmtRate(root.peakDown) + " • " + root.fmtTotal(root.sessDownMb)
                        font.pixelSize: 9
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                }
            }

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 84
                radius: Theme.radiusSmall
                color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)

                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 10
                    spacing: 3

                    RowLayout {
                        spacing: 5
                        FluentIcon { glyph: "\uE898"; size: 12; color: Theme.upload }
                        Text { text: "UPLOAD"; font.pixelSize: 9; font.bold: true; color: Theme.textSecondary }
                    }
                    Text {
                        text: root.fmtRate(root.upKbps)
                        font.pixelSize: 16
                        font.bold: true
                        color: Theme.upload
                    }
                    Text {
                        text: "Peak " + root.fmtRate(root.peakUp) + " • " + root.fmtTotal(root.sessUpMb)
                        font.pixelSize: 9
                        color: Theme.textSecondary
                        elide: Text.ElideRight
                        Layout.fillWidth: true
                    }
                }
            }
        }

        // Live Dual Sparkline Graph
        StyledRect {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.84)

            Canvas {
                id: sparkCanvas
                readonly property color downloadColor: Theme.positive
                readonly property color uploadColor: Theme.upload
                onDownloadColorChanged: requestPaint()
                onUploadColorChanged: requestPaint()
                anchors.fill: parent
                anchors.margins: 10

                onPaint: {
                    const ctx = getContext("2d")
                    ctx.clearRect(0, 0, width, height)
                    const d = root.downHist || []
                    const u = root.upHist || []
                    const n = Math.max(d.length, u.length)
                    if (n < 2) return

                    let maxVal = 32.0
                    for (let i = 0; i < d.length; i++) if (d[i] > maxVal) maxVal = d[i]
                    for (let i = 0; i < u.length; i++) if (u[i] > maxVal) maxVal = u[i]

                    // Subtle horizontal grid lines
                    ctx.strokeStyle = Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.22)
                    ctx.lineWidth = 1
                    for (let g = 1; g <= 2; g++) {
                        const gy = Math.round(height * g / 3)
                        ctx.beginPath()
                        ctx.moveTo(0, gy)
                        ctx.lineTo(width, gy)
                        ctx.stroke()
                    }

                    function drawSeries(arr, strokeCol, fillCol) {
                        if (!arr || arr.length < 2) return
                        const stepX = width / (arr.length - 1)
                        ctx.beginPath()
                        for (let i = 0; i < arr.length; i++) {
                            const x = i * stepX
                            const norm = Math.max(0, Math.min(1, arr[i] / maxVal))
                            const y = height - norm * (height - 6) - 2
                            if (i === 0) ctx.moveTo(x, y)
                            else ctx.lineTo(x, y)
                        }
                        ctx.strokeStyle = strokeCol
                        ctx.lineWidth = 2
                        ctx.stroke()

                        ctx.lineTo(width, height)
                        ctx.lineTo(0, height)
                        ctx.closePath()
                        ctx.fillStyle = fillCol
                        ctx.fill()
                    }

                    drawSeries(d, downloadColor, Qt.rgba(downloadColor.r, downloadColor.g, downloadColor.b, 0.16))
                    drawSeries(u, uploadColor, Qt.rgba(uploadColor.r, uploadColor.g, uploadColor.b, 0.14))
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 6

            StyledRect {
                Layout.fillWidth: true
                Layout.preferredHeight: 30
                radius: 8
                color: netSetMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                Text {
                    anchors.centerIn: parent
                    text: "Network Status"
                    font.pixelSize: 10
                    font.bold: true
                    color: netSetMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                }
                MouseArea {
                    id: netSetMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        Core.openSystemSettings("ms-settings:network-status")
                        root.closeRequested()
                    }
                }
            }

            Button {
                id: usageButton
                objectName: "trafficInternetUsage"
                Layout.preferredWidth: 96
                Layout.preferredHeight: 30
                text: "Internet Usage"
                hoverEnabled: true
                contentItem: Text {
                    text: usageButton.text
                    font.pixelSize: 10
                    color: Theme.textPrimary
                    horizontalAlignment: Text.AlignHCenter
                    verticalAlignment: Text.AlignVCenter
                }
                background: StyledRect {
                    radius: 8
                    color: usageButton.hovered || usageButton.down ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                    border.width: usageButton.visualFocus ? 1 : 0
                    border.color: Theme.accent
                }
                onClicked: root.openInternetUsageRequested()
            }

            StyledRect {
                Layout.preferredWidth: 96
                Layout.preferredHeight: 30
                radius: 8
                color: rstTrMa.containsMouse ? Theme.surfaceContainerHigh : Theme.surfaceContainer
                Text {
                    anchors.centerIn: parent
                    text: "Reset Session"
                    font.pixelSize: 10
                    color: Theme.textSecondary
                }
                MouseArea {
                    id: rstTrMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: Core.resetTrafficSession()
                }
            }
        }
    }
}
