//! Synthetic LoD2 benchmark (`mpt bench`): a seeded procedural town whose roofs are built by the
//! same generator the renderers use (`mpt-lod2`), so the truth is exact. A simulated airborne
//! survey of it goes through reconstruction and LoD2 fitting, and the result is validated against
//! the truth (footprints, roof shapes, ridge directions, pitches, heights).
//!
//! The town: rectangle, L, T and U footprints at random orientations; every roof shape; pitches
//! 15–45°; eaves 3–9 m; some trees overhanging the roofs.

use crate::lidar::Cloud;
use crate::mesh::MeshData;
use crate::reconstruct::{reconstruct, ReconOptions, Reconstruction};
use crate::survey::{simulate, SurveyOptions};
use crate::validate::{self, Bldg, Report, P2};
use anyhow::Result;
use mpt_format::Material;
use mpt_lod2::{Roof, RoofShape};
use serde_json::json;
use std::path::Path;

/// One building of the synthetic town.
#[derive(Debug, Clone)]
pub struct Truth {
    pub id: usize,
    /// plan frame (x east, y north), metres
    pub rings: Vec<Vec<P2>>,
    pub roof: Roof,
    pub footprint: &'static str,
}

impl Truth {
    pub fn bldg(&self) -> Bldg {
        let r = &self.roof;
        Bldg {
            id: format!("t{}", self.id),
            rings: self.rings.clone(),
            shape: Some(r.shape.name().into()),
            height: Some(r.height),
            roof_height: Some(r.roof_height),
            direction: r.direction,
            angle: r.angle,
        }
    }
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
}

/// The town: `n` buildings on a 48 m grid. Roof shapes cycle so every class is represented.
pub fn town(seed: u64, n: usize) -> (Vec<Truth>, MeshData) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let cols = (n as f64).sqrt().ceil() as usize;
    let mut mesh = MeshData::default();
    mesh.materials = vec![
        Material { name: "walls".into(), base_color: [0.9, 0.88, 0.84, 1.0], roughness: 0.9, ..Default::default() },
        Material { name: "roofs".into(), base_color: [0.7, 0.4, 0.3, 1.0], roughness: 0.8, ..Default::default() },
        Material { name: "tree canopy".into(), base_color: [0.2, 0.5, 0.2, 1.0], roughness: 1.0, ..Default::default() },
    ];
    let mut truths = Vec::with_capacity(n);
    for k in 0..n {
        let shape = RoofShape::ALL[k % RoofShape::ALL.len()];
        // footprint (unrotated, long axis along x), wing width w
        let w = rng.range(6.0, 10.0);
        let complex_ok = matches!(shape, RoofShape::Flat | RoofShape::Gable | RoofShape::Hipped);
        let pick = if complex_ok { rng.f() } else { 0.0 };
        let (kind, ring): (&'static str, Vec<P2>) = if shape == RoofShape::Pyramidal {
            let s = rng.range(8.0, 13.0);
            ("square", vec![[0.0, 0.0], [s, 0.0], [s, s * rng.range(0.9, 1.0)], [0.0, s * rng.range(0.9, 1.0)]])
        } else if pick < 0.55 {
            let l = rng.range(1.4, 2.4) * w;
            ("rectangle", vec![[0.0, 0.0], [l, 0.0], [l, w], [0.0, w]])
        } else if pick < 0.7 {
            let (l, d) = (rng.range(2.0, 2.6) * w, rng.range(1.8, 2.4) * w);
            ("L", vec![[0.0, 0.0], [l, 0.0], [l, w], [w, w], [w, d], [0.0, d]])
        } else if pick < 0.85 {
            let (l, d) = (rng.range(2.4, 3.0) * w, rng.range(1.8, 2.4) * w);
            let c = (l - w) / 2.0;
            ("T", vec![[c, 0.0], [c + w, 0.0], [c + w, d - w], [l, d - w], [l, d], [0.0, d], [0.0, d - w], [c, d - w]])
        } else {
            let (l, d) = (rng.range(2.8, 3.4) * w, rng.range(1.8, 2.4) * w);
            ("U", vec![[0.0, 0.0], [l, 0.0], [l, d], [l - w, d], [l - w, w], [w, w], [w, d], [0.0, d]])
        };
        let rot = rng.range(0.0, std::f64::consts::PI);
        let (cx, cy) = ((k % cols) as f64 * 48.0, (k / cols) as f64 * 48.0);
        let ring: Vec<P2> = ring.iter().map(|p| [cx + p[0] * rot.cos() - p[1] * rot.sin(), cy + p[0] * rot.sin() + p[1] * rot.cos()]).collect();
        // long axis azimuth (clockwise from north) of the unrotated x axis
        let long_az = rot.cos().atan2(rot.sin()).to_degrees().rem_euclid(180.0);
        let pitch = match shape {
            RoofShape::Skillion => rng.range(8.0, 20.0),
            RoofShape::Flat => 0.0,
            _ => rng.range(15.0, 45.0),
        };
        let span = match shape {
            RoofShape::Skillion => w,
            RoofShape::Pyramidal => (ring[1][0] - ring[0][0]).hypot(ring[1][1] - ring[0][1]) / 2.0,
            _ => w / 2.0,
        };
        let roof_height = if shape == RoofShape::Flat { 0.0 } else { span * pitch.to_radians().tan() };
        let eave = rng.range(3.0, 9.0);
        let direction = match (shape, kind) {
            (RoofShape::Gable | RoofShape::Hipped | RoofShape::HalfHipped, "rectangle") => Some(long_az),
            (RoofShape::Skillion, _) => Some((long_az + if rng.f() < 0.5 { 90.0 } else { 270.0 }).rem_euclid(360.0)),
            _ => None,
        };
        let roof = Roof { shape, height: eave + roof_height, min_height: 0.0, roof_height, direction, angle: if shape == RoofShape::Flat { None } else { Some(pitch) }, across: false };
        let mut m = mpt_lod2::Mesh::default();
        mpt_lod2::build(&[ring.clone()], &roof, k as u32, &mut m);
        push_lod2(&mut mesh, &m);
        // a tree over one corner of every fifth building
        if k % 5 == 2 {
            let c = ring[0];
            canopy(&mut mesh, [c[0], c[1]], 3.0, eave.max(4.0) * 0.9);
        }
        truths.push(Truth { id: k, rings: vec![ring], roof, footprint: kind });
    }
    (truths, mesh)
}

