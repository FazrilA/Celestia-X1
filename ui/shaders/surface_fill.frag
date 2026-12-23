#version 440
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;
layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 fillColor;
    vec2 size;
    vec4 rect0;
    vec4 rect1;
    vec4 rect2;
    vec4 rect3;
    vec4 rect4;
    vec4 radii0;
    vec4 radii1;
    vec4 radii2;
    vec4 radii3;
    vec4 radii4;
    vec4 opacities;
    float opacity4;
};
#include "surface_sdf.glsl"

float coverage(vec2 p, vec4 rect, vec4 radii) {
    if (rect.z <= 0.5 || rect.w <= 0.5) return 0.0;
    vec2 halfSize = rect.zw * 0.5;
    return surfaceCoverage(sdRoundedBoxCorners(p - rect.xy - halfSize, halfSize, radii));
}

void main() {
    vec2 p = qt_TexCoord0 * size;
    float uncovered = 1.0;
    uncovered *= 1.0 - coverage(p, rect0, radii0) * opacities.x;
    uncovered *= 1.0 - coverage(p, rect1, radii1) * opacities.y;
    uncovered *= 1.0 - coverage(p, rect2, radii2) * opacities.z;
    uncovered *= 1.0 - coverage(p, rect3, radii3) * opacities.w;
    uncovered *= 1.0 - coverage(p, rect4, radii4) * opacity4;
    float aboveAlpha = fillColor.a * (1.0 - uncovered);
    float alpha = max(0.0, (fillColor.a - aboveAlpha) / max(1.0 - aboveAlpha, 0.0001)) * qt_Opacity;
    // Qt supplies color uniforms premultiplied; replace their alpha instead of applying it twice.
    fragColor = vec4(fillColor.rgb * (alpha / max(fillColor.a, 0.0001)), alpha);
}
