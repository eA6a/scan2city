//! WGSL Shaders for engineering rendering

/// Basic vertex shader
pub const BASIC_VERTEX_SHADER: &str = r#"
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
"#;

/// Basic fragment shader
pub const BASIC_FRAGMENT_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) feature_id: u32,
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let light_dir = normalize(vec3<f32>(0.5, 1.0, 0.3));
    let normal = normalize(input.normal);
    let diffuse = max(dot(normal, light_dir), 0.0);
    
    let base_color = input.color.rgb;
    let lit_color = base_color * (0.3 + 0.7 * diffuse);
    
    return vec4<f32>(lit_color, input.color.a);
}
"#;

/// PBR fragment shader with metallic-roughness workflow
pub const PBR_FRAGMENT_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    camera_pos: vec3<f32>,
    time: f32,
    screen_size: vec2<f32>,
    ambient_color: vec3<f32>,
    ambient_intensity: f32,
    shadow_cascade_splits: vec4<f32>,
    shadow_bias: f32,
    shadow_normal_bias: f32,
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

struct Light {
    position: vec3<f32>,
    light_type: u32, // 0 = directional, 1 = point, 2 = spot
    color: vec3<f32>,
    intensity: f32,
    direction: vec3<f32>,
    range: f32,
    inner_cone_angle: f32,
    outer_cone_angle: f32,
    cast_shadow: u32,
    shadow_map_index: u32,
    _pad: [f32; 2],
}

@group(2) @binding(0) var<uniform> lights: array<Light, 16>;
@group(2) @binding(1) var<uniform> light_count: u32;

struct InstanceData {
    model: mat4x4<f32>,
    normal_matrix: mat3x3<f32>,
    color: vec4<f32>,
    feature_id: u32,
    layer_id: u32,
    flags: u32,
    _pad: u32,
}

@group(2) @binding(2) var<storage, read> instances: array<InstanceData>;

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
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) feature_id: u32,
    @location(5) quality: u32,
    @location(6) layer_id: u32,
    @location(7) view_pos: vec3<f32>,
}

@vertex
fn vs_main(
    @builtin(instance_index) instance_index: u32,
    vertex: VertexInput,
) -> VertexOutput {
    let instance = instances[instance_index];
    
    let world_pos = (instance.model * vec4<f32>(vertex.position, 1.0)).xyz;
    let world_normal = normalize(instance.normal_matrix * vertex.normal);
    let view_pos = (uniforms.view * vec4<f32>(world_pos, 1.0)).xyz;
    let clip_pos = uniforms.view_proj * vec4<f32>(world_pos, 1.0);
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.world_pos = world_pos;
    output.normal = world_normal;
    output.uv = vertex.uv;
    output.color = vertex.color * instance.color;
    output.feature_id = vertex.feature_id | (instance.feature_id << 16);
    output.quality = vertex.quality;
    output.layer_id = vertex.layer_id | (instance.layer_id << 16);
    output.view_pos = view_pos;
    return output;
}

fn sample_material(input: VertexOutput, instance: InstanceData) -> (vec3<f32>, f32, f32, vec3<f32>) {
    var base_color = input.color.rgb * material.base_color.rgb;
    var metallic = material.metallic_roughness.x;
    var roughness = material.metallic_roughness.y;
    var emissive = material.emissive;
    var normal = input.normal;
    
    if material.has_base_color_texture == 1u {
        base_color *= textureSample(base_color_texture, base_color_sampler, input.uv).rgb;
    }
    if material.has_metallic_roughness_texture == 1u {
        let mr = textureSample(metallic_roughness_texture, metallic_roughness_sampler, input.uv).rg;
        metallic = mr.x;
        roughness = mr.y;
    }
    if material.has_normal_texture == 1u {
        let normal_map = textureSample(normal_texture, normal_sampler, input.uv);
        let tangent_normal = normal_map.xyz * 2.0 - 1.0;
        // Simplified - would need proper TBN matrix
        normal = normalize(normal + tangent_normal.xy * material.normal_scale);
    }
    if material.has_occlusion_texture == 1u {
        // occlusion = textureSample(occlusion_texture, occlusion_sampler, input.uv).r;
    }
    if material.has_emissive_texture == 1u {
        emissive *= textureSample(emissive_texture, emissive_sampler, input.uv).rgb;
    }
    
    return (base_color, metallic, roughness, emissive);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // Alpha cutoff
    let alpha = input.color.a * material.base_color.a;
    if material.alpha_mode == 1u && alpha < material.alpha_cutoff {
        discard;
    }
    
    // Double sided
    let normal = select(-input.normal, input.normal, material.double_sided == 1u || input.normal.z > 0.0);
    
    // Get material properties
    let (base_color, metallic, roughness, emissive) = sample_material(input, instances[0]); // Simplified
    
    // Emissive
    let emissive = material.emissive * (1.0 - roughness);
    
    // PBR calculations
    let n = normalize(normal);
    let v = normalize(-input.view_pos);
    let l = normalize(vec3<f32>(0.5, 1.0, 0.3)); // Sun direction
    
    let ndotl = max(dot(n, l), 0.0);
    
    // Ambient
    let ambient = uniforms.ambient_color * uniforms.ambient_intensity * base_color;
    
    // Diffuse (Lambert)
    let diffuse = base_color * ndotl;
    
    // Specular (GGX)
    let h = normalize(l + v);
    let ndoth = max(dot(n, h), 0.0);
    let specular = pow(ndoth, 256.0 * (1.0 - roughness) + 1.0) * vec3<f32>(0.3, 0.3, 0.3) * (1.0 - metallic);
    
    let color = ambient + diffuse + specular + emissive;
    
    // Fog
    let fog_color = vec3<f32>(0.5, 0.55, 0.6);
    let fog_factor = smoothstep(100.0, 10000.0, length(input.view_pos));
    let final_color = mix(color, fog_color, fog_factor);
    
    return vec4<f32>(final_color, alpha);
}
"#;

