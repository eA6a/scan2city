// Normal rendering shader for SSAO

struct Uniforms {
    view_proj: mat4x4<f32>,
    _padding: vec3<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct InstanceData {
    model: mat4x4<f32>,
    normal_matrix: mat3x3<f32>,
    color: vec4<f32>,
    feature_id: u32,
    layer_id: u32,
    flags: u32,
    _pad: u32,
}

@group(0) @binding(1) var<storage, read> instances: array<InstanceData>;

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
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

@vertex
fn vs_main(vertex: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = uniforms.view_proj * vec4<f32>(vertex.position, 1.0);
    output.world_pos = vertex.position;
    output.normal = vertex.normal;
    return output;
}

@vertex
fn vs_main_instanced(
    @builtin(instance_index) instance_index: u32,
    vertex: VertexInput,
) -> VertexOutput {
    let instance = instances[instance_index];
    
    let world_pos = (instance.model * vec4<f32>(vertex.position, 1.0)).xyz;
    let world_normal = normalize(instance.normal_matrix * vertex.normal);
    let clip_pos = uniforms.view_proj * vec4<f32>(world_pos, 1.0);
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.world_pos = world_pos;
    output.normal = world_normal;
    
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Output normal in view space, encoded to [0, 1] range
    let n = normalize(input.normal);
    return vec4<f32>(n * 0.5 + 0.5, 1.0);
}