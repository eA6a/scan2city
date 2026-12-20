// Vignette shader - darkens corners of the screen

struct Uniforms {
    intensity: f32,
    smoothness: f32,
    roundness: f32,
    _pad: f32,
    color: vec3<f32>,
    _pad2: f32,
    center: vec2<f32>,
    aspect: vec2<f32>,
}

@group(0) @binding(0) var<uniform> vignette: Uniforms;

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
    let color = textureSample(scene_texture, scene_sampler, uv);
    
    // Calculate distance from center
    let center = vignette.center;
    let aspect = vignette.aspect;
    
    // Adjust UV for aspect ratio
    let adjusted_uv = (uv - center) * aspect;
    let dist = length(adjusted_uv);
    
    // Vignette falloff
    let vignette_amount = 1.0 - smoothstep(
        1.0 - vignette.smoothness,
        1.0 + vignette.smoothness,
        dist * vignette.roundness
    );
    
    // Apply vignette
    let vignette_color = vec3<f32>(vignette.color.r, vignette.color.g, vignette.color.b);
    let result = mix(color.rgb, vignette_color, vignette_amount * vignette.intensity);
    
    return vec4<f32>(result, color.a);
}