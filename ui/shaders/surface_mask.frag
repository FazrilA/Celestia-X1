#version 440
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    vec4 radii;
};

layout(binding = 1) uniform sampler2D source;

#include "surface_sdf.glsl"

void main() {
    vec2 halfSize = max(size * 0.5, vec2(0.0001));
    float d = sdRoundedBoxCorners((qt_TexCoord0 - 0.5) * size, halfSize, radii);
    fragColor = texture(source, qt_TexCoord0) * (surfaceCoverage(d) * qt_Opacity);
}
