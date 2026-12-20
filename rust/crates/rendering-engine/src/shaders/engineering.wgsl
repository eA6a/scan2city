//! Engineering rendering shaders with instanced rendering support

struct Uniforms {
    view_proj: mat4x4<f32>,
    screen_size: vec2<f32>,
    _padding: vec2<f32>,
    light_dir: vec3<f32>,
    _pad0: f32,
    light_color: vec3<f32>,
    _pad1: f32,
    ambient_color: vec3<f32>,
    ambient_intensity: f32,
    fog_color: vec3<f32>,
    fog_start: f32,
    fog_end: f32,
    shadow_cascade_splits: vec4<f32>,
    shadow_bias: f32,
    shadow_normal_bias: f32,
    _pad2: vec2<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct Material {
    base_color: vec4<f32>,
    metallic_roughness: vec2<f32>, // x = metallic, y = roughness
    emissive: vec3<f32>,
    _pad0: f32,
    normal_scale: f32,
    occlusion_strength: f32,
    alpha_mode: u32, // 0 = opaque, 1 = mask, 2 = blend
    alpha_cutoff: f32,
    double_sided: u32,
    has_base_color_texture: u32,
    has_normal_texture: u32,
    has_metallic_roughness_texture: u32,
    has_occlusion_texture: u32,
    has_emissive_texture: u32,
    _pad1: vec3<f32>,
}

@group(1) @binding(0) var<uniform> material: Material;

struct InstanceData {
    model: mat4x4<f32>,
    normal_matrix: mat3x3<f32>,
    color: vec4<f32>,
    feature_id: u32,
    layer_id: u32,
    flags: u32,
    _pad: u32,
}

// Shadow maps (group 2)
@group(2) @binding(0) var<uniform> shadow_uniforms: ShadowUniforms;
@group(2) @binding(1) var shadow_map_0: texture_depth_2d;
@group(2) @binding(2) var shadow_sampler_0: sampler_comparison;
@group(2) @binding(3) var shadow_map_1: texture_depth_2d;
@group(2) @binding(4) var shadow_sampler_1: sampler_comparison;
@group(2) @binding(5) var shadow_map_2: texture_depth_2d;
@group(2) @binding(6) var shadow_sampler_2: sampler_comparison;
@group(2) @binding(7) var shadow_map_3: texture_depth_2d;
@group(2) @binding(8) var shadow_sampler_3: sampler_comparison;

// PBR Material textures (group 1 - same as material uniform)
@group(1) @binding(1) var base_color_texture: texture_2d<f32>;
@group(1) @binding(2) var base_color_sampler: sampler;
@group(1) @binding(3) var normal_texture: texture_2d<f32>;
@group(1) @binding(4) var normal_sampler: sampler;
@group(1) @binding(5) var metallic_roughness_texture: texture_2d<f32>;
@group(1) @binding(6) var metallic_roughness_sampler: sampler;
@group(1) @binding(7) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(8) var occlusion_sampler: sampler;
@group(1) @binding(9) var emissive_texture: texture_2d<f32>;
@group(1) @binding(10) var emissive_sampler: sampler;

struct ShadowUniforms {
    view_proj: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    shadow_normal_bias: f32,
    cascade_count: u32,
    _padding: vec2<f32>,
}

// Non-instanced vertex input (vertex buffer slot 0, step_mode = Vertex)
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) feature_id: u32,
    @location(5) quality: u32,
    @location(6) layer_id: u32,
}

// Full vertex input for instanced rendering (both vertex and instance attributes)
struct VertexInputFull {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) feature_id: u32,
    @location(5) quality: u32,
    @location(6) layer_id: u32,
    // Instance attributes (from vertex buffer slot 1, step_mode = Instance)
    @location(7) instance_model_0: vec4<f32>,
    @location(8) instance_model_1: vec4<f32>,
    @location(9) instance_model_2: vec4<f32>,
    @location(10) instance_model_3: vec4<f32>,
    @location(11) instance_normal_matrix_0: vec3<f32>,
    @location(12) instance_normal_matrix_1: vec3<f32>,
    @location(13) instance_normal_matrix_2: vec3<f32>,
    @location(14) instance_color: vec4<f32>,
    @location(15) instance_feature_id: u32,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) feature_id: u32,
    @location(5) quality: u32,
    @location(6) layer_id: u32,
    @location(7) view_pos: vec4<f32>,
}