/// Shadow mapping vertex shader
pub const SHADOW_VERTEX_SHADER: &str = r#"
struct ShadowUniforms {
    view_proj: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    shadow_normal_bias: f32,
}

@group(0) @binding(0) var<uniform> shadow_uniforms: ShadowUniforms;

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
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) cascade_positions: array<vec4<f32>, 4>,
    @location(1) world_pos: vec3<f32>,
    @location(2) normal: vec3<f32>,
}

@vertex
fn vs_main(
    @builtin(instance_index) instance_index: u32,
    vertex: VertexInput,
) -> VertexOutput {
    let instance = instances[instance_index];
    
    let world_pos = (instance.model * vec4<f32>(vertex.position, 1.0)).xyz;
    let world_normal = normalize(instance.normal_matrix * vertex.normal);
    
    var output: VertexOutput;
    output.world_pos = world_pos;
    output.normal = world_normal;
    
    // Calculate cascade positions
    var cascade_positions: array<vec4<f32>, 4>;
    for (var i = 0u; i < 4u; i++) {
        cascade_positions[i] = shadow_uniforms.view_proj[i] * vec4<f32>(world_pos, 1.0);
    }
    output.cascade_positions = cascade_positions;
    
    // Use first cascade for vertex position
    output.position = cascade_positions[0];
    
    return output;
}
"#;

/// Shadow fragment shader
pub const SHADOW_FRAGMENT_SHADER: &str = r#"
struct ShadowUniforms {
    view_proj: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    shadow_normal_bias: f32,
}

@group(0) @binding(0) var<uniform> shadow_uniforms: ShadowUniforms;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) cascade_positions: array<vec4<f32>, 4>,
    @location(1) world_pos: vec3<f32>,
    @location(2) normal: vec3<f32>,
}

@fragment
fn fs_main(
    @builtin(front_facing) front_facing: bool,
    input: VertexOutput,
) -> @location(0) f32 {
    // Alpha tested materials would discard here
    // For engineering geometry, we don't use alpha testing in shadows
    
    var depth = 0.0;
    for (var i = 0u; i < 4u; i++) {
        let pos = input.cascade_positions[i];
        if (pos.w > 0.0) {
            depth = pos.z / pos.w;
            break;
        }
    }
    
    return depth;
}
"#;

/// Picking vertex shader
pub const PICKING_VERTEX_SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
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
    @location(4) feature_id: u32,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) feature_id: u32,
}

@vertex
fn vs_main(
    @builtin(instance_index) instance_index: u32,
    vertex: VertexInput,
) -> VertexOutput {
    let instance = instances[instance_index];
    let world_pos = (instance.model * vec4<f32>(vertex.position, 1.0)).xyz;
    let clip_pos = uniforms.view_proj * vec4<f32>(world_pos, 1.0);
    
    var output: VertexOutput;
    output.position = clip_pos;
    output.feature_id = vertex.feature_id | (instance.feature_id << 16);
    return output;
}
"#;

/// Picking fragment shader
pub const PICKING_FRAGMENT_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) feature_id: u32,
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<u32> {
    return vec4<u32>(input.feature_id, 0u, 0u, 0u);
}
"#;

/// Post-processing shaders
pub const FXAA_VERTEX_SHADER: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let pos = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
        vec2<f32>(-1.0,  3.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>( 3.0,  3.0),
    );
    return vec4<f32>(pos[vertex_index], 0.0, 1.0);
}
"#;

pub const FXAA_FRAGMENT_SHADER: &str = include_str!("fxaa.wgsl");

pub const TONEMAP_FRAGMENT_SHADER: &str = include_str!("tonemap.wgsl");

/// All shaders combined for easy access
pub struct Shaders;

impl Shaders {
    pub fn basic_vertex() -> &'static str {
        BASIC_VERTEX_SHADER
    }
    
    pub fn basic_fragment() -> &'static str {
        BASIC_FRAGMENT_SHADER
    }
    
    pub fn pbr_fragment() -> &'static str {
        PBR_FRAGMENT_SHADER
    }
    
    pub fn shadow_vertex() -> &'static str {
        SHADOW_VERTEX_SHADER
    }
    
    pub fn shadow_fragment() -> &'static str {
        SHADOW_FRAGMENT_SHADER
    }
    
    pub fn picking_vertex() -> &'static str {
        PICKING_VERTEX_SHADER
    }
    
    pub fn picking_fragment() -> &'static str {
        PICKING_FRAGMENT_SHADER
    }
    
    pub fn fxaa_vertex() -> &'static str {
        FXAA_VERTEX_SHADER
    }
    
    pub fn fxaa_fragment() -> &'static str {
        FXAA_FRAGMENT_SHADER
    }
    
    pub fn tonemap_fragment() -> &'static str {
        TONEMAP_FRAGMENT_SHADER
    }
}