/// mpt-lod2 output (plan frame, z up) into a MeshData (x east, y up, z south): walls 0, roofs 1.
fn push_lod2(mesh: &mut MeshData, m: &mpt_lod2::Mesh) {
    for surface in [mpt_lod2::WALL, mpt_lod2::ROOF] {
        let mut pos = Vec::new();
        let mut idx = Vec::new();
        for t in m.idx.chunks_exact(3) {
            if m.verts[t[0] as usize].surface() != surface {
                continue;
            }
            for &i in t {
                let p = m.verts[i as usize].pos;
                idx.push(pos.len() as u32);
                pos.push([p[0] as f64, p[2] as f64, -(p[1] as f64)]);
            }
        }
        if !idx.is_empty() {
            // (x, y, z) → (x, z, −y) is a rotation: the winding stays outward
            mesh.push(surface as u32, &pos, None, None, None, None, &idx);
        }
    }
}

/// An octahedral tree canopy (material 2) centred over plan point `c`.
fn canopy(mesh: &mut MeshData, c: P2, r: f64, y: f64) {
    let (x, z) = (c[0], -c[1]);
    let pos = vec![[x + r, y, z], [x - r, y, z], [x, y, z + r], [x, y, z - r], [x, y + r, z], [x, y - r * 0.6, z]];
    let idx = [4, 0, 3, 4, 3, 1, 4, 1, 2, 4, 2, 0, 5, 3, 0, 5, 1, 3, 5, 2, 1, 5, 0, 2];
    mesh.push(2, &pos, None, None, None, None, &idx);
}

