//! Standard materials for engineering feature types

use crate::renderable::{Material, FeatureType, AlphaMode};
use glam::Vec3;

/// Standard material library for engineering features
pub struct MaterialLibrary {
    materials: std::collections::HashMap<FeatureType, Material>,
    custom: std::collections::HashMap<String, Material>,
}

impl MaterialLibrary {
    pub fn new() -> Self {
        let mut lib = Self {
            materials: std::collections::HashMap::new(),
            custom: std::collections::HashMap::new(),
        };
        lib.register_standard_materials();
        lib
    }

    fn register_standard_materials(&mut self) {
        // Ground / Terrain
        self.materials.insert(FeatureType::Terrain, Material {
            name: "terrain".to_string(),
            base_color: [0.45, 0.55, 0.35, 1.0],
            metallic: 0.0,
            roughness: 0.9,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
        });

        // Buildings
        self.materials.insert(FeatureType::Building, Material {
            name: "building".to_string(),
            base_color: [0.75, 0.72, 0.68, 1.0],
            metallic: 0.0,
            roughness: 0.4,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
        });

        // Roads
        self.materials.insert(FeatureType::Road, Material {
            name: "road".to_string(),
            base_color: [0.22, 0.22, 0.24, 1.0],
            metallic: 0.0,
            roughness: 0.85,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
        });

        // Parcels
        self.materials.insert(FeatureType::Parcel, Material {
            name: "parcel".to_string(),
            base_color: [0.68, 0.75, 0.62, 1.0],
            metallic: 0.0,
            roughness: 0.6,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Pipes
        self.materials.insert(FeatureType::Pipe, Material {
            name: "pipe".to_string(),
            base_color: [0.35, 0.35, 0.4, 1.0],
            metallic: 0.8,
            roughness: 0.3,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
        });

        // Points (markers)
        self.materials.insert(FeatureType::Point, Material {
            name: "point_marker".to_string(),
            base_color: [1.0, 0.2, 0.2, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            emissive: [0.5, 0.1, 0.1],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Vegetation
        self.materials.insert(FeatureType::Vegetation, Material {
            name: "vegetation".to_string(),
            base_color: [0.2, 0.5, 0.2, 0.8],
            metallic: 0.0,
            roughness: 0.95,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Water
        self.materials.insert(FeatureType::WaterBody, Material {
            name: "water".to_string(),
            base_color: [0.05, 0.25, 0.55, 0.6],
            metallic: 0.05,
            roughness: 0.1,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Selection highlight
        self.custom.insert("selection".to_string(), Material {
            name: "selection".to_string(),
            base_color: [1.0, 0.85, 0.0, 0.5],
            metallic: 0.0,
            roughness: 0.1,
            emissive: [0.5, 0.4, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Hover highlight
        self.custom.insert("hover".to_string(), Material {
            name: "hover".to_string(),
            base_color: [0.0, 0.6, 1.0, 0.4],
            metallic: 0.0,
            roughness: 0.2,
            emissive: [0.0, 0.3, 0.5],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
        });

        // Grid lines
        self.custom.insert("grid".to_string(), Material {
            name: "grid".to_string(),
            base_color: [0.4, 0.4, 0.4, 0.3],
            metallic: 0.0,
            roughness: 0.9,
            emissive: [0.0, 0.0, 0.0],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha_mode: AlphaMode::Blend,
            alpha_cutoff: 0.5,
            double_sided: true,
        });
    }

    pub fn get(&self, feature_type: FeatureType) -> &Material {
        self.materials.get(&feature_type).unwrap_or_else(|| {
            self.materials.get(&FeatureType::Other).unwrap()
        })
    }

    pub fn get_custom(&self, name: &str) -> Option<&Material> {
        self.custom.get(name)
    }

    pub fn add_custom(&mut self, name: String, material: Material) {
        self.custom.insert(name, material);
    }
}

impl Default for MaterialLibrary {
    fn default() -> Self {
        Self::new()
    }
}

/// Material builder for custom materials
pub struct MaterialBuilder {
    material: Material,
}

impl MaterialBuilder {
    pub fn new(name: &str) -> Self {
        Self {
            material: Material {
                name: name.to_string(),
                ..Default::default()
            },
        }
    }

    pub fn base_color(mut self, color: [f32; 4]) -> Self {
        self.material.base_color = color;
        self
    }

    pub fn base_color_rgb(mut self, color: Vec3) -> Self {
        self.material.base_color = [color.x, color.y, color.z, self.material.base_color[3]];
        self
    }

    pub fn alpha(mut self, alpha: f32) -> Self {
        self.material.base_color[3] = alpha;
        self
    }

    pub fn metallic(mut self, value: f32) -> Self {
        self.material.metallic = value.clamp(0.0, 1.0);
        self
    }

    pub fn roughness(mut self, value: f32) -> Self {
        self.material.roughness = value.clamp(0.0, 1.0);
        self
    }

    pub fn emissive(mut self, color: [f32; 3]) -> Self {
        self.material.emissive = color;
        self
    }

    pub fn emissive_rgb(mut self, color: Vec3) -> Self {
        self.material.emissive = [color.x, color.y, color.z];
        self
    }

    pub fn alpha_mode(mut self, mode: AlphaMode) -> Self {
        self.material.alpha_mode = mode;
        self
    }

    pub fn double_sided(mut self, value: bool) -> Self {
        self.material.double_sided = value;
        self
    }

    pub fn build(self) -> Material {
        self.material
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_material_library() {
        let lib = MaterialLibrary::new();
        let terrain_mat = lib.get(FeatureType::Terrain);
        assert_eq!(terrain_mat.name, "terrain");
        assert_eq!(terrain_mat.alpha_mode, AlphaMode::Opaque);
    }

    #[test]
    fn test_custom_materials() {
        let lib = MaterialLibrary::new();
        let sel = lib.get_custom("selection").unwrap();
        assert_eq!(sel.name, "selection");
        assert_eq!(sel.alpha_mode, AlphaMode::Blend);
    }

    #[test]
    fn test_material_builder() {
        let mat = MaterialBuilder::new("custom")
            .base_color([0.5, 0.5, 0.5, 1.0])
            .metallic(0.5)
            .roughness(0.3)
            .alpha_mode(AlphaMode::Blend)
            .build();
        
        assert_eq!(mat.name, "custom");
        assert_eq!(mat.metallic, 0.5);
        assert_eq!(mat.roughness, 0.3);
        assert_eq!(mat.alpha_mode, AlphaMode::Blend);
    }
}