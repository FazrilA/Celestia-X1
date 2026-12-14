#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 resolution;
    float progress;
    float mode; // 0=crossfade, 1=fade, 2=slide, 3=slide_top, 4=zoom, 5=circle, 6=diamond, 7=split
};

layout(binding = 1) uniform sampler2D fromTex;
layout(binding = 2) uniform sampler2D toTex;

void main() {
    vec2 uv = qt_TexCoord0;
    float p = clamp(progress, 0.0, 1.0);
    float aspect = resolution.x / max(resolution.y, 1.0);
    int m = int(mode + 0.5);

    vec4 col = vec4(0.0);

    if (m == 0) {
        // Crossfade
        vec4 a = texture(fromTex, uv);
        vec4 b = texture(toTex, uv);
        col = mix(a, b, p);
    } else if (m == 1) {
        // Fade through subtle dip
        vec4 a = texture(fromTex, uv);
        vec4 b = texture(toTex, uv);
        float aW = clamp(1.0 - p * 2.0, 0.0, 1.0);
        float bW = clamp((p - 0.35) / 0.65, 0.0, 1.0);
        col = a * aW + b * bW;
        col.a = 1.0;
    } else if (m == 2) {
        // Slide Right -> Left
        float splitX = 1.0 - p;
        if (uv.x >= splitX) {
            col = texture(toTex, vec2(uv.x - splitX, uv.y));
        } else {
            col = texture(fromTex, vec2(uv.x + p * 0.28, uv.y));
        }
    } else if (m == 3) {
        // Slide Top -> Bottom (YASB slide_top)
        if (uv.y <= p) {
            col = texture(toTex, vec2(uv.x, uv.y + (1.0 - p)));
        } else {
            col = texture(fromTex, vec2(uv.x, uv.y - p * 0.22));
        }
    } else if (m == 4) {
        // Cinematic Zoom
        vec2 zUv = (uv - 0.5) / mix(1.14, 1.0, p) + 0.5;
        vec4 a = texture(fromTex, uv);
        vec4 b = texture(toTex, clamp(zUv, 0.0, 1.0));
        col = mix(a, b, smoothstep(0.0, 1.0, p));
    } else if (m == 5) {
        // Circle Radial Iris from center (YASB circle)
        vec2 d = (uv - 0.5) * vec2(aspect, 1.0);
        float dist = length(d);
        float maxR = length(vec2(0.5 * aspect, 0.5)) + 0.06;
        float curR = p * maxR;
        float mask = 1.0 - smoothstep(curR - 0.035, curR + 0.015, dist);
        col = mix(texture(fromTex, uv), texture(toTex, uv), mask);
    } else if (m == 6) {
        // Diamond Expand from center (YASB diamond)
        vec2 d = abs(uv - 0.5) * vec2(aspect, 1.0);
        float dist = d.x + d.y;
        float maxD = 0.5 * aspect + 0.5 + 0.08;
        float curD = p * maxD;
        float mask = 1.0 - smoothstep(curD - 0.04, curD + 0.015, dist);
        col = mix(texture(fromTex, uv), texture(toTex, uv), mask);
    } else {
        // Split Curtains from center (YASB split)
        float dist = abs(uv.x - 0.5);
        float curD = p * 0.54;
        float mask = 1.0 - smoothstep(curD - 0.025, curD + 0.01, dist);
        col = mix(texture(fromTex, uv), texture(toTex, uv), mask);
    }

    fragColor = vec4(col.rgb, 1.0) * qt_Opacity;
}
