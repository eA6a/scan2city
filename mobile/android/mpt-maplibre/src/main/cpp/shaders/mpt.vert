#version 450
#extension GL_GOOGLE_include_directive : require
#include "mpt.glsl"

// Positions are u16 normalised to the layer box; 3-component attributes are split into 2 + 1
// because 3-component vertex formats are not guaranteed by Vulkan.
layout(location = 0) in vec2 a_pos_xy;
layout(location = 1) in float a_pos_z;
layout(location = 2) in vec2 a_normal_xy;
layout(location = 3) in float a_normal_z;
layout(location = 4) in vec2 a_uv;
layout(location = 5) in vec2 a_color_rg;
layout(location = 6) in vec2 a_color_ba;
layout(location = 7) in float a_class;  // R8_UNORM: class / 255

layout(location = 0) out vec3 v_normal;
layout(location = 1) out vec2 v_uv;
layout(location = 2) out vec4 v_color;

const vec3 CLASS_COLORS[20] = vec3[](
    vec3(0.6, 0.6, 0.6), vec3(0.6, 0.6, 0.6), vec3(0.66, 0.55, 0.4), vec3(0.55, 0.75, 0.4), vec3(0.35, 0.65, 0.3),
    vec3(0.2, 0.5, 0.2), vec3(0.85, 0.4, 0.35), vec3(0.9, 0.1, 0.9), vec3(0.6, 0.6, 0.6), vec3(0.3, 0.5, 0.9),
    vec3(0.55, 0.5, 0.45), vec3(0.4, 0.4, 0.45), vec3(0.6, 0.6, 0.6), vec3(0.9, 0.8, 0.3), vec3(0.9, 0.8, 0.3),
    vec3(0.7, 0.7, 0.75), vec3(0.9, 0.8, 0.3), vec3(0.7, 0.7, 0.7), vec3(0.9, 0.1, 0.9), vec3(0.6, 0.6, 0.6));

vec3 toLinear(vec3 c) { return pow(c, vec3(2.2)); }

void main() {
    uint mode = pc.info.x & 0xFFu;
    vec4 clip = pc.mvp * vec4(a_pos_xy, a_pos_z, 1.0);
    v_normal = vec3(a_normal_xy, a_normal_z);
    v_uv = a_uv;
    float alpha = (pc.info.x & (1u << 10)) != 0u ? 1.0 : a_color_ba.y;
    v_color = vec4(toLinear(vec3(a_color_rg, a_color_ba.x)), alpha);
    if (mode == 1u) {
        // points: one instance per point, a 4-vertex strip makes a screen-aligned quad
        // (point sprites larger than 1 px need the optional largePoints feature)
        if ((pc.info.x & (1u << 8)) != 0u) {
            int cls = int(clamp(floor(a_class * 255.0 + 0.5), 0.0, 19.0));
            v_color = vec4(toLinear(CLASS_COLORS[cls]), 1.0);
        }
        vec2 corner = vec2(float(gl_VertexIndex & 1), float(gl_VertexIndex >> 1)) * 2.0 - 1.0;
        vec2 viewport = max(vec2(float(pc.info.z & 0xFFFFu), float(pc.info.z >> 16)), vec2(1.0));
        clip.xy += corner * uintBitsToFloat(pc.info.y) / viewport * clip.w;
        v_uv = corner;
    }
    gl_Position = clip;
}
