import QtQuick

// Modern Filled Material You Media Control Glyphs ("play", "pause", "prev", "next").
// Crisp anti-aliased rounded vector icons replacing old wireframe Segoe glyphs!
Canvas {
    id: mediaCanvas

    property string kind: "play" // "play" | "pause" | "prev" | "next"
    property color color: "#FFFFFF"
    property real size: 16

    width: size
    height: size
    implicitWidth: size
    implicitHeight: size
    antialiasing: true

    onKindChanged: requestPaint()
    onColorChanged: requestPaint()
    onSizeChanged: requestPaint()

    onPaint: {
        const ctx = getContext("2d")
        ctx.clearRect(0, 0, width, height)
        const s = width / 24.0
        ctx.fillStyle = color.toString()
        ctx.strokeStyle = color.toString()
        ctx.lineJoin = "round"
        ctx.lineCap = "round"

        if (kind === "play") {
            // Solid rounded play triangle, optically centered (+0.8px right)
            ctx.beginPath()
            ctx.moveTo(7.4 * s, 5.2 * s)
            ctx.lineTo(19.2 * s, 12.0 * s)
            ctx.lineTo(7.4 * s, 18.8 * s)
            ctx.closePath()
            ctx.fill()
            ctx.lineWidth = Math.max(1.6, 2.2 * s)
            ctx.stroke()
        } else if (kind === "pause") {
            // Two bold rounded pills
            const r = 1.8 * s
            function roundBar(x, y, w, h) {
                ctx.beginPath()
                ctx.moveTo(x + r, y)
                ctx.lineTo(x + w - r, y)
                ctx.quadraticCurveTo(x + w, y, x + w, y + r)
                ctx.lineTo(x + w, y + h - r)
                ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h)
                ctx.lineTo(x + r, y + h)
                ctx.quadraticCurveTo(x, y + h, x, y + h - r)
                ctx.lineTo(x, y + r)
                ctx.quadraticCurveTo(x, y, x + r, y)
                ctx.closePath()
                ctx.fill()
            }
            roundBar(6.2 * s, 5.0 * s, 4.4 * s, 14.0 * s)
            roundBar(13.4 * s, 5.0 * s, 4.4 * s, 14.0 * s)
        } else if (kind === "prev") {
            // Left vertical bar + filled left-pointing triangle
            ctx.fillRect(5.2 * s, 5.8 * s, 2.6 * s, 12.4 * s)
            ctx.beginPath()
            ctx.moveTo(18.2 * s, 6.2 * s)
            ctx.lineTo(9.4 * s, 12.0 * s)
            ctx.lineTo(18.2 * s, 17.8 * s)
            ctx.closePath()
            ctx.fill()
            ctx.lineWidth = Math.max(1.2, 1.6 * s)
            ctx.stroke()
        } else if (kind === "next") {
            // Filled right-pointing triangle + right vertical bar
            ctx.beginPath()
            ctx.moveTo(5.8 * s, 6.2 * s)
            ctx.lineTo(14.6 * s, 12.0 * s)
            ctx.lineTo(5.8 * s, 17.8 * s)
            ctx.closePath()
            ctx.fill()
            ctx.lineWidth = Math.max(1.2, 1.6 * s)
            ctx.stroke()
            ctx.fillRect(16.2 * s, 5.8 * s, 2.6 * s, 12.4 * s)
        }
    }
}
