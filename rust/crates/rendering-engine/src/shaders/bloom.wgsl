// Bloom shader - Multi-pass Gaussian blur for HDR bloom effect

// Bright pass - extract bright areas
struct BrightUniforms {
    threshold: f32,
    _pad: vec3<f32>,
}

@group(0) @binding(0) var<uniform> bright: BrightUniforms;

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

@fragment
fn fs_bright(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let color = textureSample(hdr_texture, hdr_sampler, uv);
    
    // Extract bright areas above threshold
    let brightness = dot(color.rgb, vec3<f32>(0.299, 0.587, 0.114));
    
    if (brightness < bright.threshold) {
        return vec4<f32>(0.0);
    }
    
    return color;
}

// Gaussian blur horizontal
struct BlurUniforms {
    inv_screen_size: vec2<f32>,
    _pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> blur: BlurUniforms;

@group(0) @binding(1) var input_texture: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;

@fragment
fn fs_blur_h(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let weights = array<f32, 9>(0.022, 0.068, 0.148, 0.227, 0.246, 0.227, 0.148, 0.068, 0.022);
    let offsets = array<f32, 9>(-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0);
    
    var result = vec4<f32>(0.0);
    
    var offset0 = vec2<f32>(offsets[0] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset0) * weights[0];
    
    var offset1 = vec2<f32>(offsets[1] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset1) * weights[1];
    
    var offset2 = vec2<f32>(offsets[2] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset2) * weights[2];
    
    var offset3 = vec2<f32>(offsets[3] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset3) * weights[3];
    
    var offset4 = vec2<f32>(offsets[4] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset4) * weights[4];
    
    var offset5 = vec2<f32>(offsets[5] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset5) * weights[5];
    
    var offset6 = vec2<f32>(offsets[6] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset6) * weights[6];
    
    var offset7 = vec2<f32>(offsets[7] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset7) * weights[7];
    
    var offset8 = vec2<f32>(offsets[8] * blur.inv_screen_size.x, 0.0);
    result += textureSample(input_texture, input_sampler, uv + offset8) * weights[8];
    
    return result;
}

@fragment
fn fs_blur_v(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let weights = array<f32, 9>(0.022, 0.068, 0.148, 0.227, 0.246, 0.227, 0.148, 0.068, 0.022);
    let offsets = array<f32, 9>(-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0);
    
    var result = vec4<f32>(0.0);
    
    var offset0 = vec2<f32>(0.0, offsets[0] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset0) * weights[0];
    
    var offset1 = vec2<f32>(0.0, offsets[1] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset1) * weights[1];
    
    var offset2 = vec2<f32>(0.0, offsets[2] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset2) * weights[2];
    
    var offset3 = vec2<f32>(0.0, offsets[3] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset3) * weights[3];
    
    var offset4 = vec2<f32>(0.0, offsets[4] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset4) * weights[4];
    
    var offset5 = vec2<f32>(0.0, offsets[5] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset5) * weights[5];
    
    var offset6 = vec2<f32>(0.0, offsets[6] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset6) * weights[6];
    
    var offset7 = vec2<f32>(0.0, offsets[7] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset7) * weights[7];
    
    var offset8 = vec2<f32>(0.0, offsets[8] * blur.inv_screen_size.y);
    result += textureSample(input_texture, input_sampler, uv + offset8) * weights[8];
    
    return result;
}

// Composite - combine bloom with original
struct CompositeUniforms {
    intensity: f32,
    exposure: f32,
    _pad: vec2<f32>,
}

@group(0) @binding(0) var<uniform> composite: CompositeUniforms;

@group(0) @binding(1) var scene_texture: texture_2d<f32>;
@group(0) @binding(2) var scene_sampler: sampler;
@group(0) @binding(3) var bloom_texture: texture_2d<f32>;
@group(0) @binding(4) var bloom_sampler: sampler;

@fragment
fn fs_composite(input: VertexOutput) -> @location(0) vec4<f32> {
    let uv = input.uv;
    let scene = textureSample(scene_texture, scene_sampler, uv);
    let bloom = textureSample(bloom_texture, bloom_sampler, uv);
    
    let result = scene + bloom * composite.intensity;
    let exposed = result * composite.exposure;
    
    return vec4<f32>(exposed.rgb, scene.a);
}