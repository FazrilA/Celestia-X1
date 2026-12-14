import QtQuick

// 100% Crisp Vector Weather Icons (zero missing font glyph boxes on any Windows build!).
// Supports: "sunny", "night", "partly_cloudy", "cloudy", "rain", "storm", "fog", "humidity", "wind"
Canvas {
    id: iconCanvas

    property string kind: "cloudy"
    property color color: "#FFFFFF"
    property real size: 18

    width: size
    height: size
    implicitWidth: size
    implicitHeight: size
    antialiasing: true

    onKindChanged: requestPaint()
    onColorChanged: requestPaint()
    onSizeChanged: requestPaint()

    function drawCloud(ctx, cx, cy, scale) {
        ctx.beginPath()
        ctx.arc(cx - 4.2 * scale, cy + 1.2 * scale, 3.6 * scale, Math.PI * 0.5, Math.PI * 1.5)
        ctx.arc(cx - 0.6 * scale, cy - 2.0 * scale, 4.4 * scale, Math.PI * 1.05, Math.PI * 1.92)
        ctx.arc(cx + 4.2 * scale, cy + 0.6 * scale, 3.4 * scale, Math.PI * 1.4, Math.PI * 0.5)
        ctx.closePath()
    }

    onPaint: {
        const ctx = getContext("2d")
        ctx.clearRect(0, 0, width, height)
        const s = width / 24.0
        const col = color.toString()
        ctx.strokeStyle = col
        ctx.fillStyle = col
        ctx.lineCap = "round"
        ctx.lineJoin = "round"

        if (kind === "sunny") {
            ctx.beginPath()
            ctx.arc(12 * s, 12 * s, 4.5 * s, 0, Math.PI * 2)
            ctx.fill()
            ctx.lineWidth = Math.max(1.4, 1.9 * s)
            for (let i = 0; i < 8; i++) {
                const a = (i / 8) * Math.PI * 2
                ctx.beginPath()
                ctx.moveTo((12 + Math.cos(a) * 6.8) * s, (12 + Math.sin(a) * 6.8) * s)
                ctx.lineTo((12 + Math.cos(a) * 9.5) * s, (12 + Math.sin(a) * 9.5) * s)
                ctx.stroke()
            }
        } else if (kind === "night") {
            ctx.lineWidth = Math.max(1.5, 1.9 * s)
            ctx.beginPath()
            ctx.arc(12.5 * s, 12 * s, 7.2 * s, 0.35 * Math.PI, 1.72 * Math.PI, false)
            ctx.quadraticCurveTo(10.5 * s, 12.5 * s, (12.5 + 7.2 * Math.cos(0.35 * Math.PI)) * s, (12 + 7.2 * Math.sin(0.35 * Math.PI)) * s)
            ctx.fill()
        } else if (kind === "partly_cloudy") {
            // Sun peeking top-right
            ctx.beginPath()
            ctx.arc(15.5 * s, 8.2 * s, 3.2 * s, 0, Math.PI * 2)
            ctx.fill()
            ctx.lineWidth = Math.max(1.2, 1.5 * s)
            for (let i = 0; i < 5; i++) {
                const a = -Math.PI * 0.85 + (i / 4) * Math.PI * 1.15
                ctx.beginPath()
                ctx.moveTo((15.5 + Math.cos(a) * 4.8) * s, (8.2 + Math.sin(a) * 4.8) * s)
                ctx.lineTo((15.5 + Math.cos(a) * 6.4) * s, (8.2 + Math.sin(a) * 6.4) * s)
                ctx.stroke()
            }
            // Foreground cloud
            drawCloud(ctx, 11 * s, 14.2 * s, s * 0.92)
            ctx.fill()
        } else if (kind === "cloudy") {
            drawCloud(ctx, 12 * s, 13 * s, s * 1.05)
            ctx.fill()
        } else if (kind === "rain") {
            drawCloud(ctx, 12 * s, 10 * s, s * 0.95)
            ctx.fill()
            ctx.lineWidth = Math.max(1.4, 1.8 * s)
            const xs = [8.2, 12.0, 15.8]
            for (let i = 0; i < xs.length; i++) {
                ctx.beginPath()
                ctx.moveTo(xs[i] * s, 16.5 * s)
                ctx.lineTo((xs[i] - 1.3) * s, 20.5 * s)
                ctx.stroke()
            }
        } else if (kind === "storm") {
            drawCloud(ctx, 12 * s, 9.2 * s, s * 0.95)
            ctx.fill()
            ctx.beginPath()
            ctx.moveTo(13.2 * s, 13.8 * s)
            ctx.lineTo(9.8 * s, 18.0 * s)
            ctx.lineTo(12.4 * s, 18.0 * s)
            ctx.lineTo(10.8 * s, 22.0 * s)
            ctx.lineTo(15.2 * s, 16.6 * s)
            ctx.lineTo(12.5 * s, 16.6 * s)
            ctx.closePath()
            ctx.fill()
        } else if (kind === "fog") {
            // Soft cloud top + 3 clean horizontal mist waves
            drawCloud(ctx, 12 * s, 9.5 * s, s * 0.85)
            ctx.fill()
            ctx.lineWidth = Math.max(1.5, 1.9 * s)
            const ys = [15.8, 18.6, 21.2]
            const x0 = [5.0, 7.0, 5.8]
            const x1 = [19.0, 17.5, 18.2]
            for (let i = 0; i < 3; i++) {
                ctx.beginPath()
                ctx.moveTo(x0[i] * s, ys[i] * s)
                ctx.lineTo(x1[i] * s, ys[i] * s)
                ctx.stroke()
            }
        } else if (kind === "humidity") {
            // Clean water droplet
            ctx.beginPath()
            ctx.moveTo(12 * s, 3.2 * s)
            ctx.bezierCurveTo(12 * s, 3.2 * s, 18.5 * s, 11.2 * s, 18.5 * s, 15.2 * s)
            ctx.arc(12 * s, 15.2 * s, 6.5 * s, 0, Math.PI, false)
            ctx.bezierCurveTo(5.5 * s, 11.2 * s, 12 * s, 3.2 * s, 12 * s, 3.2 * s)
            ctx.closePath()
            ctx.fill()
        } else if (kind === "wind") {
            // 3 smooth aerodynamic wind streams
            ctx.lineWidth = Math.max(1.5, 1.9 * s)
            ctx.beginPath()
            ctx.moveTo(3.5 * s, 9.0 * s)
            ctx.lineTo(15.2 * s, 9.0 * s)
            ctx.arc(15.2 * s, 6.8 * s, 2.2 * s, Math.PI * 0.5, -Math.PI * 0.85, true)
            ctx.stroke()

            ctx.beginPath()
            ctx.moveTo(3.5 * s, 13.0 * s)
            ctx.lineTo(18.0 * s, 13.0 * s)
            ctx.arc(18.0 * s, 15.2 * s, 2.2 * s, -Math.PI * 0.5, Math.PI * 0.85, false)
            ctx.stroke()

            ctx.beginPath()
            ctx.moveTo(5.5 * s, 17.0 * s)
            ctx.lineTo(12.8 * s, 17.0 * s)
            ctx.stroke()
        }
    }
}
