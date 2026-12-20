//! Camera system for engineering rendering

use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

/// Camera projection types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionType {
    Perspective,
    Orthographic,
}

/// Camera for 3D rendering
#[derive(Debug, Clone)]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    pub projection_type: ProjectionType,
    pub ortho_scale: f32,
    pub viewport_width: u32,
    pub viewport_height: u32,
}

impl Camera {
    /// Create a new perspective camera
    pub fn perspective(
        position: Vec3,
        target: Vec3,
        fov_y_degrees: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            position,
            target,
            up: Vec3::Y,
            fov_y: fov_y_degrees.to_radians(),
            aspect,
            near,
            far,
            projection_type: ProjectionType::Perspective,
            ortho_scale: 1.0,
            viewport_width: 1920,
            viewport_height: 1080,
        }
    }

    /// Create a new orthographic camera
    pub fn orthographic(
        position: Vec3,
        target: Vec3,
        scale: f32,
        aspect: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            position,
            target,
            up: Vec3::Y,
            fov_y: 45.0_f32.to_radians(),
            aspect,
            near,
            far,
            projection_type: ProjectionType::Orthographic,
            ortho_scale: scale,
            viewport_width: 1920,
            viewport_height: 1080,
        }
    }

    /// Get view matrix
    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.position, self.target, self.up)
    }

    /// Get projection matrix
    pub fn projection_matrix(&self) -> Mat4 {
        match self.projection_type {
            ProjectionType::Perspective => {
                Mat4::perspective_rh(self.fov_y, self.aspect, self.near, self.far)
            }
            ProjectionType::Orthographic => {
                let half_width = self.ortho_scale * self.aspect * 0.5;
                let half_height = self.ortho_scale * 0.5;
                Mat4::orthographic_rh(
                    -half_width,
                    half_width,
                    -half_height,
                    half_height,
                    self.near,
                    self.far,
                )
            }
        }
    }

    /// Get view-projection matrix
    pub fn view_proj_matrix(&self) -> Mat4 {
        self.projection_matrix() * self.view_matrix()
    }

    /// Update viewport size
    pub fn resize(&mut self, width: u32, height: u32) {
        self.viewport_width = width;
        self.viewport_height = height;
        self.aspect = width as f32 / height.max(1) as f32;
    }

    /// Orbit around target
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32, delta_distance: f32) {
        let to_target = self.target - self.position;
        let distance = to_target.length();
        let yaw = to_target.x.atan2(to_target.z);
        let pitch = (-to_target.y / distance).asin().clamp(-1.55, 1.55);
        
        let new_yaw = yaw + delta_yaw;
        let new_pitch = (pitch + delta_pitch).clamp(-1.55, 1.55);
        let new_distance = (distance + delta_distance).max(0.1);
        
        let dir = Vec3::new(
            new_pitch.cos() * new_yaw.sin(),
            -new_pitch.sin(),
            new_pitch.cos() * new_yaw.cos(),
        );
        
        self.position = self.target - dir * new_distance;
    }

    /// Pan camera
    pub fn pan(&mut self, delta_x: f32, delta_y: f32) {
        let forward = (self.target - self.position).normalize();
        let right = forward.cross(self.up).normalize();
        let up = right.cross(forward).normalize();
        
        let pan = right * delta_x + up * delta_y;
        self.position += pan;
        self.target += pan;
    }

    /// Dolly (move forward/backward)
    pub fn dolly(&mut self, delta: f32) {
        let forward = (self.target - self.position).normalize();
        self.position += forward * delta;
        self.target += forward * delta;
    }

    /// Set camera to look at a point
    pub fn look_at(&mut self, target: Vec3) {
        self.target = target;
    }

    /// Get forward direction
    pub fn forward(&self) -> Vec3 {
        (self.target - self.position).normalize()
    }
}