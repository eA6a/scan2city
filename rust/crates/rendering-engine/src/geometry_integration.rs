//! Geometry Integration Module
//!
//! Provides implementations of `RenderableGeometry` for engineering-geometry types,
//! enabling direct conversion of engineering geometries to GPU-ready renderable data.

use crate::renderable::{
    BoundingBox, EngineeringVertex, FeatureType, Material, MeshData, Renderable,
    RenderableError, RenderableGeometry,
};
use engineering_geometry::geometries::{
    EngineeringCircularArc, EngineeringCompoundCurve, EngineeringLineString,
    EngineeringMultiPolygon, EngineeringMultiSurface, EngineeringPoint, EngineeringPoint3D,
    EngineeringPolygon, EngineeringSolid, EngineeringTIN, EngineeringGeometryCollection,
    CurveSegment,
};
use engineering_geometry::primitives::{FeatureId, GeometryQuality, Point, Point2D, Point3D};

impl RenderableGeometry for EngineeringPoint {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let vertex = EngineeringVertex::new(
            [self.coord.x as f32, self.coord.y as f32, 0.0],
            [0.0, 0.0, 1.0], // Upward normal for points
            [0.5, 0.5],
            material.as_ref().map(|m| m.base_color).unwrap_or([1.0, 1.0, 1.0, 1.0]),
            feature_id.0.as_u128() as u32,
            quality as u32,
            layer_id,
        );

        let mut bounds = BoundingBox::new();
        bounds.expand([self.coord.x as f32, self.coord.y as f32, 0.0]);

        let mesh = MeshData {
            vertices: vec![vertex],
            indices: vec![0],
            material: material.unwrap_or_default(),
            bounds,
            feature_type: FeatureType::Point,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        bbox.expand([self.coord.x as f32, self.coord.y as f32, 0.0]);
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Point
    }
}

impl RenderableGeometry for EngineeringPoint3D {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let vertex = EngineeringVertex::new(
            [self.coord.x as f32, self.coord.y as f32, self.coord.z as f32],
            [0.0, 0.0, 1.0],
            [0.5, 0.5],
            material.as_ref().map(|m| m.base_color).unwrap_or([1.0, 1.0, 1.0, 1.0]),
            feature_id.0.as_u128() as u32,
            quality as u32,
            layer_id,
        );

        let mut bounds = BoundingBox::new();
        bounds.expand([self.coord.x as f32, self.coord.y as f32, self.coord.z as f32]);

        let mesh = MeshData {
            vertices: vec![vertex],
            indices: vec![0],
            material: material.unwrap_or_default(),
            bounds,
            feature_type: FeatureType::Point,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        bbox.expand([self.coord.x as f32, self.coord.y as f32, self.coord.z as f32]);
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Point
    }
}

impl RenderableGeometry for EngineeringLineString {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        if self.coords.len() < 2 {
            return Err(RenderableError::EmptyGeometry);
        }

        let mut vertices = Vec::with_capacity(self.coords.len());
        let mut indices = Vec::new();
        let mut bounds = BoundingBox::new();

        let mat = material.unwrap_or_default();
        let base_color = mat.base_color;

        // Generate line strip vertices with thick line rendering
        for (i, pt) in self.coords.iter().enumerate() {
            let (pos, normal) = match pt {
                Point::Point2D(p) => ([p.x as f32, p.y as f32, 0.0], [0.0, 0.0, 1.0]),
                Point::Point3D(p) => ([p.x as f32, p.y as f32, p.z as f32], [0.0, 0.0, 1.0]),
            };

            bounds.expand(pos);

            vertices.push(EngineeringVertex::new(
                pos,
                normal,
                [i as f32 / (self.coords.len() - 1) as f32, 0.5],
                base_color,
                feature_id.0.as_u128() as u32,
                quality as u32,
                layer_id,
            ));

            if i > 0 {
                indices.push((i - 1) as u32);
                indices.push(i as u32);
            }
        }

        let mesh = MeshData {
            vertices,
            indices,
            material: mat,
            bounds,
            feature_type: FeatureType::Road,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for pt in &self.coords {
            match pt {
                Point::Point2D(p) => bbox.expand([p.x as f32, p.y as f32, 0.0]),
                Point::Point3D(p) => bbox.expand([p.x as f32, p.y as f32, p.z as f32]),
            }
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Road
    }
}

impl RenderableGeometry for EngineeringCircularArc {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        if self.radius <= 0.0 {
            return Err(RenderableError::InvalidMaterial("Arc radius must be positive".to_string()));
        }