@vertex
fn vs_main(vertex: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = uniforms.view_proj * vec4<f32>(vertex.position, 1.0);
    output.world_pos = vertex.position;
    output.normal = vertex.normal;
    output.uv = vertex.uv;
    output.color = vertex.color;
    output.feature_id = vertex.feature_id;
    output.quality = vertex.quality;
    output.layer_id = vertex.layer_id;
    output.view_pos = uniforms.view_proj * vec4<f32>(vertex.position, 1.0);
    return output;
}

@vertex
fn vs_main_instanced(
    vertex: VertexInputFull,
) -> VertexOutput {
    // Reconstruct instance model matrix from vertex attributes
    let instance_model = mat4x4<f32>(
        vertex.instance_model_0,
        vertex.instance_model_1,
        vertex.instance_model_2,
        vertex.instance_model_3,
    );
    
    // Reconstruct normal matrix
    let instance_normal_matrix = mat3x3<f32>(
        vertex.instance_normal_matrix_0,
        vertex.instance_normal_matrix_1,
        vertex.instance_normal_matrix_2,
    );
    
    let world_pos = (instance_model * vec4<f32>(vertex.position, 1.0)).xyz;
    let world_normal = normalize(instance_normal_matrix * vertex.normal);
    let view_pos = uniforms.view_proj * vec4<f32>(world_pos, 1.0);
    let clip_pos = view_pos;
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.world_pos = world_pos;
    output.normal = world_normal;
    output.uv = vertex.uv;
    output.color = vertex.color * vertex.instance_color;
    output.feature_id = vertex.feature_id | (vertex.instance_feature_id << 16);
    output.quality = vertex.quality;
    output.layer_id = vertex.layer_id;
    output.view_pos = view_pos;
    
    return output;
}

@vertex
fn vs_main_picking(
    vertex: VertexInputFull,
) -> VertexOutput {
    // Reconstruct instance model matrix from vertex attributes
    let instance_model = mat4x4<f32>(
        vertex.instance_model_0,
        vertex.instance_model_1,
        vertex.instance_model_2,
        vertex.instance_model_3,
    );
    
    let world_pos = (instance_model * vec4<f32>(vertex.position, 1.0)).xyz;
    let clip_pos = uniforms.view_proj * vec4<f32>(world_pos, 1.0);
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.world_pos = world_pos;
    output.normal = vec3<f32>(0.0);
    output.uv = vec2<f32>(0.0);
    output.color = vec4<f32>(0.0);
    output.feature_id = vertex.feature_id | (vertex.instance_feature_id << 16);
    output.quality = vertex.quality;
    output.layer_id = vertex.layer_id;
    output.view_pos = vec4<f32>(0.0);
    
    return output;
}

// Shadow calculation
fn calculate_shadow(world_pos: vec3<f32>, normal: vec3<f32>) -> f32 {
    // Find which cascade this position falls into
    var cascade = 0u;
    for (var i = 0u; i < 4u; i++) {
        if (length(world_pos) > shadow_uniforms.cascade_splits[i]) {
            cascade = i + 1u;
        }
    }
    cascade = min(cascade, shadow_uniforms.cascade_count - 1u);
    
    // Transform world position to shadow clip space for the selected cascade
    let shadow_pos = shadow_uniforms.view_proj[cascade] * vec4<f32>(world_pos, 1.0);
    let shadow_uv = shadow_pos.xy / shadow_pos.w * 0.5 + 0.5;
    
    // Depth comparison
    let current_depth = shadow_pos.z / shadow_pos.w;
    let bias = shadow_uniforms.shadow_bias + shadow_uniforms.shadow_normal_bias * max(dot(normal, uniforms.light_dir), 0.0);
    
    var shadow = 0.0;
    if (shadow_uv.x >= 0.0 && shadow_uv.x <= 1.0 && shadow_uv.y >= 0.0 && shadow_uv.y <= 1.0) {
        if (cascade == 0u) {
            shadow = textureSampleCompare(shadow_map_0, shadow_sampler_0, shadow_uv, current_depth - bias);
        } else if (cascade == 1u) {
            shadow = textureSampleCompare(shadow_map_1, shadow_sampler_1, shadow_uv, current_depth - bias);
        } else if (cascade == 2u) {
            shadow = textureSampleCompare(shadow_map_2, shadow_sampler_2, shadow_uv, current_depth - bias);
        } else {
            shadow = textureSampleCompare(shadow_map_3, shadow_sampler_3, shadow_uv, current_depth - bias);
        }
    }
    
    return shadow;
}

