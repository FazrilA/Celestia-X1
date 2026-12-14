float sdRoundedBox(vec2 p, vec2 b, float radius) {
    float r = clamp(radius, 0.0, min(b.x, b.y));
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

float sdRoundedBoxCorners(vec2 p, vec2 b, vec4 radii) {
    float r = p.x < 0.0
        ? (p.y < 0.0 ? radii.x : radii.w)
        : (p.y < 0.0 ? radii.y : radii.z);
    return sdRoundedBox(p, b, r);
}

float surfaceCoverage(float distance) {
    // Derivatives are in physical framebuffer pixels, including fractional DPI.
    float aa = max(fwidth(distance) * 0.5, 0.0001);
    return 1.0 - smoothstep(-aa, aa, distance);
}
