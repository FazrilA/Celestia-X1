.pragma library

function glyph(percent, charging) {
    const pct = Math.max(0, Math.min(100, Number(percent) || 0))
    if (charging) {
        if (pct >= 90) return "\uEBB5"
        if (pct >= 70) return "\uEBB3"
        if (pct >= 50) return "\uEBB0"
        if (pct >= 25) return "\uEBAD"
        return "\uEBAB"
    }
    if (pct >= 90) return "\uEBAA"
    if (pct >= 70) return "\uEBA8"
    if (pct >= 50) return "\uEBA6"
    if (pct >= 25) return "\uEBA3"
    return "\uEBA0"
}