// Sample PBR textures
fn sample_base_color(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(base_color_texture, base_color_sampler, uv);
}

fn sample_normal(uv: vec2<f32>) -> vec3<f32> {
    let normal_map = textureSample(normal_texture, normal_sampler, uv).rgb;
    return normalize(normal_map * 2.0 - 1.0);
}

fn sample_metallic_roughness(uv: vec2<f32>) -> vec2<f32> {
    let mr = textureSample(metallic_roughness_texture, metallic_roughness_sampler, uv).rg;
    return mr;
}

fn sample_occlusion(uv: vec2<f32>) -> f32 {
    return textureSample(occlusion_texture, occlusion_sampler, uv).r;
}

fn sample_emissive(uv: vec2<f32>) -> vec3<f32> {
    return textureSample(emissive_texture, emissive_sampler, uv).rgb;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Alpha cutoff
    let alpha = input.color.a * material.base_color.a;
    if material.alpha_mode == 1u && alpha < material.alpha_cutoff {
        discard;
    }
    
    // Double sided
    let normal = select(-input.normal, input.normal, material.double_sided == 1u);
    
    // PBR calculations
    let base_color = input.color.rgb * material.base_color.rgb;
    let metallic = material.metallic_roughness.x;
    let roughness = material.metallic_roughness.y;
    
    // Sample textures if available
    let uv = input.uv;
    var final_base_color = base_color;
    var final_metallic = metallic;
    var final_roughness = roughness;
    var final_emissive = material.emissive * (1.0 - roughness);
    var occlusion = 1.0;
    
    // Sample base color texture
    if material.has_base_color_texture == 1u {
        final_base_color *= sample_base_color(uv).rgb;
    }
    
    // Sample normal texture
    var final_normal = normal;
    if material.has_normal_texture == 1u {
        final_normal = sample_normal(uv);
    }
    
    // Sample metallic/roughness texture
    if material.has_metallic_roughness_texture == 1u {
        let mr = sample_metallic_roughness(uv);
        final_metallic = mr.x;
        final_roughness = mr.y;
    }
    
    // Sample occlusion texture
    if material.has_occlusion_texture == 1u {
        occlusion = sample_occlusion(uv);
    }
    
    // Sample emissive texture
    if material.has_emissive_texture == 1u {
        final_emissive = sample_emissive(uv);
    }
    
    // Emissive
    let emissive = final_emissive;
    
    // Lighting with shadow
    let n = normalize(final_normal);
    let v = normalize(-input.view_pos.xyz);
    let l = normalize(uniforms.light_dir);
    
    let ndotl = max(dot(n, l), 0.0);
    
    // Shadow
    let shadow = calculate_shadow(input.world_pos, n);
    
    // Ambient with occlusion
    let ambient = uniforms.ambient_color * uniforms.ambient_intensity * base_color * occlusion;
    
    // Diffuse (Lambert) with shadow
    let diffuse = base_color * ndotl * shadow * uniforms.light_color;
    
    // Specular (GGX)
    let h = normalize(l + v);
    let ndoth = max(dot(n, h), 0.0);
    let f0 = mix(vec3<f32>(0.04), base_color, final_metallic);
    let f = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - ndoth, 5.0);
    let ndf = (final_roughness * final_roughness) / max(3.14159 * pow(ndoth * ndoth * (final_roughness * final_roughness - 1.0) + 1.0, 2.0), 0.001);
    let g = min(2.0 * ndotl * length(n) / max(ndotl + length(n), 0.001), 1.0);
    let specular = (ndf * g * f) / (4.0 * ndotl * length(n) + 0.001) * shadow;
    
    let color = ambient + diffuse + specular + emissive;
    
    // Fog
    let fog_factor = smoothstep(uniforms.fog_start, uniforms.fog_end, length(input.view_pos.xyz));
    let final_color = mix(color, uniforms.fog_color, fog_factor);
    
    return vec4<f32>(final_color, alpha);
}

@fragment
fn fs_main_picking(input: VertexOutput) -> @location(0) vec4<u32> {
    return vec4<u32>(input.feature_id, 0u, 0u, 0u);
}