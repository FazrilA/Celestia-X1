#version 440
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 fillColor;
    vec4 rimColor;
    vec4 edges;          // x=left, y=top, z=right, w=bottom
    vec4 drawerRect;     // x=centerAlongEdge, y=width, z=height, w=cornerRadius (Dashboard Drawer)
    vec4 launcherRect;   // x/y position, z/w size in local screen coordinates
    vec4 launchpadRect;
    vec4 osdRect;        // x/y position, z/w size in local screen coordinates
    vec4 leftPopoutRect; // x=centerAlongBar, y=width, z=height, w=cornerRadius (Bar-merged Side Popout)
    vec4 notifRect;      // x/y position, z/w animated notification size
    vec4 launcherRadii;  // top-left, top-right, bottom-right, bottom-left
    vec4 launchpadRadii;
    vec4 notifRadii;
    vec4 osdRadii;
    vec4 drawerLimits;
    vec4 popoutLimits;
    vec4 drawerCardRect;
    vec4 popoutCardRect;
    vec4 drawerRadii;
    vec4 popoutRadii;
    vec4 barMeta;        // x=barEdgeId, y=drawerEdgeId, z=launchpadEdgeId, w=launcherEdgeId
    vec4 barStyle;       // islands, rail height, island radius, edge radius
    vec4 group0;
    vec4 group1;
    vec4 group2;
    vec2 resolution;     // logical width, height
    float innerRadius;   // screen frame concave corner radius
    float filletK;       // liquid concave shoulder radius
    float notifOpacity;
    float osdEdge;
};

#include "surface_sdf.glsl"

float smin(float a, float b, float k) {
    if (k <= 0.001) return min(a, b);
    float h = max(k - abs(a - b), 0.0) / k;
    return min(a, b) - h * h * k * 0.25;
}

float cardDistance(vec2 p, vec4 rect, float radius) {
    if (rect.z <= 0.5 || rect.w <= 0.5) return 100000.0;
    vec2 halfSize = rect.zw * 0.5;
    return sdRoundedBox(p - rect.xy - halfSize, halfSize, min(radius, min(halfSize.x, halfSize.y)));
}

float cardDistance(vec2 p, vec4 rect, vec4 radii) {
    if (rect.z <= 0.5 || rect.w <= 0.5) return 100000.0;
    vec2 halfSize = rect.zw * 0.5;
    return sdRoundedBoxCorners(p - rect.xy - halfSize, halfSize, radii);
}

float edgeCurve(vec2 uv, float body, float radius) {
    // Rounded desktop quadrant: its circular arc is tangent to the bar at u=radius.
    // Extending inside the body keeps the exact union free of an internal zero seam.
    vec2 q = vec2(radius, body + radius) - uv;
    float desktop = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
    return max(-desktop, uv.x - radius);
}

float islandDistance(vec2 p, vec4 rect, float body, float alongLength) {
    if (rect.z <= 0.5 || rect.w <= 0.5) return 100000.0;
    bool vertical = barMeta.x < 1.5;
    float span = vertical ? rect.w : rect.z;
    float radius = min(barStyle.z, min(max(0.0, body - barStyle.y) * 0.5, span * 0.5));
    // Extend the exterior beyond the monitor so only desktop-facing corners round.
    if (barMeta.x < 0.5) { rect.x -= radius; rect.z += radius; }
    else if (barMeta.x < 1.5) rect.z += radius;
    else if (barMeta.x < 2.5) { rect.y -= radius; rect.w += radius; }
    else rect.w += radius;
    float start = vertical ? rect.y : rect.x;
    float end = start + (vertical ? rect.w : rect.z);
    if (start < 0.5) {
        if (vertical) { rect.y -= radius; rect.w += radius; }
        else { rect.x -= radius; rect.z += radius; }
    }
    if (end >= alongLength - 0.5) {
        if (vertical) rect.w += radius;
        else rect.z += radius;
    }
    return cardDistance(p, rect, radius);
}