/// Roof triangles of each reconstructed building, plan frame (x east, y north, z up, absolute).
pub fn roof_triangles(rec: &Reconstruction) -> Vec<Vec<[[f64; 3]; 3]>> {
    let mesh = &rec.mesh;
    let mut out: Vec<Vec<[[f64; 3]; 3]>> = vec![vec![]; rec.buildings.len()];
    let Some(fid) = &mesh.fid else { return out };
    for (mat, idx) in &mesh.groups {
        if *mat != 1 {
            continue;
        }
        for t in idx.chunks_exact(3) {
            let f = fid[t[0] as usize] as usize;
            if f < out.len() {
                out[f].push([t[0], t[1], t[2]].map(|v| {
                    let p = mesh.pos[v as usize];
                    [p[0], -p[2], p[1]]
                }));
            }
        }
    }
    out
}

/// Footprints (plan frame) of reconstructed buildings, as `mpt extract` traces them.
pub fn outlines(rec: &Reconstruction) -> Vec<Option<Vec<Vec<P2>>>> {
    let mesh = &rec.mesh;
    let Some(fid) = &mesh.fid else { return vec![None; rec.buildings.len()] };
    let mut tris: Vec<Vec<[[f64; 2]; 3]>> = vec![vec![]; rec.buildings.len()];
    for (mat, idx) in &mesh.groups {
        if *mat != 1 {
            continue;
        }
        for t in idx.chunks_exact(3) {
            let f = fid[t[0] as usize] as usize;
            if f < tris.len() {
                tris[f].push([t[0], t[1], t[2]].map(|v| [mesh.pos[v as usize][0], mesh.pos[v as usize][2]]));
            }
        }
    }
    rec.buildings
        .iter()
        .map(|b| {
            let ts = tris.get(b.id as usize)?;
            if ts.is_empty() {
                return None;
            }
            let poly = crate::extract::building_outline(ts, b.orientation_deg)?;
            Some(poly.into_iter().map(|r| r.into_iter().map(|p| [p[0], -p[1]]).collect()).collect())
        })
        .collect()
}

