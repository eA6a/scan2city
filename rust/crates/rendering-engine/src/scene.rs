//! Scene graph for engineering rendering

use crate::renderable::{Renderable, BoundingBox, FeatureType};
use crate::error::RendererError;
use glam::{Mat4, Vec3};
use std::sync::Arc;
use std::collections::HashMap;

/// Scene node representing a renderable object
#[derive(Debug, Clone)]
pub struct SceneNode {
    pub id: u64,
    pub name: String,
    pub transform: Mat4,
    pub renderable: Option<Renderable>,
    pub visible: bool,
    pub layer_id: u32,
}

/// Scene containing all renderable objects
pub struct Scene {
    nodes: HashMap<u64, SceneNode>,
    root_nodes: Vec<u64>,
    next_node_id: u64,
    bounds: BoundingBox,
    dirty_bounds: bool,
}

impl Scene {
    pub fn new() -> Self {
        Self {
            nodes: HashMap::new(),
            root_nodes: Vec::new(),
            next_node_id: 1,
            bounds: BoundingBox::new(),
            dirty_bounds: true,
        }
    }

    /// Add a renderable to the scene
    pub fn add_renderable(&mut self, name: String, renderable: Renderable, transform: Option<Mat4>) -> u64 {
        let id = self.next_node_id;
        self.next_node_id += 1;

        let mut bounds = renderable.bounds();
        if let Some(t) = transform {
            // Transform bounds
            let min = t.transform_point3(Vec3::from_array(bounds.min));
            let max = t.transform_point3(Vec3::from_array(bounds.max));
            bounds.min = min.to_array();
            bounds.max = max.to_array();
        }

        let node = SceneNode {
            id,
            name,
            transform: transform.unwrap_or(Mat4::IDENTITY),
            renderable: Some(renderable),
            visible: true,
            layer_id: 0,
        };

        self.nodes.insert(id, node);
        self.root_nodes.push(id);
        self.dirty_bounds = true;

        id
    }

    /// Get scene bounds
    pub fn bounds(&mut self) -> BoundingBox {
        if self.dirty_bounds {
            self.recalculate_bounds();
        }
        self.bounds
    }

    fn recalculate_bounds(&mut self) {
        self.bounds = BoundingBox::new();
        for node in self.nodes.values() {
            if let Some(r) = &node.renderable {
                for mesh in &r.meshes {
                    self.bounds.expand(mesh.bounds.min);
                    self.bounds.expand(mesh.bounds.max);
                }
            }
        }
        self.dirty_bounds = false;
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
}