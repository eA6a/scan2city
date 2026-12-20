// SSAO (Screen Space Ambient Occlusion) shader

struct Uniforms {
    proj_info: vec4<f32>,      // proj[0][0], proj[1][1], proj[2][2], proj[3][2]
    inv_proj_info: vec4<f32>,  // inverse projection info
    screen_size: vec2<f32>,
    inv_screen_size: vec2<f32>,
    radius: f32,
    bias: f32,
    power: f32,
    _pad: f32,
}

@group(0) @binding(0) var<uniform> ssao: Uniforms;

@group(0) @binding(1) var depth_texture: texture_depth_2d;
@group(0) @binding(2) var depth_sampler: sampler_comparison;
@group(0) @binding(3) var normal_texture: texture_2d<f32>;
@group(0) @binding(4) var normal_sampler: sampler;
@group(0) @binding(5) var noise_texture: texture_2d<f32>;
@group(0) @binding(6) var noise_sampler: sampler;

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

fn reconstruct_position(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    // Reconstruct view-space position from depth
    let clip = vec4<f32>(uv * 2.0 - 1.0, depth, 1.0);
    let view = clip * ssao.proj_info + vec4<f32>(0.0, 0.0, ssao.inv_proj_info.z, ssao.inv_proj_info.w);
    return view.xyz / view.w;
}

fn reconstruct_normal(uv: vec2<f32>) -> vec3<f32> {
    let normal = textureSample(normal_texture, normal_sampler, uv).rgb;
    return normalize(normal * 2.0 - 1.0);
}

fn random_vec3(uv: vec2<f32>) -> vec3<f32> {
    let noise = textureSample(noise_texture, noise_sampler, uv * ssao.screen_size / 4.0).rgb;
    return normalize(noise * 2.0 - 1.0);
}

fn sample_hemisphere(normal: vec3<f32>, uv: vec2<f32>, i: u32) -> vec3<f32> {
    // Generate sample kernel (using rotation for distribution)
    let angle = f32(i) * 2.0 * 3.14159 / 16.0;
    let radius = f32(i) / 16.0;
    
    // Rotate around normal
    let tangent = normalize(cross(normal, vec3<f32>(0.0, 1.0, 0.0)));
    let bitangent = cross(normal, tangent);
    
    let sample = tangent * cos(angle) * radius + bitangent * sin(angle) * radius + normal * sqrt(1.0 - radius * radius);
    return normalize(sample);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let depth = textureSampleCompare(depth_texture, depth_sampler, uv, 0.0);
    
    // Skip if background (depth = 1.0)
    if (depth >= 1.0) {
        return vec4<f32>(1.0);
    }
    
    let position = reconstruct_position(uv, depth);
    let normal = reconstruct_normal(uv);
    let random = random_vec3(uv);
    
    // SSAO kernel samples
    let KERNEL_SIZE = 16u;
    var occlusion = 0.0;
    
    for (var i = 0u; i < KERNEL_SIZE; i++) {
        let sample_dir = sample_hemisphere(normal, uv, i);
        let sample_pos = position + sample_dir * ssao.radius;
        
        // Project sample position to screen space
        let proj = vec4<f32>(sample_pos, 1.0);
        let clip = proj * ssao.proj_info + vec4<f32>(0.0, 0.0, ssao.inv_proj_info.z, ssao.inv_proj_info.w);
        let sample_uv = clip.xy / clip.w * 0.5 + 0.5;
        
        if (sample_uv.x >= 0.0 && sample_uv.x <= 1.0 && sample_uv.y >= 0.0 && sample_uv.y <= 1.0) {
            let sample_depth = textureSampleCompare(depth_texture, depth_sampler, sample_uv, 0.0);
            let sample_pos_recon = reconstruct_position(sample_uv, sample_depth);
            
            let diff = sample_pos_recon - position;
            let dist = length(diff);
            
            if (dist < ssao.radius && sample_depth < depth - ssao.bias) {
                occlusion += 1.0;
            }
        }
    }
    
    occlusion = 1.0 - occlusion / f32(KERNEL_SIZE);
    occlusion = pow(occlusion, ssao.power);
    
    return vec4<f32>(vec3<f32>(occlusion), 1.0);
}