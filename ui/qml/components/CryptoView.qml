import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Personalized CoinGecko Crypto Price Tracker & Full Interactive Chart Popout:
// - Right Y-axis price scale + current price badge
// - Bottom X-axis time/date labels (HH:mm for 1D, dd MMM for 7D/30D, dd MMM yyyy for 1Y)
// - Subtle bottom Volume histogram bars
// - Interactive hover crosshair, glowing point dot, dimmed trail, & floating Price/Volume/Date tooltip card!
Item {
    id: root

    readonly property var crypto: Core.crypto || ({})
    readonly property var coins: (crypto && crypto.coins) ? crypto.coins : []
    readonly property string currency: (crypto && crypto.currency) ? crypto.currency : "idr"
    readonly property int selectedIdx: {
        if (!coins || coins.length === 0) return 0
        return Math.max(0, Math.min(coins.length - 1, crypto.selected_index || 0))
    }
    readonly property var activeCoin: (coins && coins.length > 0) ? coins[selectedIdx] : null
    readonly property var chartPoints: (crypto && crypto.chart_points) ? crypto.chart_points : []
    readonly property var chartTimestamps: (crypto && crypto.chart_timestamps) ? crypto.chart_timestamps : []
    readonly property var chartVolumes: (crypto && crypto.chart_volumes) ? crypto.chart_volumes : []
    readonly property int chartDays: (crypto && crypto.chart_days) ? crypto.chart_days : 1

    property int hoverIdx: -1
    property real hoverPlotX: 0
    property real hoverPlotY: 0

    readonly property color colorUp: Theme.positive
    onColorUpChanged: chartCanvas.requestPaint()
    readonly property color colorDown: "#F38BA8"

    function formatPriceVal(v, curr) {
        if (v === undefined || v === null || isNaN(v)) return "--"
        if (curr === "usd") {
            if (v >= 1000) return "$" + v.toFixed(2).replace(/\B(?=(\d{3})+(?!\d))/g, ",")
            if (v >= 1) return "$" + v.toFixed(2)
            return "$" + v.toFixed(4)
        } else {
            if (v >= 100) return "Rp " + Math.round(v).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ".")
            return "Rp " + v.toFixed(2)
        }
    }

    function formatPrice(coin, curr) {
        if (!coin) return "--"
        return formatPriceVal(curr === "usd" ? (coin.price_usd || 0) : (coin.price_idr || 0), curr)
    }

    function formatAxisPrice(val, curr) {
        if (curr === "usd") {
            if (val >= 1000) {
                const k = val / 1000.0
                return "$" + (k >= 100 ? k.toFixed(1) : k.toFixed(2)) + "K"
            }
            if (val >= 1) return "$" + val.toFixed(2)
            return "$" + val.toFixed(4)
        } else {
            if (val >= 1e9) return "Rp" + (val / 1e9).toFixed(2) + "B"
            if (val >= 1e6) return "Rp" + (val / 1e6).toFixed(1) + "M"
            if (val >= 1e3) return "Rp" + (val / 1e3).toFixed(1) + "K"
            return "Rp" + val.toFixed(0)
        }
    }

    function formatVolume(vol, curr) {
        if (!vol || vol <= 0) return "--"
        if (curr === "usd") {
            return "$" + Math.round(vol).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",")
        } else {
            if (vol >= 1e12) return "Rp " + (vol / 1e12).toFixed(2) + " T"
            if (vol >= 1e9) return "Rp " + (vol / 1e9).toFixed(2) + " B"
            return "Rp " + Math.round(vol).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ".")
        }
    }

    function formatAxisTime(tsMs, days) {
        if (!tsMs || tsMs <= 0) return ""
        const d = new Date(tsMs)
        const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        const hh = String(d.getHours()).padStart(2, "0")
        const mm = String(d.getMinutes()).padStart(2, "0")
        if (days <= 1) {
            if (d.getHours() === 0 && d.getMinutes() < 30) {
                return d.getDate() + ". " + months[d.getMonth()]
            }
            return hh + ":" + mm
        }
        return d.getDate() + " " + months[d.getMonth()]
               + (days >= 365 ? " " + d.getFullYear() : "")
    }

    function formatFullDateTime(tsMs) {
        if (!tsMs || tsMs <= 0) return ""
        const d = new Date(tsMs)
        const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        const hh = String(d.getHours()).padStart(2, "0")
        const mm = String(d.getMinutes()).padStart(2, "0")
        const ss = String(d.getSeconds()).padStart(2, "0")
        return months[d.getMonth()] + " " + d.getDate() + ", " + d.getFullYear() + ", " + hh + ":" + mm + ":" + ss
    }

    onVisibleChanged: {
        if (visible && activeCoin && (!chartPoints || chartPoints.length === 0)) {
            Core.requestCryptoChart(activeCoin.id, 1)
        }
        if (visible) chartCanvas.requestPaint()
        if (!visible) hoverIdx = -1
    }

    onHoverIdxChanged: chartCanvas.requestPaint()

    Connections {
        target: Core
        function onCryptoChanged() {
            if (root.visible) {
                if (root.hoverIdx >= (root.chartPoints ? root.chartPoints.length : 0)) {
                    root.hoverIdx = -1
                }
                chartCanvas.requestPaint()
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8

        // Active Coin Hero Card + Currency Switcher
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 88
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.88)
            border.width: 1
            border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.35)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 10
                spacing: 3

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    StyledRect {
                        Layout.preferredWidth: symTxt.implicitWidth + 14
                        Layout.preferredHeight: 22
                        radius: 7
                        color: Theme.accent
                        Text {
                            id: symTxt
                            anchors.centerIn: parent
                            text: root.activeCoin ? root.activeCoin.symbol : "BTC"
                            font.pixelSize: 10
                            font.bold: true
                            color: Theme.textOnAccent
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        Layout.alignment: Qt.AlignVCenter
                        text: root.activeCoin ? root.activeCoin.name : "Loading..."
                        font.pixelSize: 13
                        font.bold: true
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                    }

                    // IDR / USD Toggle Pill
                    StyledRect {
                        Layout.preferredWidth: 46
                        Layout.preferredHeight: 24
                        radius: 7
                        color: currMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        Text {
                            anchors.centerIn: parent
                            text: root.currency.toUpperCase()
                            font.pixelSize: 10
                            font.bold: true
                            color: currMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: currMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.toggleCryptoCurrency()
                        }
                    }

                    // Refresh button
                    StyledRect {
                        Layout.preferredWidth: 24
                        Layout.preferredHeight: 24
                        radius: 7
                        color: cRefMa.containsMouse ? Theme.accent : Theme.surfaceContainerHigh
                        FluentIcon {
                            anchors.centerIn: parent
                            glyph: "\uE72C"
                            size: 11
                            color: cRefMa.containsMouse ? Theme.textOnAccent : Theme.textPrimary
                        }
                        MouseArea {
                            id: cRefMa
                            anchors.fill: parent
                            hoverEnabled: true
                            cursorShape: Qt.PointingHandCursor
                            onClicked: Core.refreshCrypto()
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    Text {
                        Layout.fillWidth: true
                        text: root.formatPrice(root.activeCoin, root.currency)
                        font.pixelSize: 21
                        font.bold: true
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                    }

                    // 24h % Trend Badge
                    StyledRect {
                        readonly property real chg: root.activeCoin ? (root.activeCoin.change_24h || 0) : 0
                        readonly property bool up: chg >= 0
                        Layout.preferredWidth: chgRow.implicitWidth + 14
                        Layout.preferredHeight: 23
                        radius: 8
                        color: up
                               ? Qt.rgba(root.colorUp.r, root.colorUp.g, root.colorUp.b, 0.18)
                               : Qt.rgba(0.95, 0.55, 0.66, 0.18)
                        Row {
                            id: chgRow
                            anchors.centerIn: parent
                            spacing: 3
                            FluentIcon {
                                anchors.verticalCenter: parent.verticalCenter
                                glyph: parent.parent.up ? "\uE74A" : "\uE74B"
                                size: 9
                                color: parent.parent.up ? root.colorUp : root.colorDown
                            }
                            Text {
                                anchors.verticalCenter: parent.verticalCenter
                                text: (parent.parent.up ? "+" : "") + parent.parent.chg.toFixed(2) + "%"
                                font.pixelSize: 11
                                font.bold: true
                                color: parent.parent.up ? root.colorUp : root.colorDown
                            }
                        }
                    }
                }

                Text {
                    text: (root.crypto && root.crypto.updated_hm)
                          ? ("CoinGecko • Updated " + root.crypto.updated_hm)
                          : "Fetching CoinGecko market prices..."
                    font.pixelSize: 9
                    color: Theme.textSecondary
                }
            }
        }

        // Full Interactive CoinGecko Chart Card (Axes + Volume Bars + Hover Crosshair Tooltip!)
        StyledRect {
            Layout.fillWidth: true
            Layout.preferredHeight: 226
            radius: Theme.radiusSmall
            color: Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.86)
            border.width: 1
            border.color: Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.30)

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 9
                spacing: 5

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 5
                    Text {
                        text: "COINGECKO MARKET CHART"
                        font.pixelSize: 9
                        font.bold: true
                        color: Theme.textSecondary
                        Layout.fillWidth: true
                    }

                    Repeater {
                        model: [
                            { days: 1, label: "1D" },
                            { days: 7, label: "7D" },
                            { days: 30, label: "30D" },
                            { days: 365, label: "1Y" }
                        ]
                        delegate: StyledRect {
                            required property var modelData
                            Layout.preferredWidth: 34
                            Layout.preferredHeight: 20
                            radius: 6
                            readonly property bool active: root.chartDays === modelData.days
                            color: active ? Theme.accent : Theme.surfaceContainerHigh
                            Text {
                                anchors.centerIn: parent
                                text: modelData.label
                                font.pixelSize: 9
                                font.bold: active
                                color: active ? Theme.textOnAccent : Theme.textSecondary
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: {
                                    if (root.activeCoin) {
                                        root.hoverIdx = -1
                                        Core.requestCryptoChart(root.activeCoin.id, modelData.days)
                                    }
                                }
                            }
                        }
                    }
                }

                Item {
                    id: chartArea
                    Layout.fillWidth: true
                    Layout.fillHeight: true

                    readonly property real rightAxisW: 58
                    readonly property real bottomAxisH: 18
                    readonly property real volBarH: 24
                    readonly property real padT: 8
                    readonly property real plotW: Math.max(20, width - rightAxisW)
                    readonly property real plotH: Math.max(20, height - bottomAxisH - volBarH - padT - 4)

                    Text {
                        anchors.centerIn: parent
                        visible: !root.chartPoints || root.chartPoints.length < 2
                        text: "Loading CoinGecko chart..."
                        font.pixelSize: 11
                        color: Theme.textSecondary
                    }

                    Canvas {
                        id: chartCanvas
                        anchors.fill: parent
                        visible: root.chartPoints && root.chartPoints.length >= 2

                        onPaint: {
                            const ctx = getContext("2d")
                            ctx.clearRect(0, 0, width, height)
                            const pts = root.chartPoints
                            const tss = root.chartTimestamps || []
                            const vols = root.chartVolumes || []
                            if (!pts || pts.length < 2) return

                            const plotW = chartArea.plotW
                            const plotH = chartArea.plotH
                            const padT = chartArea.padT
                            const volTop = padT + plotH + 4
                            const volH = chartArea.volBarH

                            let minV = pts[0]
                            let maxV = pts[0]
                            let maxVol = 0
                            for (let i = 0; i < pts.length; i++) {
                                if (pts[i] < minV) minV = pts[i]
                                if (pts[i] > maxV) maxV = pts[i]
                                if (i < vols.length && vols[i] > maxVol) maxVol = vols[i]
                            }
                            const padSpan = (maxV - minV) * 0.08
                            minV -= padSpan
                            maxV += padSpan
                            const span = Math.max(1e-9, maxV - minV)

                            const isRising = pts[pts.length - 1] >= pts[0]
                            const lineCol = isRising ? root.colorUp : root.colorDown
                            const hIdx = (root.hoverIdx >= 0 && root.hoverIdx < pts.length) ? root.hoverIdx : (pts.length - 1)

                            // 1. Horizontal Gridlines + Right Y-Axis Price Labels (5 ticks)
                            const yTicks = 4
                            ctx.font = "9px Segoe UI"
                            ctx.textAlign = "left"
                            for (let t = 0; t <= yTicks; t++) {
                                const frac = t / yTicks
                                const y = padT + frac * plotH
                                const val = maxV - frac * span

                                ctx.beginPath()
                                ctx.strokeStyle = Qt.rgba(Theme.outline.r, Theme.outline.g, Theme.outline.b, 0.22).toString()
                                ctx.lineWidth = 1
                                ctx.moveTo(0, y)
                                ctx.lineTo(plotW, y)
                                ctx.stroke()

                                ctx.fillStyle = Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.85).toString()
                                ctx.fillText(root.formatAxisPrice(val, root.currency), plotW + 5, y + 3)
                            }

                            // 2. Subtle Bottom Volume Histogram Bars (CoinGecko style)
                            if (maxVol > 0 && vols.length > 0) {
                                const bw = Math.max(1.5, (plotW / pts.length) * 0.65)
                                for (let i = 0; i < Math.min(pts.length, vols.length); i++) {
                                    const vx = (i / (pts.length - 1)) * plotW
                                    const bh = Math.max(1.5, (vols[i] / maxVol) * volH)
                                    ctx.fillStyle = (i === root.hoverIdx)
                                        ? Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.65).toString()
                                        : Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.22).toString()
                                    ctx.fillRect(vx - bw * 0.5, volTop + volH - bh, bw, bh)
                                }
                            }

                            // Helper to map point index -> (x, y)
                            function ptX(i) { return (i / (pts.length - 1)) * plotW }
                            function ptY(i) { return padT + (1.0 - (pts[i] - minV) / span) * plotH }

                            // 3. Gradient Area Fill (up to hover point if hovering, else full chart)
                            ctx.beginPath()
                            for (let i = 0; i <= hIdx; i++) {
                                const px = ptX(i)
                                const py = ptY(i)
                                if (i === 0) ctx.moveTo(px, py)
                                else ctx.lineTo(px, py)
                            }
                            ctx.lineTo(ptX(hIdx), padT + plotH)
                            ctx.lineTo(0, padT + plotH)
                            ctx.closePath()

                            const grad = ctx.createLinearGradient(0, padT, 0, padT + plotH)
                            grad.addColorStop(0, Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.34).toString())
                            grad.addColorStop(1, Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.02).toString())
                            ctx.fillStyle = grad
                            ctx.fill()

                            // 4. Primary Crisp Price Curve (0 .. hIdx)
                            ctx.beginPath()
                            for (let i = 0; i <= hIdx; i++) {
                                const px = ptX(i)
                                const py = ptY(i)
                                if (i === 0) ctx.moveTo(px, py)
                                else ctx.lineTo(px, py)
                            }
                            ctx.lineWidth = 2
                            ctx.lineJoin = "round"
                            ctx.lineCap = "round"
                            ctx.strokeStyle = lineCol.toString()
                            ctx.stroke()

                            // 5. Dimmed Trail Curve to right of hover crosshair (exact CoinGecko look!)
                            if (hIdx < pts.length - 1) {
                                ctx.beginPath()
                                for (let i = hIdx; i < pts.length; i++) {
                                    const px = ptX(i)
                                    const py = ptY(i)
                                    if (i === hIdx) ctx.moveTo(px, py)
                                    else ctx.lineTo(px, py)
                                }
                                ctx.lineWidth = 1.6
                                ctx.strokeStyle = Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.38).toString()
                                ctx.stroke()
                            }

                            // 6. Current Price Pill Badge on Right Y-Axis
                            const curY = Math.max(padT + 8, Math.min(padT + plotH - 8, ptY(pts.length - 1)))
                            const badgeText = root.formatAxisPrice(pts[pts.length - 1], root.currency)
                            ctx.fillStyle = lineCol.toString()
                            ctx.beginPath()
                            ctx.roundedRect(plotW + 2, curY - 8, chartArea.rightAxisW - 3, 16, 4, 4)
                            ctx.fill()
                            ctx.font = "bold 8.5px Segoe UI"
                            ctx.fillStyle = isRising && !Theme.darkMode ? "#ffffff" : "#111318"
                            ctx.fillText(badgeText, plotW + 5, curY + 3)

                            // 7. Bottom X-Axis Time/Date Labels (5 evenly spaced ticks)
                            if (tss.length === pts.length) {
                                ctx.font = "9px Segoe UI"
                                ctx.fillStyle = Qt.rgba(Theme.textSecondary.r, Theme.textSecondary.g, Theme.textSecondary.b, 0.85).toString()
                                const xTicks = 5
                                for (let k = 0; k < xTicks; k++) {
                                    const idx = Math.min(pts.length - 1, Math.round((k / (xTicks - 1)) * (pts.length - 1)))
                                    const lbl = root.formatAxisTime(tss[idx], root.chartDays)
                                    const lx = ptX(idx)
                                    ctx.textAlign = (k === 0) ? "left" : (k === xTicks - 1 ? "right" : "center")
                                    ctx.fillText(lbl, lx, height - 2)
                                }
                                ctx.textAlign = "left"
                            }

                            // 8. Interactive Hover Vertical Dashed Crosshair + Glowing Dot!
                            if (root.hoverIdx >= 0 && root.hoverIdx < pts.length) {
                                const hx = ptX(root.hoverIdx)
                                const hy = ptY(root.hoverIdx)
                                root.hoverPlotX = hx
                                root.hoverPlotY = hy

                                ctx.save()
                                ctx.beginPath()
                                ctx.setLineDash([3, 3])
                                ctx.strokeStyle = Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.80).toString()
                                ctx.lineWidth = 1.2
                                ctx.moveTo(hx, padT)
                                ctx.lineTo(hx, volTop + volH)
                                ctx.stroke()
                                ctx.restore()

                                // Outer halo
                                ctx.beginPath()
                                ctx.arc(hx, hy, 7, 0, Math.PI * 2)
                                ctx.fillStyle = Qt.rgba(lineCol.r, lineCol.g, lineCol.b, 0.28).toString()
                                ctx.fill()

                                // Inner crisp dot
                                ctx.beginPath()
                                ctx.arc(hx, hy, 3.6, 0, Math.PI * 2)
                                ctx.fillStyle = lineCol.toString()
                                ctx.fill()
                            }
                        }
                    }

                    // Floating CoinGecko Hover Tooltip Card (Date/Time + Exact Price + Exact Volume!)
                    StyledRect {
                        id: hoverTip
                        visible: root.hoverIdx >= 0 && root.hoverIdx < root.chartPoints.length
                        readonly property int idx: Math.max(0, Math.min(root.chartPoints.length - 1, root.hoverIdx))
                        readonly property real tipW: Math.max(142, Math.max(tipDate.implicitWidth, tipPrice.implicitWidth, tipVol.implicitWidth) + 18)
                        readonly property real tipH: 52

                        width: tipW
                        height: tipH
                        radius: 8
                        color: Qt.rgba(Theme.surface.r, Theme.surface.g, Theme.surface.b, 0.96)
                        border.width: 1
                        border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.45)

                        x: (root.hoverPlotX + tipW + 12 <= chartArea.plotW)
                           ? (root.hoverPlotX + 10)
                           : Math.max(2, root.hoverPlotX - tipW - 10)
                        y: Math.max(4, Math.min(chartArea.plotH - tipH + 4, root.hoverPlotY - tipH * 0.5))

                        Column {
                            anchors.centerIn: parent
                            width: parent.width - 14
                            spacing: 2

                            Text {
                                id: tipDate
                                text: (hoverTip.idx < root.chartTimestamps.length)
                                      ? root.formatFullDateTime(root.chartTimestamps[hoverTip.idx])
                                      : ""
                                font.pixelSize: 9
                                font.bold: true
                                color: Theme.textSecondary
                            }
                            Text {
                                id: tipPrice
                                text: "Price: " + root.formatPriceVal(root.chartPoints[hoverTip.idx], root.currency)
                                font.pixelSize: 10
                                font.bold: true
                                color: Theme.textPrimary
                            }
                            Text {
                                id: tipVol
                                visible: hoverTip.idx < root.chartVolumes.length && root.chartVolumes[hoverTip.idx] > 0
                                text: "Vol: " + root.formatVolume(root.chartVolumes[hoverTip.idx], root.currency)
                                font.pixelSize: 9
                                color: Theme.textSecondary
                            }
                        }
                    }

                    // Hover tracker across plot area
                    MouseArea {
                        anchors.left: parent.left
                        anchors.top: parent.top
                        width: chartArea.plotW
                        height: chartArea.height - chartArea.bottomAxisH
                        hoverEnabled: true
                        cursorShape: Qt.CrossCursor
                        onPositionChanged: function(mouse) {
                            const n = root.chartPoints ? root.chartPoints.length : 0
                            if (n < 2) { root.hoverIdx = -1; return }
                            const frac = Math.max(0, Math.min(1, mouse.x / Math.max(1, width)))
                            root.hoverIdx = Math.round(frac * (n - 1))
                        }
                        onExited: root.hoverIdx = -1
                    }
                }
            }
        }

        // Watchlist of Coins
        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 5
            model: root.coins

            delegate: StyledRect {
                required property var modelData
                required property int index
                width: ListView.view.width
                height: 36
                radius: 9
                readonly property bool isSelected: index === root.selectedIdx
                readonly property bool isUp: (modelData.change_24h || 0) >= 0

                color: isSelected
                       ? Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.22)
                       : (rowMa.containsMouse ? Theme.surfaceContainerHigh : Qt.rgba(Theme.surfaceContainer.r, Theme.surfaceContainer.g, Theme.surfaceContainer.b, 0.72))
                border.width: isSelected ? 1 : 0
                border.color: Qt.rgba(Theme.accent.r, Theme.accent.g, Theme.accent.b, 0.55)

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    spacing: 8

                    StyledRect {
                        Layout.preferredWidth: 38
                        Layout.preferredHeight: 22
                        radius: 6
                        color: isSelected ? Theme.accent : Theme.surfaceContainerHigh
                        Text {
                            anchors.centerIn: parent
                            text: modelData.symbol
                            font.pixelSize: 10
                            font.bold: true
                            color: isSelected ? Theme.textOnAccent : Theme.textPrimary
                        }
                    }

                    Text {
                        Layout.fillWidth: true
                        text: root.formatPrice(modelData, root.currency)
                        font.pixelSize: 12
                        font.bold: true
                        color: Theme.textPrimary
                        elide: Text.ElideRight
                    }

                    Text {
                        text: (isUp ? "+" : "") + (modelData.change_24h || 0).toFixed(2) + "%"
                        font.pixelSize: 11
                        font.bold: true
                        color: isUp ? root.colorUp : root.colorDown
                    }
                }

                MouseArea {
                    id: rowMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                        root.hoverIdx = -1
                        Core.selectCryptoCoin(index)
                    }
                }
            }
        }
    }
}