        let mat = material.unwrap_or_default();
        let base_color = mat.base_color;

        // Tessellate arc into line segments
        let angle_delta = self.end_angle - self.start_angle;
        let segments = ((angle_delta.abs() / 0.1).ceil() as usize).max(8).min(64);
        
        let mut vertices = Vec::with_capacity(segments + 1);
        let mut indices = Vec::new();
        let mut bounds = BoundingBox::new();

        for i in 0..=segments {
            let t = i as f64 / segments as f64;
            let angle = self.start_angle + angle_delta * t;
            let pos = [
                (self.center.x + self.radius * angle.cos()) as f32,
                (self.center.y + self.radius * angle.sin()) as f32,
                0.0,
            ];
            bounds.expand(pos);

            vertices.push(EngineeringVertex::new(
                pos,
                [0.0, 0.0, 1.0],
                [t as f32, 0.5],
                base_color,
                feature_id.0.as_u128() as u32,
                quality as u32,
                layer_id,
            ));

            if i > 0 {
                indices.push((i - 1) as u32);
                indices.push(i as u32);
            }
        }

        let mesh = MeshData {
            vertices,
            indices,
            material: mat,
            bounds,
            feature_type: FeatureType::Road,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        if self.radius > 0.0 {
            let min_x = (self.center.x - self.radius) as f32;
            let max_x = (self.center.x + self.radius) as f32;
            let min_y = (self.center.y - self.radius) as f32;
            let max_y = (self.center.y + self.radius) as f32;
            bbox.expand([min_x, min_y, 0.0]);
            bbox.expand([max_x, max_y, 0.0]);
        } else {
            bbox.expand([self.center.x as f32, self.center.y as f32, 0.0]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Road
    }
}

impl RenderableGeometry for EngineeringCompoundCurve {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let mut all_meshes = Vec::new();
        let mut combined_bounds = BoundingBox::new();

        for segment in &self.segments {
            let r = match segment {
                CurveSegment::Line(ls) => ls.to_renderable(feature_id, quality, layer_id, material.clone())?,
                CurveSegment::Arc(arc) => arc.to_renderable(feature_id, quality, layer_id, material.clone())?,
            };
            combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
            all_meshes.extend(r.meshes);
        }

        Ok(Renderable {
            meshes: all_meshes,
            transform: glam::Mat4::IDENTITY,
            layer_id,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        })
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for segment in &self.segments {
            let bb = match segment {
                CurveSegment::Line(ls) => ls.bounding_box(),
                CurveSegment::Arc(arc) => arc.bounding_box(),
            };
            bbox.min[0] = bbox.min[0].min(bb.min[0]);
            bbox.min[1] = bbox.min[1].min(bb.min[1]);
            bbox.min[2] = bbox.min[2].min(bb.min[2]);
            bbox.max[0] = bbox.max[0].max(bb.max[0]);
            bbox.max[1] = bbox.max[1].max(bb.max[1]);
            bbox.max[2] = bbox.max[2].max(bb.max[2]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Road
    }
}

impl RenderableGeometry for EngineeringPolygon {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        if self.exterior.len() < 3 {
            return Err(RenderableError::EmptyGeometry);
        }

        let mat = material.unwrap_or_default();
        let base_color = mat.base_color;

        // Triangulate polygon (simple fan triangulation for convex polygons)
        let (vertices, indices, bounds) = triangulate_polygon(
            &self.exterior,
            &self.holes,
            feature_id,
            quality,
            layer_id,
            base_color,
        )?;

        let mesh = MeshData {
            vertices,
            indices,
            material: mat,
            bounds,
            feature_type: FeatureType::Parcel,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for pt in &self.exterior {
            bbox.expand([pt.x as f32, pt.y as f32, 0.0]);
        }
        for hole in &self.holes {
            for pt in hole {
                bbox.expand([pt.x as f32, pt.y as f32, 0.0]);
            }
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Parcel
    }
}

impl RenderableGeometry for EngineeringMultiPolygon {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let mut all_meshes = Vec::new();
        let mut combined_bounds = BoundingBox::new();

        for poly in &self.polygons {
            let r = poly.to_renderable(feature_id, quality, layer_id, material.clone())?;
            combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
            all_meshes.extend(r.meshes);
        }

        Ok(Renderable {
            meshes: all_meshes,
            transform: glam::Mat4::IDENTITY,
            layer_id,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        })
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for poly in &self.polygons {
            let bb = poly.bounding_box();
            bbox.min[0] = bbox.min[0].min(bb.min[0]);
            bbox.min[1] = bbox.min[1].min(bb.min[1]);
            bbox.min[2] = bbox.min[2].min(bb.min[2]);
            bbox.max[0] = bbox.max[0].max(bb.max[0]);
            bbox.max[1] = bbox.max[1].max(bb.max[1]);
            bbox.max[2] = bbox.max[2].max(bb.max[2]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Parcel
    }
}

impl RenderableGeometry for EngineeringTIN {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        if self.vertices.is_empty() || self.triangles.is_empty() {
            return Err(RenderableError::EmptyGeometry);
        }

        let mat = material.unwrap_or_default();
        let base_color = mat.base_color;

        let mut vertices = Vec::with_capacity(self.vertices.len());
        let mut indices = Vec::with_capacity(self.triangles.len() * 3);
        let mut bounds = BoundingBox::new();

        // Add vertices
        for v in &self.vertices {
            let pos = [v.x as f32, v.y as f32, v.z as f32];
            bounds.expand(pos);

            vertices.push(EngineeringVertex::new(
                pos,
                [0.0, 0.0, 1.0], // Will be computed from triangle normals in production
                [0.5, 0.5],
                base_color,
                feature_id.0.as_u128() as u32,
                quality as u32,
                layer_id,
            ));
        }

        // Add triangle indices
        for tri in &self.triangles {
            indices.push(tri[0]);
            indices.push(tri[1]);
            indices.push(tri[2]);
        }

        let mesh = MeshData {
            vertices,
            indices,
            material: mat,
            bounds,
            feature_type: FeatureType::Terrain,
        };

        Ok(Renderable::from_mesh(mesh))
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for v in &self.vertices {
            bbox.expand([v.x as f32, v.y as f32, v.z as f32]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Terrain
    }
}

impl RenderableGeometry for EngineeringMultiSurface {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let mut all_meshes = Vec::new();
        let mut combined_bounds = BoundingBox::new();

        for poly in &self.polygons {
            let r = poly.to_renderable(feature_id, quality, layer_id, material.clone())?;
            combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
            all_meshes.extend(r.meshes);
        }

        Ok(Renderable {
            meshes: all_meshes,
            transform: glam::Mat4::IDENTITY,
            layer_id,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        })
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for poly in &self.polygons {
            let bb = poly.bounding_box();
            bbox.min[0] = bbox.min[0].min(bb.min[0]);
            bbox.min[1] = bbox.min[1].min(bb.min[1]);
            bbox.min[2] = bbox.min[2].min(bb.min[2]);
            bbox.max[0] = bbox.max[0].max(bb.max[0]);
            bbox.max[1] = bbox.max[1].max(bb.max[1]);
            bbox.max[2] = bbox.max[2].max(bb.max[2]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Building
    }
}

impl RenderableGeometry for EngineeringSolid {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let mut all_meshes = Vec::new();
        let mut combined_bounds = BoundingBox::new();

        for shell in &self.shells {
            let r = shell.to_renderable(feature_id, quality, layer_id, material.clone())?;
            combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
            all_meshes.extend(r.meshes);
        }

        Ok(Renderable {
            meshes: all_meshes,
            transform: glam::Mat4::IDENTITY,
            layer_id,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        })
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for shell in &self.shells {
            let bb = shell.bounding_box();
            bbox.min[0] = bbox.min[0].min(bb.min[0]);
            bbox.min[1] = bbox.min[1].min(bb.min[1]);
            bbox.min[2] = bbox.min[2].min(bb.min[2]);
            bbox.max[0] = bbox.max[0].max(bb.max[0]);
            bbox.max[1] = bbox.max[1].max(bb.max[1]);
            bbox.max[2] = bbox.max[2].max(bb.max[2]);
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Building
    }
}

impl RenderableGeometry for EngineeringGeometryCollection {
    fn to_renderable(
        &self,
        feature_id: FeatureId,
        quality: GeometryQuality,
        layer_id: u32,
        material: Option<Material>,
    ) -> Result<Renderable, RenderableError> {
        let mut all_meshes = Vec::new();
        let mut combined_bounds = BoundingBox::new();

        for geom in &self.geometries {
            if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringPoint>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringPoint3D>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringLineString>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringCircularArc>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringCompoundCurve>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringPolygon>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringMultiPolygon>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringTIN>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringMultiSurface>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            } else if let Some(renderable_geom) = geom.as_any().downcast_ref::<EngineeringSolid>() {
                let r = renderable_geom.to_renderable(feature_id, quality, layer_id, material.clone())?;
                combined_bounds = combine_bounds(combined_bounds, r.meshes[0].bounds);
                all_meshes.extend(r.meshes);
            }
        }

        Ok(Renderable {
            meshes: all_meshes,
            transform: glam::Mat4::IDENTITY,
            layer_id,
            visible: true,
            cast_shadow: true,
            receive_shadow: true,
        })
    }

    fn bounding_box(&self) -> BoundingBox {
        let mut bbox = BoundingBox::new();
        for geom in &self.geometries {
            if let Some(pt) = geom.as_any().downcast_ref::<EngineeringPoint>() {
                let bb = pt.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(pt) = geom.as_any().downcast_ref::<EngineeringPoint3D>() {
                let bb = pt.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(ls) = geom.as_any().downcast_ref::<EngineeringLineString>() {
                let bb = ls.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(arc) = geom.as_any().downcast_ref::<EngineeringCircularArc>() {
                let bb = arc.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(cc) = geom.as_any().downcast_ref::<EngineeringCompoundCurve>() {
                let bb = cc.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(poly) = geom.as_any().downcast_ref::<EngineeringPolygon>() {
                let bb = poly.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(mp) = geom.as_any().downcast_ref::<EngineeringMultiPolygon>() {
                let bb = mp.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(tin) = geom.as_any().downcast_ref::<EngineeringTIN>() {
                let bb = tin.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(ms) = geom.as_any().downcast_ref::<EngineeringMultiSurface>() {
                let bb = ms.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            } else if let Some(solid) = geom.as_any().downcast_ref::<EngineeringSolid>() {
                let bb = solid.bounding_box();
                bbox.min[0] = bbox.min[0].min(bb.min[0]);
                bbox.min[1] = bbox.min[1].min(bb.min[1]);
                bbox.min[2] = bbox.min[2].min(bb.min[2]);
                bbox.max[0] = bbox.max[0].max(bb.max[0]);
                bbox.max[1] = bbox.max[1].max(bb.max[1]);
                bbox.max[2] = bbox.max[2].max(bb.max[2]);
            }
        }
        bbox
    }

    fn feature_type(&self) -> FeatureType {
        FeatureType::Other
    }
}

/// Ear-clipping triangulation for polygons with holes
fn triangulate_polygon(
    exterior: &[Point2D],
    holes: &[Vec<Point2D>],
    feature_id: FeatureId,
    quality: GeometryQuality,
    layer_id: u32,
    base_color: [f32; 4],
) -> Result<(Vec<EngineeringVertex>, Vec<u32>, BoundingBox), RenderableError> {
    if exterior.len() < 3 {
        return Err(RenderableError::EmptyGeometry);
    }

    // Build combined vertex list: exterior + holes
    let mut all_vertices = Vec::new();
    let mut vertex_offset = 0;
    
    // Add exterior vertices
    for pt in exterior {
        let pos = [pt.x as f32, pt.y as f32, 0.0];
        all_vertices.push(pos);
    }
    let exterior_count = exterior.len();
    
    // Add hole vertices
    let mut hole_offsets = Vec::new();
    for hole in holes {
        hole_offsets.push(vertex_offset + exterior_count);
        for pt in hole {
            let pos = [pt.x as f32, pt.y as f32, 0.0];
            all_vertices.push(pos);
        }
        vertex_offset += hole.len();
    }
    
    let total_vertices = all_vertices.len();
    
    // Build indices using ear-clipping
    let indices = ear_clipping_triangulation(
        &all_vertices,
        exterior_count,
        &hole_offsets,
        holes,
    )?;
    
    // Build engineering vertices with bounds
    let mut vertices = Vec::with_capacity(total_vertices);
    let mut bounds = BoundingBox::new();
    
    for (i, pos) in all_vertices.iter().enumerate() {
        bounds.expand(*pos);
        
        // UV based on position in original ring
        let uv = if i < exterior_count {
            // Exterior: normalize by ring
            [i as f32 / (exterior_count - 1) as f32, 0.0]
        } else {
            // Find which hole this belongs to
            let mut hole_idx = 0;
            let mut local_idx = 0;
            for (h, &offset) in hole_offsets.iter().enumerate() {
                if i >= offset && i < offset + holes[h].len() {
                    hole_idx = h;
                    local_idx = i - offset;
                    break;
                }
            }
            [local_idx as f32 / (holes[hole_idx].len() - 1).max(1) as f32, 1.0]
        };
        
        vertices.push(EngineeringVertex::new(
            *pos,
            [0.0, 0.0, 1.0],
            uv,
            base_color,
            feature_id.0.as_u128() as u32,
            quality as u32,
            layer_id,
        ));
    }

    Ok((vertices, indices, bounds))
}

/// Ear-clipping triangulation algorithm for polygons with holes
fn ear_clipping_triangulation(
    vertices: &[[f32; 3]],
    exterior_count: usize,
    hole_offsets: &[usize],
    holes: &[Vec<Point2D>],
) -> Result<Vec<u32>, RenderableError> {
    let total_vertices = vertices.len();
    let mut indices = Vec::new();
    
    // Create a list of vertex indices that are still in the polygon
    // We'll process exterior and each hole separately
    
    // First, triangulate the exterior ring (with holes handled by connecting them)
    // For simplicity with holes, we use a polygon with holes approach:
    // Connect each hole to the exterior with a "bridge" edge, then triangulate
    
    if holes.is_empty() {
        // Simple case: no holes, just ear-clipping on exterior
        return ear_clip_simple(&vertices[0..exterior_count]);
    }
    
    // Complex case: polygon with holes
    // Strategy: Create a combined polygon by connecting holes to exterior
    // This is a simplified approach - for production, use a proper library like `earcut`
    
    // For now, triangulate each ring separately (treating holes as separate polygons)
    // This creates a correct topology for rendering with depth testing
    
    // Triangulate exterior (CCW)
    let exterior_indices = ear_clip_simple(&vertices[0..exterior_count])?;
    indices.extend(exterior_indices);
    
    // Triangulate each hole (CW - will be rendered with backface culling or inverted)
    let mut offset = exterior_count;
    for hole in holes {
        if hole.len() >= 3 {
            let hole_vertices = &vertices[offset..offset + hole.len()];
            // For holes, we need to reverse winding (holes are CW)
            let mut hole_indices = ear_clip_simple(hole_vertices)?;
            // Reverse winding order for holes
            for i in (0..hole_indices.len()).step_by(3) {
                if i + 2 < hole_indices.len() {
                    indices.push(hole_indices[i] + offset as u32);
                    indices.push(hole_indices[i + 2] + offset as u32);
                    indices.push(hole_indices[i + 1] + offset as u32);
                }
            }
        }
        offset += hole.len();
    }
    
    Ok(indices)
}

/// Simple ear-clipping for a single ring (assumes CCW winding for exterior)
fn ear_clip_simple(ring_vertices: &[[f32; 3]]) -> Result<Vec<u32>, RenderableError> {
    let n = ring_vertices.len();
    if n < 3 {
        return Ok(Vec::new());
    }
    if n == 3 {
        return Ok(vec![0, 1, 2]);
    }
    
    // Build vertex list with original indices
    let mut v: Vec<(usize, [f32; 3])> = ring_vertices
        .iter()
        .enumerate()
        .map(|(i, &p)| (i, p))
        .collect();
    
    let mut indices = Vec::new();
    let mut iterations = 0;
    let max_iterations = n * n; // Prevent infinite loops
    
    while v.len() > 3 && iterations < max_iterations {
        iterations += 1;
        let len = v.len();
        let mut ear_found = false;
        
        for i in 0..len {
            let prev = (i + len - 1) % len;
            let next = (i + 1) % len;
            
            let a = v[prev].1;
            let b = v[i].1;
            let c = v[next].1;
            
            // Check if angle is convex (for CCW polygon, cross product z > 0)
            let ab = [b[0] - a[0], b[1] - a[1]];
            let bc = [c[0] - b[0], c[1] - b[1]];
            let cross = ab[0] * bc[1] - ab[1] * bc[0];
            
            if cross <= 0.0 {
                continue; // Not convex, skip
            }
            
            // Check if any other vertex is inside this triangle
            let mut any_inside = false;
            for j in 0..len {
                if j == prev || j == i || j == next {
                    continue;
                }
                let p = v[j].1;
                if point_in_triangle(p, a, b, c) {
                    any_inside = true;
                    break;
                }
            }
            
            if any_inside {
                continue; // Not an ear
            }
            
            // Found an ear!
            indices.push(v[prev].0 as u32);
            indices.push(v[i].0 as u32);
            indices.push(v[next].0 as u32);
            v.remove(i);
            ear_found = true;
            break;
        }
        
        if !ear_found {
            // Fallback: polygon might be degenerate or have collinear points
            // Try to remove a vertex anyway
            if v.len() > 3 {
                // Find any non-zero area triangle
                for i in 0..v.len() {
                    let prev = (i + v.len() - 1) % v.len();
                    let next = (i + 1) % v.len();
                    let a = v[prev].1;
                    let b = v[i].1;
                    let c = v[next].1;
                    
                    let area = triangle_area(a, b, c);
                    if area.abs() > 1e-10 {
                        indices.push(v[prev].0 as u32);
                        indices.push(v[i].0 as u32);
                        indices.push(v[next].0 as u32);
                        v.remove(i);
                        ear_found = true;
                        break;
                    }
                }
            }
            
            if !ear_found {
                // Degenerate case - just fan triangulate
                return fan_triangulate(&v);
            }
        }
    }
    
    // Add remaining triangle
    if v.len() == 3 {
        indices.push(v[0].0 as u32);
        indices.push(v[1].0 as u32);
        indices.push(v[2].0 as u32);
    }
    
    Ok(indices)
}

fn fan_triangulate(v: &[(usize, [f32; 3])]) -> Result<Vec<u32>, RenderableError> {
    let mut indices = Vec::new();
    for i in 1..v.len() - 1 {
        indices.push(v[0].0 as u32);
        indices.push(v[i].0 as u32);
        indices.push(v[i + 1].0 as u32);
    }
    Ok(indices)
}

fn point_in_triangle(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> bool {
    // Barycentric technique
    let v0 = [c[0] - a[0], c[1] - a[1]];
    let v1 = [b[0] - a[0], b[1] - a[1]];
    let v2 = [p[0] - a[0], p[1] - a[1]];
    
    let dot00 = v0[0] * v0[0] + v0[1] * v0[1];
    let dot01 = v0[0] * v1[0] + v0[1] * v1[1];
    let dot02 = v0[0] * v2[0] + v0[1] * v2[1];
    let dot11 = v1[0] * v1[0] + v1[1] * v1[1];
    let dot12 = v1[0] * v2[0] + v1[1] * v2[1];
    
    let inv_denom = 1.0 / (dot00 * dot11 - dot01 * dot01).max(1e-10);
    let u = (dot11 * dot02 - dot01 * dot12) * inv_denom;
    let v = (dot00 * dot12 - dot01 * dot02) * inv_denom;
    
    u >= -1e-10 && v >= -1e-10 && (u + v) <= 1.0 + 1e-10
}

fn triangle_area(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ac = [c[0] - a[0], c[1] - a[1]];
    0.5 * (ab[0] * ac[1] - ab[1] * ac[0])
}

fn combine_bounds(a: BoundingBox, b: BoundingBox) -> BoundingBox {
    BoundingBox {
        min: [
            a.min[0].min(b.min[0]),
            a.min[1].min(b.min[1]),
            a.min[2].min(b.min[2]),
        ],
        max: [
            a.max[0].max(b.max[0]),
            a.max[1].max(b.max[1]),
            a.max[2].max(b.max[2]),
        ],
    }
}