// Helper: liquid-merge a panel from any of the 4 screen edges (edgeId: 0=L, 1=R, 2=T, 3=B)
// rect = (centerAlongEdge, width, height, radius)
float mergeFromEdge(float dSolid, vec2 p, vec4 rect, float edgeId, float kScale, float contactTolerance, vec4 limits) {
    if (rect.y <= 0.5 || rect.z <= 0.5) return dSolid;
    float pad = 32.0;

    if (edgeId < 0.5) {
        // LEFT edge -> melts rightward from edges.x
        float topY = rect.x - rect.z * 0.5;
        float botY = rect.x + rect.z * 0.5;
        float padTop = (topY <= edges.y + contactTolerance) ? pad : 0.0;
        float padBot = (botY >= (resolution.y - edges.w) - contactTolerance) ? pad : 0.0;
        float y0 = topY - padTop;
        float y1 = botY + padBot;
        float hw = (rect.y + pad) * 0.5;
        float hh = (y1 - y0) * 0.5;
        vec2 c = vec2(edges.x - pad + hw, (y0 + y1) * 0.5);
        float rad = min(rect.w, min(hw, hh));
        vec4 radii = vec4(0.0, padTop > 0.0 ? 0.0 : rad, padBot > 0.0 ? 0.0 : rad, 0.0);
        float d = sdRoundedBoxCorners(p - c, vec2(hw, hh), min(radii, limits));
        float activeK = (filletK * kScale) * clamp(rect.y / 22.0, 0.0, 1.0);
        return smin(dSolid, d, activeK);
    } else if (edgeId < 1.5) {
        // RIGHT edge -> melts leftward from resolution.x - edges.z
        float topY = rect.x - rect.z * 0.5;
        float botY = rect.x + rect.z * 0.5;
        float padTop = (topY <= edges.y + contactTolerance) ? pad : 0.0;
        float padBot = (botY >= (resolution.y - edges.w) - contactTolerance) ? pad : 0.0;
        float y0 = topY - padTop;
        float y1 = botY + padBot;
        float hw = (rect.y + pad) * 0.5;
        float hh = (y1 - y0) * 0.5;
        vec2 c = vec2((resolution.x - edges.z) + pad - hw, (y0 + y1) * 0.5);
        float rad = min(rect.w, min(hw, hh));
        vec4 radii = vec4(padTop > 0.0 ? 0.0 : rad, 0.0, 0.0, padBot > 0.0 ? 0.0 : rad);
        float d = sdRoundedBoxCorners(p - c, vec2(hw, hh), min(radii, limits));
        float activeK = (filletK * kScale) * clamp(rect.y / 22.0, 0.0, 1.0);
        return smin(dSolid, d, activeK);
    } else if (edgeId < 2.5) {
        // TOP edge -> melts downward from edges.y
        float leftX = rect.x - rect.y * 0.5;
        float rightX = rect.x + rect.y * 0.5;
        float padLeft = (leftX <= edges.x + contactTolerance) ? pad : 0.0;
        float padRight = (rightX >= (resolution.x - edges.z) - contactTolerance) ? pad : 0.0;
        float x0 = leftX - padLeft;
        float x1 = rightX + padRight;
        float hw = (x1 - x0) * 0.5;
        float hh = (rect.z + pad) * 0.5;
        vec2 c = vec2((x0 + x1) * 0.5, edges.y - pad + hh);
        float rad = min(rect.w, min(hw, hh));
        vec4 radii = vec4(0.0, 0.0, padRight > 0.0 ? 0.0 : rad, padLeft > 0.0 ? 0.0 : rad);
        float d = sdRoundedBoxCorners(p - c, vec2(hw, hh), min(radii, limits));
        float activeK = (filletK * kScale) * clamp(rect.z / 22.0, 0.0, 1.0);
        return smin(dSolid, d, activeK);
    } else {
        // BOTTOM edge -> melts upward from resolution.y - edges.w
        float leftX = rect.x - rect.y * 0.5;
        float rightX = rect.x + rect.y * 0.5;
        float padLeft = (leftX <= edges.x + contactTolerance) ? pad : 0.0;
        float padRight = (rightX >= (resolution.x - edges.z) - contactTolerance) ? pad : 0.0;
        float x0 = leftX - padLeft;
        float x1 = rightX + padRight;
        float hw = (x1 - x0) * 0.5;
        float hh = (rect.z + pad) * 0.5;
        vec2 c = vec2((x0 + x1) * 0.5, (resolution.y - edges.w) + pad - hh);
        float rad = min(rect.w, min(hw, hh));
        vec4 radii = vec4(padLeft > 0.0 ? 0.0 : rad, padRight > 0.0 ? 0.0 : rad, 0.0, 0.0);
        float d = sdRoundedBoxCorners(p - c, vec2(hw, hh), min(radii, limits));
        float activeK = (filletK * kScale) * clamp(rect.z / 22.0, 0.0, 1.0);
        return smin(dSolid, d, activeK);
    }
}

