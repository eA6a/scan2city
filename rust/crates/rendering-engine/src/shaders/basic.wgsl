struct Uniforms {
    view_proj: mat4x4<f32>,
    screen_size: vec2<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) feature_id: u32,
    @location(5) quality: u32,
    @location(6) layer_id: u32,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) feature_id: u32,
}

@vertex
fn vs_main(vertex: VertexInput) -> VertexOutput {
    let clip_pos = uniforms.view_proj * vec4<f32>(vertex.position, 1.0);
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.color = vertex.color;
    output.uv = vertex.uv;
    output.normal = vertex.normal;
    output.feature_id = vertex.feature_id;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Simple color output with basic lighting
    let light_dir = normalize(vec3<f32>(0.5, 1.0, 0.3));
    let normal = normalize(input.normal);
    let diffuse = max(dot(normal, light_dir), 0.0);
    
    let base_color = input.color.rgb;
    let lit_color = base_color * (0.3 + 0.7 * diffuse);
    
    return vec4<f32>(lit_color, input.color.a);
}