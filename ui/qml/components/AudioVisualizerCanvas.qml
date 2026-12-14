import QtQuick
import CelestiaUI

// Shared spectrum renderer for the Media drawer and Settings preview.
// Supports 6 styles: "classic" | "rounded" | "waveform" | "circular" | "minimal" | "gradient"
// Respects bar_count, max_height, bar_width, spacing, corner_radius, speed_ms, sensitivity, smoothing, colors, bg_opacity!
Item {
    id: vizRoot

    property bool previewMode: false
    property var barsData: Core.spectrumBars
    readonly property var cfg: Core.visualizerConfig || ({})

    readonly property string styleName: cfg.style || "rounded"
    readonly property int barCount: Math.max(8, Math.min(40, cfg.bar_count || 20))
    readonly property int barWidthCfg: Math.max(2, Math.min(12, cfg.bar_width || 5))
    readonly property int spacingCfg: Math.max(1, Math.min(10, cfg.spacing || 3))
    readonly property int radiusCfg: Math.max(0, Math.min(8, cfg.corner_radius === undefined ? 3 : cfg.corner_radius))
    readonly property real sensitivityVal: Math.max(0.4, Math.min(2.5, cfg.sensitivity || 1.15))
    readonly property real smoothingVal: Math.max(0.1, Math.min(0.9, cfg.smoothing || 0.45))
    readonly property real bgAlpha: Math.max(0.0, Math.min(1.0, cfg.bg_opacity === undefined ? 0.55 : cfg.bg_opacity))
    readonly property color colPrimary: (cfg.color_hex && cfg.color_hex.length > 0) ? cfg.color_hex : Theme.accent
    readonly property color colSecondary: (cfg.secondary_color_hex && cfg.secondary_color_hex.length > 0) ? cfg.secondary_color_hex : Theme.accentSecondary

    property var smoothed: []
    property real demoPhase: 0.0
    property bool samplePending: false

    function resampleAndSmooth() {
        const src = (barsData && barsData.length > 0) ? barsData : []
        let hasEnergy = false
        for (let i = 0; i < src.length; i++) {
            if (Number(src[i]) > 0.08) { hasEnergy = true; break }
        }
        if (!hasEnergy && !previewMode) {
            if (smoothed.length) {
                smoothed = []
                canvas.requestPaint()
            }
            return
        }
        const n = barCount
        let prev = smoothed
        if (!prev || prev.length !== n) {
            prev = []
            for (let i = 0; i < n; i++) prev.push(0.08)
        }
        let next = []
        for (let i = 0; i < n; i++) {
            let raw = 0.06
            if (hasEnergy && src.length > 0) {
                const pos = (i / Math.max(1, n - 1)) * (src.length - 1)
                const lo = Math.floor(pos)
                const hi = Math.min(src.length - 1, lo + 1)
                const f = pos - lo
                raw = (Number(src[lo]) * (1 - f) + Number(src[hi]) * f) * sensitivityVal
            } else if (previewMode) {
                // Gentle live preview wave inside Settings when no music is currently playing
                raw = (0.28 + 0.34 * Math.abs(Math.sin(demoPhase + i * 0.42)) + 0.18 * Math.sin(demoPhase * 1.7 + i * 0.85)) * sensitivityVal * 0.85
            }
            const clamped = Math.max(0.04, Math.min(1.0, raw))
            const val = prev[i] * smoothingVal + clamped * (1.0 - smoothingVal)
            next.push(val)
        }
        smoothed = next
        canvas.requestPaint()
    }

    // Coalesce spectrum events at the configured rate. Audio can come from
    // a whitelisted process even when there is no media transport session.
    onBarsDataChanged: samplePending = true
    onBarCountChanged: samplePending = true
    onSensitivityValChanged: samplePending = true
    onStyleNameChanged: canvas.requestPaint()
    onBarWidthCfgChanged: canvas.requestPaint()
    onSpacingCfgChanged: canvas.requestPaint()
    onRadiusCfgChanged: canvas.requestPaint()
    onColPrimaryChanged: canvas.requestPaint()
    onColSecondaryChanged: canvas.requestPaint()

    Timer {
        interval: Math.max(24, Math.min(120, vizRoot.cfg.speed_ms || 48))
        repeat: true
        running: vizRoot.visible && (vizRoot.previewMode || vizRoot.samplePending)
        onTriggered: {
            vizRoot.samplePending = false
            if (vizRoot.previewMode) vizRoot.demoPhase += 0.22
            vizRoot.resampleAndSmooth()
        }
    }

    Canvas {
        id: canvas
        anchors.fill: parent
        opacity: vizRoot.bgAlpha

        onPaint: {
            const ctx = getContext("2d")
            ctx.clearRect(0, 0, width, height)
            const arr = vizRoot.smoothed
            if (!arr || arr.length === 0 || width <= 4 || height <= 4) return

            const n = arr.length
            const st = vizRoot.styleName
            const c1 = vizRoot.colPrimary
            const c2 = vizRoot.colSecondary

            if (st === "waveform") {
                const step = width / Math.max(1, n - 1)
                const grad = ctx.createLinearGradient(0, 0, width, 0)
                grad.addColorStop(0, c1)
                grad.addColorStop(1, c2)

                ctx.beginPath()
                for (let i = 0; i < n; i++) {
                    const x = i * step
                    const y = height - arr[i] * (height - 4) - 2
                    if (i === 0) ctx.moveTo(x, y)
                    else {
                        const px = (i - 1) * step
                        const py = height - arr[i - 1] * (height - 4) - 2
                        ctx.quadraticCurveTo(px, py, (px + x) * 0.5, (py + y) * 0.5)
                    }
                }
                ctx.lineTo(width, height - arr[n - 1] * (height - 4) - 2)
                ctx.strokeStyle = grad
                ctx.lineWidth = 2.4
                ctx.stroke()

                ctx.lineTo(width, height)
                ctx.lineTo(0, height)
                ctx.closePath()
                ctx.fillStyle = Qt.rgba(c1.r, c1.g, c1.b, 0.24)
                ctx.fill()
                return
            }

            if (st === "circular") {
                const cx = width * 0.5
                const cy = height * 0.5
                ctx.lineWidth = Math.max(2, Math.min(4, vizRoot.barWidthCfg * 0.6))
                const outerR = (Math.min(width, height) - ctx.lineWidth) * 0.5
                const baseR = outerR * 0.54
                const maxExtra = outerR - baseR
                ctx.lineCap = "round"
                for (let i = 0; i < n; i++) {
                    const ang = (i / n) * Math.PI * 2 - Math.PI * 0.5
                    const r1 = baseR
                    const r2 = baseR + arr[i] * maxExtra
                    ctx.beginPath()
                    ctx.moveTo(cx + Math.cos(ang) * r1, cy + Math.sin(ang) * r1)
                    ctx.lineTo(cx + Math.cos(ang) * r2, cy + Math.sin(ang) * r2)
                    ctx.strokeStyle = (i % 2 === 0) ? c1 : c2
                    ctx.stroke()
                }
                return
            }

            // Bars / Rounded / Minimal / Gradient
            // Keep every band inside compact cards, even at 40 bars.
            const sp = Math.min(vizRoot.spacingCfg, Math.max(0, (width - 2 * n) / (n - 1)))
            const autoW = (width - (n - 1) * sp) / n
            const bw = Math.min(autoW, vizRoot.barWidthCfg + 3)
            const totalW = n * bw + (n - 1) * sp
            const startX = Math.max(0, (width - totalW) * 0.5)

            for (let i = 0; i < n; i++) {
                const bh = Math.max(3, arr[i] * (height - 2))
                const x = startX + i * (bw + sp)
                const y = height - bh

                if (st === "minimal") {
                    ctx.fillStyle = c1
                    ctx.beginPath()
                    const dotR = Math.min((bw + sp) * 0.45, Math.max(2, bw * 0.45))
                    ctx.arc(x + bw * 0.5, Math.min(height - dotR, y + 2), dotR, 0, Math.PI * 2)
                    ctx.fill()
                    ctx.fillStyle = Qt.rgba(c1.r, c1.g, c1.b, 0.30)
                    ctx.fillRect(x + bw * 0.5 - 1, y + 4, 2, Math.max(0, bh - 4))
                } else {
                    const rad = (st === "classic") ? 0 : Math.min(bw * 0.5, vizRoot.radiusCfg)
                    if (st === "gradient") {
                        const g = ctx.createLinearGradient(0, height, 0, y)
                        g.addColorStop(0, c1)
                        g.addColorStop(1, c2)
                        ctx.fillStyle = g
                    } else {
                        ctx.fillStyle = c1
                    }
                    ctx.beginPath()
                    ctx.roundedRect(x, y, bw, bh, rad, rad)
                    ctx.fill()
                }
            }
        }
    }
}