float mergeSurface(float dSolid, vec2 p, vec4 rect, vec4 radii, float preferredEdge, float kScale) {
    if (rect.z <= 0.5 || rect.w <= 0.5) return dSolid;
    vec4 gaps = vec4(rect.x - edges.x, (resolution.x - edges.z) - rect.x - rect.z,
                     rect.y - edges.y, (resolution.y - edges.w) - rect.y - rect.w);
    int attachment = -1;
    int preferred = int(preferredEdge);
    if (preferredEdge >= 0.0 && abs(gaps[preferred]) <= 1.0) attachment = preferred;
    else {
        for (int i = 0; i < 4; ++i) {
            if (abs(gaps[i]) <= 1.0) { attachment = i; break; }
        }
    }
    if (attachment < 0) return smin(dSolid, cardDistance(p, rect, radii), filletK * kScale);

    float radius = max(max(radii.x, radii.y), max(radii.z, radii.w));
    float center = attachment < 2 ? rect.y + rect.w * 0.5 : rect.x + rect.z * 0.5;
    // mergeFromEdge always takes physical axes (width,height), including side drawers.
    return mergeFromEdge(dSolid, p, vec4(center, rect.z, rect.w, radius), float(attachment), kScale, 1.0, radii);
}

void main() {
    vec2 p = qt_TexCoord0 * resolution;

    // 1. Inner desktop viewport rounded rectangle
    //    Any absent edge (<= 0.5px) is pushed outside screen bounds so ZERO stray corner triangles appear!
    vec4 baseEdges = edges;
    if (barStyle.x > 0.5) {
        if (barMeta.x < 0.5) baseEdges.x = 0.0;
        else if (barMeta.x < 1.5) baseEdges.z = 0.0;
        else if (barMeta.x < 2.5) baseEdges.y = 0.0;
        else baseEdges.w = 0.0;
    }
    float rBase = max(innerRadius, 0.0);
    float ext = rBase + 32.0;
    vec2 boxMin = vec2(
        (baseEdges.x > 0.5) ? baseEdges.x : -ext,
        (baseEdges.y > 0.5) ? baseEdges.y : -ext
    );
    vec2 boxMax = vec2(
        (baseEdges.z > 0.5) ? (resolution.x - baseEdges.z) : (resolution.x + ext),
        (baseEdges.w > 0.5) ? (resolution.y - baseEdges.w) : (resolution.y + ext)
    );
    vec2 boxHalf = max((boxMax - boxMin) * 0.5, vec2(1.0));
    vec2 boxCenter = (boxMin + boxMax) * 0.5;
    float r = min(rBase, min(boxHalf.x, boxHalf.y));

    float dSolid = -sdRoundedBox(p - boxCenter, boxHalf, r);

    bool vertical = barMeta.x < 1.5;
    float along = vertical ? p.y : p.x;
    float lengthAlong = vertical ? resolution.y : resolution.x;
    float inward = barMeta.x < 0.5 ? p.x : (barMeta.x < 1.5 ? resolution.x - p.x : (barMeta.x < 2.5 ? p.y : resolution.y - p.y));
    float body = barMeta.x < 0.5 ? edges.x : (barMeta.x < 1.5 ? edges.z : (barMeta.x < 2.5 ? edges.y : edges.w));
    if (barStyle.x > 0.5) {
        float rail = min(barStyle.y, body);
        if (rail > 0.5) dSolid = min(dSolid, inward - rail);
        dSolid = smin(dSolid, islandDistance(p, group0, body, lengthAlong), min(barStyle.z, 8.0));
        dSolid = smin(dSolid, islandDistance(p, group1, body, lengthAlong), min(barStyle.z, 8.0));
        dSolid = smin(dSolid, islandDistance(p, group2, body, lengthAlong), min(barStyle.z, 8.0));
    }
    if (barStyle.w > 0.5) {
        bool startFilled = barStyle.x < 0.5 || barStyle.y > 0.5
            || (group0.z > 0.5 && (vertical ? group0.y : group0.x) < 0.5);
        bool endFilled = barStyle.x < 0.5 || barStyle.y > 0.5
            || (group2.z > 0.5 && (vertical ? group2.y + group2.w : group2.x + group2.z) >= lengthAlong - 0.5);
        float startEdge = vertical ? edges.y : edges.x;
        float endEdge = vertical ? edges.w : edges.z;
        // Existing perpendicular borders already contain the viewport's rounded corner.
        if (startFilled && startEdge <= 0.5)
            dSolid = min(dSolid, edgeCurve(vec2(along, inward), body, barStyle.w));
        if (endFilled && endEdge <= 0.5)
            dSolid = min(dSolid, edgeCurve(vec2(lengthAlong - along, inward), body, barStyle.w));
    }

    // 2. Dashboard Drawer melting from `barMeta.y` (Top / Bottom / Left / Right)
    dSolid = mergeFromEdge(dSolid, p, drawerRect, barMeta.y, 1.0, 8.0, drawerLimits);

    dSolid = mergeSurface(dSolid, p, launcherRect, launcherRadii, barMeta.w, 1.0);
    dSolid = mergeSurface(dSolid, p, launchpadRect, launchpadRadii, barMeta.z, 1.0);

    // 4. OSD follows the same obstacle-free rectangle as its content window.
    dSolid = mergeSurface(dSolid, p, osdRect, osdRadii, osdEdge, 0.90);

    // 5. Bar-merged Side Popout (Clock / Controls / Tray / Notifs / Power) melting from `barMeta.x`
    dSolid = mergeFromEdge(dSolid, p, leftPopoutRect, barMeta.x, 1.0, 8.0, popoutLimits);

    float dBase = dSolid;
    dSolid = mergeSurface(dSolid, p, notifRect, notifRadii, -1.0, 1.0);
    float mask = surfaceCoverage(dSolid);
    float baseMask = surfaceCoverage(dBase);
    mask = mix(baseMask, mask, clamp(notifOpacity, 0.0, 1.0));
    float rim = (1.0 - smoothstep(0.0, 1.35, abs(dSolid))) * mask;

    // Unpremultiply Qt color uniforms before mixing, then premultiply once at output.
    vec3 rgb = mix(fillColor.rgb / max(fillColor.a, 0.0001),
                   rimColor.rgb / max(rimColor.a, 0.0001), rim * rimColor.a);
    float alpha = fillColor.a * mask * qt_Opacity;
    // Content windows own their cards; only the liquid shoulders remain in this window.
    float localAlpha = 1.0;
    localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, drawerCardRect, drawerRadii));
    localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, popoutCardRect, popoutRadii));
    localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, launcherRect, launcherRadii));
    localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, launchpadRect, launchpadRadii));
    localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, osdRect, osdRadii));
    if (notifOpacity > 0.0 && notifRect.z > 0.5 && notifRect.w > 0.5) {
        localAlpha *= 1.0 - surfaceCoverage(cardDistance(p, notifRect, notifRadii))
            * clamp(notifOpacity, 0.0, 1.0);
    }
    float cardAlpha = fillColor.a * (1.0 - localAlpha) * qt_Opacity;
    alpha = max(0.0, (alpha - cardAlpha) / max(1.0 - cardAlpha, 0.0001));

    fragColor = vec4(rgb * alpha, alpha);
}
