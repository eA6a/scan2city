// Tonemapping fragment shader with multiple operators

struct Uniforms {
    exposure: f32,
    gamma: f32,
    white_point: f32,
    _pad: f32,
}

@group(0) @binding(0) var<uniform> tonemap: Uniforms;

@group(0) @binding(1) var hdr_texture: texture_2d<f32>;
@group(0) @binding(2) var hdr_sampler: sampler;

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

fn aces_tonemap(color: vec3<f32>) -> vec3<f32> {
    // ACES approximation
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    
    let numerator = color * (a * color + b);
    let denominator = color * (c * color + d) + e;
    return numerator / denominator;
}

fn reinhard_tonemap(color: vec3<f32>, white_point: f32) -> vec3<f32> {
    let exposed = color * tonemap.exposure;
    let num = exposed * (1.0 + exposed / (white_point * white_point));
    let denom = 1.0 + exposed;
    return num / denom;
}

fn uncharted2_tonemap(color: vec3<f32>) -> vec3<f32> {
    // Uncharted 2 filmic tonemap
    let x = max(vec3<f32>(0.0), color * tonemap.exposure - 0.004);
    let numerator = x * (6.2 * color + 0.5);
    let denominator = x * (6.2 * color + 1.7) + 0.06;
    return numerator / denominator;
}

fn aces_fitted(color: vec3<f32>) -> vec3<f32> {
    // ACES fitted from Stephen Hill
    let a = color * 0.6;
    let b = color * 0.6 + 0.0245786;
    let c = color * 0.6 + 0.3;
    let numerator = a * (a + 0.0245786);
    let denominator = b * (c + 0.0245786) + 0.57;
    return numerator / denominator;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let color = textureSample(hdr_texture, hdr_sampler, uv).rgb;
    
    // Apply exposure
    let exposed = color * tonemap.exposure;
    
    // Apply tonemapping (ACES fitted)
    let tonemapped = aces_fitted(exposed);
    
    // Apply gamma correction
    let gamma_corrected = pow(tonemapped, vec3<f32>(1.0 / tonemap.gamma));
    
    // Clamp to [0, 1]
    let final_color = clamp(gamma_corrected, vec3<f32>(0.0), vec3<f32>(1.0));
    
    return vec4<f32>(final_color, 1.0);
}