/// The extracted buildings of a reconstruction, with their fitted LoD2 attributes.
pub fn extracted(rec: &Reconstruction, cloud: &Cloud) -> Vec<Bldg> {
    // building-candidate points in the plan frame (x east, y north, z up)
    let pts: Vec<[f64; 3]> = cloud
        .pos
        .iter()
        .zip(&cloud.class)
        .filter(|(_, c)| !matches!(**c, 2 | 3 | 4 | 5 | 7 | 9 | 18))
        .map(|(p, _)| [p[0] as f64, -p[2] as f64, p[1] as f64])
        .collect();
    rec.buildings
        .iter()
        .zip(outlines(rec))
        .filter_map(|(b, poly)| {
            let rings = poly?;
            let measured = crate::lod2_fit::Surface::from_points(&rings, pts.iter().map(|p| [p[0], p[1], p[2] - b.base]));
            let l = crate::lod2_fit::fit_verified(b, &rings, &measured);
            if std::env::var("MPT_BENCH_DEBUG").is_ok_and(|v| !v.is_empty()) {
                eprintln!("b{} -> {} {:?}
  joins {:?}", b.id, l.shape_name(), l, b.joins);
                for p in &b.planes {
                    eprintln!("  slope {:.1} aspect {:.1} area {:.1} low {:.2} high {:.2} rmse {:.3}", p.slope_deg, p.aspect_deg, p.area_m2, p.low, p.high, p.rmse);
                }
            }
            Some(Bldg {
                id: format!("b{}", b.id),
                rings,
                shape: Some(l.shape_name().into()),
                height: Some(l.height),
                roof_height: Some(l.roof_height),
                direction: l.direction,
                angle: Some(l.angle),
            })
        })
        .collect()
}

/// One benchmark run: survey, reconstruct, fit, validate.
pub fn run_one(truth: &[Truth], mesh: &MeshData, spacing: f64, noise: f64, seed: u64) -> (Report, Vec<Bldg>, Cloud) {
    let cloud = simulate(mesh, &SurveyOptions { spacing, noise, margin: 8.0, seed });
    let rec = reconstruct(&cloud, &ReconOptions::default());
    let tested = extracted(&rec, &cloud);
    let reference: Vec<Bldg> = truth.iter().map(|t| t.bldg()).collect();
    (validate::validate(&reference, &tested), tested, cloud)
}

#[derive(Debug, Clone)]
pub struct BenchOptions {
    pub seed: u64,
    pub buildings: usize,
    pub spacings: Vec<f64>,
    pub noises: Vec<f64>,
}

/// The full benchmark: every spacing × noise; report.json, report.md and per-run error layers.
pub fn bench(o: &BenchOptions, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let (truth, mesh) = town(o.seed, o.buildings);
    let frame = validate::Frame { origin: [0.0, 0.0], lonlat: false };
    let reference: Vec<Bldg> = truth.iter().map(|t| t.bldg()).collect();
    let truth_fc = json!({ "type": "FeatureCollection", "name": "truth", "features": truth.iter().map(|t| {
        let r = &t.roof;
        let mut ring = t.rings[0].clone();
        ring.push(ring[0]);
        json!({ "type": "Feature", "properties": { "id": format!("t{}", t.id), "footprint": t.footprint, "height": r.height, "roof:shape": r.shape.name(), "roof:height": r.roof_height, "roof:direction": r.direction, "roof:angle": r.angle },
                "geometry": { "type": "Polygon", "coordinates": [ring] } })
    }).collect::<Vec<_>>() });
    std::fs::write(out.join("truth.geojson"), serde_json::to_vec(&truth_fc)?)?;
    let mut runs = Vec::new();
    let mut md = format!("# mpt bench\n\nSynthetic town: {} buildings, seed {}. Truth from mpt-lod2; survey simulated; reconstruction + LoD2 fit with default options.\n\n", o.buildings, o.seed);
    for &spacing in &o.spacings {
        for &noise in &o.noises {
            let t0 = std::time::Instant::now();
            let (rep, tested, cloud) = run_one(&truth, &mesh, spacing, noise, o.seed);
            let secs = t0.elapsed().as_secs_f64();
            let name = format!("spacing {spacing} m, noise {noise} m ({} points, {secs:.1} s)", cloud.pos.len());
            eprintln!("{name}: shape accuracy {:.3}, IoU median {:.3}, ridge median {:.2}°, height median {:.3} m", rep.summary.shape_accuracy, rep.summary.iou_median, rep.summary.ridge_median_deg, rep.summary.height_median_m);
            md += &validate::markdown(&name, &rep.summary);
            md += "\n";
            let tag = format!("s{spacing}_n{noise}");
            std::fs::write(out.join(format!("validation_{tag}.geojson")), serde_json::to_vec(&validate::error_layer(&reference, &tested, &rep, &frame))?)?;
            runs.push(json!({ "spacing": spacing, "noise": noise, "points": cloud.pos.len(), "seconds": secs, "summary": rep.summary, "rows": rep.rows, "unmatched_tested": rep.unmatched_tested }));
        }
    }
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&json!({ "seed": o.seed, "buildings": o.buildings, "runs": runs }))?)?;
    std::fs::write(out.join("report.md"), md)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CI gate: a small town at a typical survey density meets the accuracy thresholds.
    #[test]
    fn synthetic_town_meets_thresholds() {
        let (truth, mesh) = town(7, 21);
        let (rep, _, _) = run_one(&truth, &mesh, 0.25, 0.03, 7);
        let s = &rep.summary;
        eprintln!("{}", validate::markdown("bench", s));
        for r in rep.rows.iter().filter(|r| r.shape.as_ref().is_some_and(|(a, b)| a != b) || r.iou.is_none_or(|v| v < 0.9)) {
            eprintln!("{} -> {:?} iou {:?} shape {:?} ridge {:?} h {:?}", r.reference, r.tested, r.iou, r.shape, r.ridge_err_deg, r.height_err_m);
        }
        assert!(s.completeness >= 0.95, "completeness {}", s.completeness);
        assert!(s.shape_accuracy >= 0.9, "roof shape accuracy {}", s.shape_accuracy);
        assert!(s.ridge_median_deg <= 5.0, "ridge median {}", s.ridge_median_deg);
        assert!(s.height_median_m <= 0.3, "height median {}", s.height_median_m);
        assert!(s.iou_median >= 0.9, "IoU median {}", s.iou_median);
    }
}

