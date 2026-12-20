// Shared push constants of the Vulkan MPT3D pipelines (mpt.vert / mpt.frag). 112 bytes.
layout(push_constant) uniform Push {
    mat4 mvp;           // layer box -> Vulkan clip space (pre-rotation and y flip folded in)
    vec4 baseColor;     // linear
    vec4 emissiveCutoff;// xyz emissive (linear), w alpha cutoff (< 0: none)
    // x: bits 0-7 mode (0 mesh, 1 points), 8 class colours, 9 texture, 10 rgb colours (alpha 1),
    //    12-13 wrap S, 14-15 wrap T (0 repeat, 1 clamp, 2 mirror), 16-23 mip levels
    // y: point size in pixels (float bits)
    // z: texture size (w | h << 16) for meshes, viewport size for points
    uvec4 info;
} pc;
