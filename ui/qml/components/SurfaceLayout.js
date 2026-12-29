.pragma library

function drawerEdge(bar, requested) {
    if (["left", "right", "top", "bottom"].indexOf(requested) >= 0 && requested !== bar)
        return requested
    if (bar === "left") return "right"
    if (bar === "right") return "left"
    if (bar === "top") return "bottom"
    return "top"
}

function insets(bar, size, style, enabled, thickness, requested) {
    const d = drawerEdge(bar, requested)
    const opposite = (bar === "left" && d === "right") || (bar === "right" && d === "left")
                  || (bar === "top" && d === "bottom") || (bar === "bottom" && d === "top")
    let out = {left: 0, top: 0, right: 0, bottom: 0}
    const sides = ["left", "top", "right", "bottom"]
    for (let i = 0; i < sides.length; i++) {
        const s = sides[i]
        out[s] = s === bar ? size : (!enabled || style === "left_only" || style === "bar_drawer_no_frame" ? 0
                 : (style === "full" || (!opposite && s === d) ? Math.max(4, thickness) : 0))
    }
    return out
}

function anchor(position, w, h, sw, sh, inset, margin) {
    const left = inset.left + margin
    const top = inset.top + margin
    const right = Math.max(left, sw - inset.right - margin - w)
    const bottom = Math.max(top, sh - inset.bottom - margin - h)
    return {
        x: position.indexOf("left") >= 0 ? left : (position.indexOf("right") >= 0 ? right : (left + right) / 2),
        y: position.indexOf("top") >= 0 ? top : (position.indexOf("bottom") >= 0 ? bottom : (top + bottom) / 2)
    }
}

// Convert inward edge/corner offsets into signed screen deltas matching `position`.
function lyricsOffset(position, offsetX, offsetY) {
    const ox = Math.max(0, Number(offsetX) || 0)
    const oy = Math.max(0, Number(offsetY) || 0)
    return {
        dx: position.endsWith("_left") ? ox : (position.endsWith("_right") ? -ox : 0),
        dy: position.startsWith("top_") ? oy : (position.startsWith("bottom_") ? -oy : 0)
    }
}

function edgeRect(edge, coord, w, h, sw, sh, inset) {
    const cx = coord >= 0 ? coord : sw / 2
    const cy = coord >= 0 ? coord : sh / 2
    const minX = inset.left
    const minY = inset.top
    w = Math.min(w, Math.max(1, sw - inset.left - inset.right))
    h = Math.min(h, Math.max(1, sh - inset.top - inset.bottom))
    return {
        x: edge === "left" ? minX : (edge === "right" ? sw - inset.right - w
           : Math.max(minX, Math.min(sw - inset.right - w, cx - w / 2))),
        y: edge === "top" ? minY : (edge === "bottom" ? sh - inset.bottom - h
           : Math.max(minY, Math.min(sh - inset.bottom - h, cy - h / 2))),
        width: w, height: h
    }
}

function avoid(rect, obstacles, bounds, gap) {
    const maxX = Math.max(bounds.x, bounds.x + bounds.width - rect.width)
    const maxY = Math.max(bounds.y, bounds.y + bounds.height - rect.height)
    function clampX(x) { return Math.max(bounds.x, Math.min(maxX, x)) }
    function clampY(y) { return Math.max(bounds.y, Math.min(maxY, y)) }
    let best = {x: clampX(rect.x), y: clampY(rect.y)}
    if (!obstacles || !obstacles.length) return best
    const fixedX = maxX === bounds.x, fixedY = maxY === bounds.y
    let xs = fixedX ? [best.x] : [best.x, bounds.x, maxX]
    let ys = fixedY ? [best.y] : [best.y, bounds.y, maxY]
    let valid = []
    for (let i = 0; i < obstacles.length; i++) {
        const o = obstacles[i]
        if (!o || o.width <= 0 || o.height <= 0) continue
        valid.push(o)
        if (!fixedX) xs.push(clampX(o.x - rect.width - gap), clampX(o.x + o.width + gap))
        if (!fixedY) ys.push(clampY(o.y - rect.height - gap), clampY(o.y + o.height + gap))
    }
    let leastOverlap = Infinity
    let bestDistance = Infinity
    for (let xi = 0; xi < xs.length; xi++) {
        for (let yi = 0; yi < ys.length; yi++) {
            const x = xs[xi], y = ys[yi]
            let overlap = 0
            for (let k = 0; k < valid.length; k++) {
                const o = valid[k]
                overlap += Math.max(0, Math.min(x + rect.width + gap, o.x + o.width) - Math.max(x - gap, o.x))
                         * Math.max(0, Math.min(y + rect.height + gap, o.y + o.height) - Math.max(y - gap, o.y))
            }
            // Only the clamped anchor is guaranteed to be the nearest possible point.
            if (xi === 0 && yi === 0 && overlap === 0) return best
            if (overlap > leastOverlap) continue
            const distance = Math.pow(x - rect.x, 2) + Math.pow(y - rect.y, 2)
            if (overlap < leastOverlap || (overlap === leastOverlap && distance < bestDistance)) {
                leastOverlap = overlap
                bestDistance = distance
                best = {x: x, y: y}
            }
        }
    }
    if (leastOverlap > 0) best.blocked = true
    return best
}

