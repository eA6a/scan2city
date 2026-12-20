#version 450
#extension GL_GOOGLE_include_directive : require
#include "mpt.glsl"

// Textures are uniform texel buffers (R8G8B8A8_UNORM, sRGB data, mip chain packed level after
// level): the custom layer gets no queue to copy into images, so filtering, wrapping and mip
// selection are done here.
layout(set = 0, binding = 0) uniform samplerBuffer u_texture;

layout(location = 0) in vec3 v_normal;
layout(location = 1) in vec2 v_uv;
layout(location = 2) in vec4 v_color;
layout(location = 0) out vec4 frag;

const vec3 LIGHT_DIR = vec3(0.38, 0.83, 0.41);  // towards the light, tileset frame (normalised below)

float wrapCoord(float t, uint mode) {
    if (mode == 1u) return clamp(t, 0.0, 1.0);
    if (mode == 2u) { float m = mod(t, 2.0); return m > 1.0 ? 2.0 - m : m; }
    return fract(t);
}

int wrapTexel(int i, int n, uint mode) {
    if (mode == 1u) return clamp(i, 0, n - 1);
    if (mode == 2u) { int m = ((i % (2 * n)) + 2 * n) % (2 * n); return m < n ? m : 2 * n - 1 - m; }
    return ((i % n) + n) % n;
}

vec4 texel(int base, ivec2 p, ivec2 size, uint ws, uint wt) {
    int x = wrapTexel(p.x, size.x, ws), y = wrapTexel(p.y, size.y, wt);
    vec4 c = texelFetch(u_texture, base + y * size.x + x);
    return vec4(pow(c.rgb, vec3(2.2)), c.a);  // sRGB -> linear before filtering
}

vec4 sampleTexture(vec2 uv) {
    uint ws = (pc.info.x >> 12) & 3u, wt = (pc.info.x >> 14) & 3u;
    int levels = max(int((pc.info.x >> 16) & 0xFFu), 1);
    ivec2 size0 = ivec2(int(pc.info.z & 0xFFFFu), int(pc.info.z >> 16));
    // level from the screen-space footprint of one texel
    vec2 d = max(abs(dFdx(uv)), abs(dFdy(uv))) * vec2(size0);
    int level = clamp(int(floor(log2(max(max(d.x, d.y), 1.0)))), 0, levels - 1);
    int base = 0;
    ivec2 size = size0;
    for (int i = 0; i < level; i++) {
        base += size.x * size.y;
        size = max(size / 2, ivec2(1));
    }
    vec2 p = vec2(wrapCoord(uv.x, ws), wrapCoord(uv.y, wt)) * vec2(size) - 0.5;
    ivec2 i0 = ivec2(floor(p));
    vec2 f = p - vec2(i0);
    vec4 a = mix(texel(base, i0, size, ws, wt), texel(base, i0 + ivec2(1, 0), size, ws, wt), f.x);
    vec4 b = mix(texel(base, i0 + ivec2(0, 1), size, ws, wt), texel(base, i0 + ivec2(1, 1), size, ws, wt), f.x);
    return mix(a, b, f.y);
}

void main() {
    vec4 c = v_color;
    if ((pc.info.x & 0xFFu) == 1u) {
        if (dot(v_uv, v_uv) > 1.0) discard;  // round points
    } else {
        c *= pc.baseColor;
        if ((pc.info.x & (1u << 9)) != 0u) c *= sampleTexture(v_uv);
        if (c.a < pc.emissiveCutoff.w) discard;
        vec3 n = normalize(v_normal);
        float light = 0.45 + 0.55 * abs(dot(n, normalize(LIGHT_DIR)));  // abs: double-sided
        c.rgb = c.rgb * light + pc.emissiveCutoff.xyz;
    }
    frag = vec4(pow(max(c.rgb, vec3(0.0)), vec3(1.0 / 2.2)), c.a);
}
