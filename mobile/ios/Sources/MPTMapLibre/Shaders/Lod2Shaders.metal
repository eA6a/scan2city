// LoD2 roofs and walls in a MapLibre Metal render pass. Same shading as the web layer
// (src/map/lod2/lod2Layer.ts) and the Android GL ES backend (lod2_gl.cpp): colours come from a
// per-tile RGBA8 table (premultiplied, alpha 0 = filtered out) by feature index and surface.
#include <metal_stdlib>
using namespace metal;

/// mpt-lod2 vertex, 20 bytes (MPT_LOD2_VERTEX_STRIDE): tile-local metres (x east, y north, z up),
/// snorm8 normal, surface (0 wall, 1 roof), feature index.
struct Lod2Vertex {
    packed_float3 pos;
    char4 nrmSurface;
    uint feature;
};

struct Lod2Uniforms {
    float4x4 mvp;   // mpt_lod2_tile_mvp: heights already scaled
    float4 sun;     // xyz, towards the sun, map frame
};

struct Lod2Out {
    float4 position [[position]];
    float3 normal;
    float4 color;
};

constant uint kTableWidth = 256;

vertex Lod2Out lod2_vertex(uint vid [[vertex_id]],
                           const device Lod2Vertex* verts [[buffer(1)]],
                           constant Lod2Uniforms& u [[buffer(0)]],
                           texture2d<float, access::read> table [[texture(0)]]) {
    Lod2Vertex v = verts[vid];
    Lod2Out o;
    o.position = u.mvp * float4(float3(v.pos), 1.0);
    o.normal = float3(v.nrmSurface.xyz) / 127.0;
    uint surface = uint(uchar(v.nrmSurface.w));
    o.color = table.read(uint2(v.feature % kTableWidth, (v.feature / kTableWidth) * 2 + surface));
    return o;
}

fragment float4 lod2_fragment(Lod2Out in [[stage_in]], constant Lod2Uniforms& u [[buffer(0)]]) {
    if (in.color.a < 0.004) discard_fragment();
    float3 n = normalize(in.normal);
    float lambert = max(dot(n, u.sun.xyz), 0.0);
    float sky = 0.5 + 0.5 * n.z;
    float3 c = in.color.rgb * (0.38 + 0.22 * sky + 0.55 * lambert);
    return float4(c * in.color.a, in.color.a);
}