// Round obstacles outwards so rounding a popup's HWND never puts it inside a moving drawer.
function pixelObstacles(rects) {
    let out = []
    for (let i = 0; i < rects.length; ++i) {
        const r = rects[i]
        if (!r || r.width <= 0 || r.height <= 0) continue
        const x = Math.floor(r.x), y = Math.floor(r.y)
        out.push({x: x, y: y, width: Math.ceil(r.x + r.width) - x, height: Math.ceil(r.y + r.height) - y})
    }
    return out
}

function avoidEdge(edge, coord, length, depth, sw, sh, inset, obstacles, gap) {
    const vertical = edge === "left" || edge === "right"
    const opposite = {left: "right", right: "left", top: "bottom", bottom: "top"}
    const choices = [edge, opposite[edge]].concat(vertical ? ["top", "bottom"] : ["left", "right"])
    const bounds = {x: inset.left, y: inset.top,
        width: Math.max(1, sw - inset.left - inset.right),
        height: Math.max(1, sh - inset.top - inset.bottom)}
    const occupied = pixelObstacles(obstacles || [])
    let best = null
    let leastOverlap = Infinity
    for (let i = 0; i < choices.length; ++i) {
        const side = choices[i]
        const sideVertical = side === "left" || side === "right"
        const rect = edgeRect(side, sideVertical === vertical ? coord : -1,
            sideVertical ? depth : length, sideVertical ? length : depth, sw, sh, inset)
        const axis = sideVertical ? "y" : "x"
        const start = sideVertical ? bounds.y : bounds.x
        const end = start + (sideVertical ? bounds.height - rect.height : bounds.width - rect.width)
        rect[axis] = Math.max(start, Math.min(end, Math.round(rect[axis])))
        if (rect[axis] >= end - 42) rect[axis] = end
        else if (rect[axis] <= start + 42) rect[axis] = start
        // Constrain the search to this edge; a free 2D position could detach the shader body.
        const rail = {x: rect.x, y: rect.y,
            width: sideVertical ? rect.width : bounds.width,
            height: sideVertical ? bounds.height : rect.height}
        if (sideVertical) rail.y = bounds.y
        else rail.x = bounds.x
        const point = avoid(rect, occupied, rail, gap)
        const candidate = {x: point.x, y: point.y, width: rect.width, height: rect.height, edge: side}
        if (!point.blocked) return candidate
        let overlap = 0
        for (let k = 0; k < occupied.length; ++k) {
            const o = occupied[k]
            overlap += Math.max(0, Math.min(point.x + rect.width + gap, o.x + o.width) - Math.max(point.x - gap, o.x))
                     * Math.max(0, Math.min(point.y + rect.height + gap, o.y + o.height) - Math.max(point.y - gap, o.y))
        }
        if (overlap < leastOverlap) {
            leastOverlap = overlap
            best = candidate
        }
    }
    // No edge fits: keep the OSD visible at the least occupied bounded position.
    best.blocked = true
    return best
}

function cornerRadii(rect, bounds, radius, neighbors, contactTolerance) {
    radius = Math.max(0, Math.min(radius, rect.width * 0.5, rect.height * 0.5))
    let topLeft = radius
    let topRight = radius
    let bottomRight = radius
    let bottomLeft = radius
    const tolerance = 1
    const edgeTolerance = contactTolerance === undefined ? tolerance : contactTolerance

    if (rect.x <= bounds.left + edgeTolerance) {
        topLeft = 0
        bottomLeft = 0
    }
    if (rect.y <= bounds.top + edgeTolerance) {
        topLeft = 0
        topRight = 0
    }
    if (rect.x + rect.width >= bounds.right - edgeTolerance) {
        topRight = 0
        bottomRight = 0
    }
    if (rect.y + rect.height >= bounds.bottom - edgeTolerance) {
        bottomRight = 0
        bottomLeft = 0
    }

    // Only the common segment is internal. Limit the two remaining arcs to the
    // exposed lengths, including when the notification extends past the drawer.
    const right = rect.x + rect.width, bottom = rect.y + rect.height
    for (let i = 0; neighbors && i < neighbors.length; ++i) {
        const n = neighbors[i]
        if (!n || n.width <= 0 || n.height <= 0) continue
        const nr = n.x + n.width, nb = n.y + n.height
        if (Math.min(bottom, nb) > Math.max(rect.y, n.y)) {
            if (Math.abs(rect.x - nr) <= tolerance) {
                topLeft = Math.min(topLeft, Math.max(0, n.y - rect.y))
                bottomLeft = Math.min(bottomLeft, Math.max(0, bottom - nb))
            }
            if (Math.abs(right - n.x) <= tolerance) {
                topRight = Math.min(topRight, Math.max(0, n.y - rect.y))
                bottomRight = Math.min(bottomRight, Math.max(0, bottom - nb))
            }
        }
        if (Math.min(right, nr) > Math.max(rect.x, n.x)) {
            if (Math.abs(rect.y - nb) <= tolerance) {
                topLeft = Math.min(topLeft, Math.max(0, n.x - rect.x))
                topRight = Math.min(topRight, Math.max(0, right - nr))
            }
            if (Math.abs(bottom - n.y) <= tolerance) {
                bottomLeft = Math.min(bottomLeft, Math.max(0, n.x - rect.x))
                bottomRight = Math.min(bottomRight, Math.max(0, right - nr))
            }
        }
    }
    return {topLeft: topLeft, topRight: topRight, bottomRight: bottomRight, bottomLeft: bottomLeft}
}
