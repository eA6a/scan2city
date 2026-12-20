// MPT3D tiles in a MapLibre Metal render pass. Same maths as the GL ES shaders in
// android/mpt-maplibre/src/main/cpp/mpt_layer.cpp and src/mpt/gpu.ts on the web.
// Vertex data is read straight from the decoded tile buffers (no vertex descriptor), so one
// pipeline handles layers with or without normals / uvs / colours / classes.
#include <metal_stdlib>
using namespace metal;

struct Uniforms {
    float4x4 mvp;          // map MVP * translate(offset) * scale(scale)
    float4 baseColor;      // linear
    float4 emissive;       // xyz
    float4 lightDir;       // xyz, towards the light, tileset frame
    float alphaCutoff;     // < 0: off
    float pointSize;
    uint mode;             // 0 mesh, 1 points
    uint flags;            // 1 normals, 2 uvs, 4 colours, 8 class, 16 class colours, 32 texture
    uint colorComponents;  // 3 or 4
    uint pad0, pad1, pad2;
    float4 classColors[20];
};

struct VOut {
    float4 position [[position]];
    float pointSize [[point_size]];
    float3 normal;
    float2 uv;
    float4 color;
};

static float3 toLinear(float3 c) { return pow(c, float3(2.2)); }

vertex VOut mpt_vertex(uint vid [[vertex_id]],
                       constant Uniforms& u [[buffer(0)]],
                       device const ushort* positions [[buffer(1)]],
                       device const short* normals [[buffer(2)]],
                       device const float2* uvs [[buffer(3)]],
                       device const uchar* colors [[buffer(4)]],
                       device const uchar* classes [[buffer(5)]]) {
    VOut o;
    float3 p = float3(positions[vid * 3], positions[vid * 3 + 1], positions[vid * 3 + 2]) / 65535.0;
    o.position = u.mvp * float4(p, 1.0);
    o.pointSize = u.pointSize;
    o.normal = (u.flags & 1) ? float3(normals[vid * 3], normals[vid * 3 + 1], normals[vid * 3 + 2]) / 32767.0 : float3(0, 1, 0);
    o.uv = (u.flags & 2) ? uvs[vid] : float2(0);
    o.color = float4(1);
    if (u.flags & 4) {
        uint b = vid * u.colorComponents;
        float4 c = float4(colors[b], colors[b + 1], colors[b + 2], u.colorComponents == 4 ? colors[b + 3] : 255) / 255.0;
        o.color = float4(toLinear(c.rgb), c.a);
    }
    if (u.mode == 1 && (u.flags & 16) && (u.flags & 8))
        o.color = float4(toLinear(u.classColors[min(uint(classes[vid]), 19u)].rgb), 1.0);
    return o;
}

fragment float4 mpt_fragment(VOut in [[stage_in]],
                             constant Uniforms& u [[buffer(0)]],
                             texture2d<float> tex [[texture(0)]],
                             sampler smp [[sampler(0)]]) {
    float4 c = in.color;
    if (u.mode == 0) {
        c *= u.baseColor;
        if (u.flags & 32) c *= tex.sample(smp, in.uv);  // sRGB texture: sampled linear
        if (c.a < u.alphaCutoff) discard_fragment();
        float light = 0.45 + 0.55 * abs(dot(normalize(in.normal), u.lightDir.xyz));
        c.rgb = c.rgb * light + u.emissive.xyz;
    }
    return float4(pow(c.rgb, float3(1.0 / 2.2)), c.a);
}
