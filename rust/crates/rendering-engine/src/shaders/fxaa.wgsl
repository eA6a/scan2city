// FXAA (Fast Approximate Anti-Aliasing) shader
// Based on the reference implementation by Timothy Lottes

struct Uniforms {
    screen_size: vec2<f32>,
    inv_screen_size: vec2<f32>,
    fxaa_quality_subpix: f32,
    fxaa_quality_edge_threshold: f32,
    fxaa_quality_edge_threshold_min: f32,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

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

fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.299, 0.587, 0.114));
}

fn fxaa_pixel(
    uv: vec2<f32>,
    texture: texture_2d<f32>,
    tex_sampler: sampler,
    inv_screen: vec2<f32>
) -> vec3<f32> {
    let fxaa_quality_subpix = 0.75;
    let fxaa_quality_edge_threshold = 0.166;
    let fxaa_quality_edge_threshold_min = 0.0833;
    
    let rgb_nw = textureSample(texture, tex_sampler, uv + vec2<f32>(-1.0, -1.0) * uniforms.inv_screen_size).rgb;
    let rgb_ne = textureSample(texture, tex_sampler, uv + vec2<f32>(1.0, -1.0) * uniforms.inv_screen_size).rgb;
    let rgb_sw = textureSample(texture, tex_sampler, uv + vec2<f32>(-1.0, 1.0) * uniforms.inv_screen_size).rgb;
    let rgb_se = textureSample(texture, tex_sampler, uv + vec2<f32>(1.0, 1.0) * uniforms.inv_screen_size).rgb;
    let rgb_m = textureSample(texture, tex_sampler, uv).rgb;
    
    let luma_nw = luminance(rgb_nw);
    let luma_ne = luminance(rgb_ne);
    let luma_sw = luminance(rgb_sw);
    let luma_se = luminance(rgb_se);
    let luma_m = luminance(rgb_m);
    
    let luma_min = min(min(luma_m, luma_nw), min(luma_ne, min(luma_sw, luma_se)));
    let luma_max = max(max(luma_m, luma_nw), max(luma_ne, max(luma_sw, luma_se)));
    
    let luma_range = luma_max - luma_min;
    
    if luma_range < uniforms.fxaa_quality_edge_threshold_min {
        return rgb_m;
    }
    
    let luma_range_max = max(luma_range, uniforms.fxaa_quality_edge_threshold * luma_max);
    
    // Direction detection
    var dir_x = -((luma_nw + luma_ne) - (luma_sw + luma_se));
    var dir_y = ((luma_nw + luma_sw) - (luma_ne + luma_se));
    
    let dir_reduce = max(abs(dir_x), abs(dir_y));
    dir_x = dir_x / dir_reduce;
    dir_y = dir_y / dir_reduce;
    
    let search_step = fxaa_quality_subpix * uniforms.inv_screen_size;
    
    // Search for edges
    var avg_luma = (luma_nw + luma_ne + luma_sw + luma_se) * 0.25;
    var search = vec2<f32>(0.0);
    
    for (var i = 0u; i < 12u; i++) {
        let search_uv = uv + vec2<f32>(dir_x, dir_y) * search_step * f32(i);
        let sample = textureSample(texture, tex_sampler, search_uv).rgb;
        let luma = luminance(sample);
        
        if (luma < luma_min || luma > luma_max) {
            search = vec2<f32>(f32(i)) * search_step;
            break;
        }
    }
    
    // Final sample
    let final_uv = uv + vec2<f32>(dir_x, dir_y) * search;
    return textureSample(texture, tex_sampler, final_uv).rgb;
}

@fragment
fn fs_main(@builtin(position) frag_coord: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = frag_coord.xy * uniforms.inv_screen_size;
    let color = fxaa_pixel(uv, scene_texture, scene_sampler, uniforms.inv_screen_size);
    return vec4<f32>(color, 1.0);
}