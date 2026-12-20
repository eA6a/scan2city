// Chromatic Aberration shader - simulates lens dispersion

struct Uniforms {
    intensity: f32,
    _pad: vec3<f32>,
    center: vec2<f32>,
    aspect: vec2<f32>,
}

@group(0) @binding(0) var<uniform> ca: Uniforms;

@group(0) @binding(1) var scene_texture: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(input.position, 0.0, 1.0);
    output.uv = input.uv;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let center = ca.center;
    let aspect = ca.aspect;
    
    // Calculate offset from center
    let offset = (uv - center) * aspect;
    let dist = length(offset);
    let dir = normalize(offset);
    
    // Chromatic aberration increases with distance from center
    // Red shifts outward, blue shifts inward
    let aberration = dist * ca.intensity;
    
    let red_uv = uv + dir * aberration * 1.0;
    let green_uv = uv;
    let blue_uv = uv - dir * aberration * 1.0;
    
    // Sample each channel at different UV coordinates
    let r = textureSample(scene_texture, scene_sampler, red_uv).r;
    let g = textureSample(scene_texture, scene_sampler, green_uv).g;
    let b = textureSample(scene_texture, scene_sampler, blue_uv).b;
    let a = textureSample(scene_texture, scene_sampler, uv).a;
    
    return vec4<f32>(r, g, b, a);
}