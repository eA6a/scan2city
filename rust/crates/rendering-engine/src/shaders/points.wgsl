// Point-cloud shader: each point is an instance expanded to a screen-space quad
// (6 vertices, no index buffer), so point size is independent of the backend's
// 1-pixel PointList limit.
struct Uniforms {
    view_proj: mat4x4<f32>,
    screen_size: vec2<f32>,
    point_size: f32,   // pixels (Uniforms::_padding[0] on the Rust side)
    _pad: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct PointInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, p: PointInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let c = corners[vi];
    var clip = uniforms.view_proj * vec4<f32>(p.position, 1.0);
    let size = max(uniforms.point_size, 1.0);
    // Offset in NDC, multiplied by w so it survives the perspective divide.
    clip = vec4<f32>(clip.xy + c * size / uniforms.screen_size * clip.w, clip.zw);

    var out: VertexOutput;
    out.position = clip;
    out.color = p.color;
    out.local = c;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Round points: discard the quad's corners.
    if (dot(in.local, in.local) > 1.0) {
        discard;
    }
    return vec4<f32>(in.color.rgb, 1.0);
}
