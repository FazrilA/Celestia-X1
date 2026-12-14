#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    float radius;
    vec2 uvScale;
    vec2 uvOffset;
};

layout(binding = 1) uniform sampler2D source;

float sdRoundedBox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

void main() {
    vec4 tex = texture(source, qt_TexCoord0 * uvScale + uvOffset);
    vec2 p = (qt_TexCoord0 - 0.5) * size;
    vec2 halfSz = max(size * 0.5, vec2(1.0));
    float r = clamp(radius, 0.0, min(halfSz.x, halfSz.y));
    float d = sdRoundedBox(p, halfSz, r);
    float aa = max(fwidth(d), 0.75);
    float mask = 1.0 - smoothstep(-aa, aa, d);
    fragColor = tex * (mask * qt_Opacity);
}
