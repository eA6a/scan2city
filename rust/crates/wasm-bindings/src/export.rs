//! Exporting the ground, an imported file or a cut/fill map in any format of
//! `engineering_interop::export`, and cut and fill between the ground and a design surface.

use crate::engineering::{terrain_mesh, Projected};
use engineering_interop::export::{self, Format, Holds, Line, Notes, Raster, Scene, Surface, CONTOURS};
use engineering_interop::import::import_bytes;
use engineering_terrain::earthwork::{self, cut_fill, CutFill, Triangles};
use serde::{Deserialize, Serialize};

pub struct Exported {
    pub bytes: Vec<u8>,
    pub extension: &'static str,
    /// What the file does not hold, or its reader should know.
    pub notes: Notes,
}

pub(crate) fn write(format: &Format, scene: &Scene) -> Result<Exported, String> {
    let (bytes, notes) = export::write(format, scene).map_err(|e| e.to_string())?;
    Ok(Exported { bytes, extension: format.extension, notes })
}

/// The formats and what each can hold, for a menu.
pub fn formats_json() -> String {
    serde_json::to_string(export::FORMATS).unwrap_or_default()
}

#[derive(Deserialize)]
pub struct ExportRequest {
    /// Ground points [x, z, height] in the tileset's local metres (z points grid south).
    pub points: Vec<[f64; 3]>,
    /// An id of `engineering_interop::export::FORMATS`.
    pub format: String,
    pub name: String,
    /// Missing: the file keeps local coordinates and names no CRS.
    pub projected: Option<Projected>,
    /// Contours to include where the format holds lines; 0 = none.
    #[serde(default)]
    pub contour_interval: f64,
    /// Cell of a grid format, metres (default 1).
    pub cell: Option<f64>,
}

fn sample(s: &Surface, cell: Option<f64>) -> Result<Raster, String> {
    let r = earthwork::Raster::sample(&Triangles { points: &s.points, faces: &s.faces }, cell.unwrap_or(1.0)).map_err(|e| format!("grid: {e}"))?;
    if r.covered_twice * 1000 > r.z.len() {
        return Err("the model has several heights in one place; a grid holds one".into());
    }
    Ok(Raster { west: r.west, north: r.north, cell: r.cell, columns: r.columns, rows: r.rows, values: r.z })
}

/// The ground of an area.
pub fn terrain_export(req: &ExportRequest) -> Result<Exported, String> {
    let format = export::format(&req.format).map_err(|e| e.to_string())?;
    let with_lines = format.lines || format.id == "landxml";
    // the TIN is built in the local frame, where coordinates are small; northing = -z
    let pts: Vec<[f64; 3]> = req.points.iter().map(|p| [p[0], -p[1], p[2]]).collect();
    let (points, faces, contours) = terrain_mesh(&pts, if with_lines { req.contour_interval } else { 0.0 })?;
    let mut scene = Scene {
        name: req.name.clone(),
        epsg: req.projected.as_ref().map(|p| p.epsg),
        origin: req.projected.as_ref().map_or([0.0; 3], |p| p.origin),
        lines: contours
            .into_iter()
            .map(|c| Line {
                name: format!("{:.3}", c.z + req.projected.as_ref().map_or(0.0, |p| p.origin[2])),
                layer: if c.index { format!("{CONTOURS}_index") } else { CONTOURS.into() },
                rings: vec![c.coords.iter().map(|p| [p[0], p[1], c.z]).collect()],
                closed: false,
            })
            .collect(),
        ..Default::default()
    };
    let surface = Surface { name: req.name.clone(), layer: "Terrain".into(), points, faces };
    if format.raster {
        let mut r = sample(&surface, req.cell)?;
        r.values.iter_mut().for_each(|v| *v += scene.origin[2]);
        scene.raster = Some(r);
    } else if format.surfaces != Holds::None {
        scene.surfaces.push(surface);
    } else if scene.lines.is_empty() {
        scene.points = pts.iter().enumerate().map(|(i, p)| ((i + 1).to_string(), *p)).collect();
    }
    write(format, &scene)
}

/// A LandXML, CityGML or IFC file in another format, in its own coordinates. Grid formats sample
/// its only surface.
pub fn convert(bytes: &[u8], name: &str, format: &str, cell: Option<f64>) -> Result<Exported, String> {
    let format = export::format(format).map_err(|e| e.to_string())?;
    let r = import_bytes(bytes).map_err(|e| e.to_string())?;
    let mut scene = Scene::from_import(name, &r);
    if format.raster {
        let [surface] = &scene.surfaces[..] else {
            return Err(format!("a grid takes one surface; the file has {}", scene.surfaces.len()));
        };
        let mut grid = sample(surface, cell)?;
        grid.values.iter_mut().for_each(|v| *v += scene.origin[2]);
        scene.raster = Some(grid);
        scene.surfaces.clear();
    }
    let mut out = write(format, &scene)?;
    out.notes.extend(r.warnings.iter().map(|w| format!("not read from the file: {w}")));
    Ok(out)
}

#[derive(Deserialize)]
pub struct EarthworkRequest {
    /// Existing ground [x, z, height], local metres.
    pub ground: Vec<[f64; 3]>,
    /// Design surface as drawn (`ImportReport::positions`): x, height, z.
    pub positions: Vec<f64>,
    pub indices: Vec<u32>,
    /// Cell of the difference map (default: about 1/250 of the extent).
    pub cell: Option<f64>,
}

/// Design − ground on a grid, rows from north to south, and the design's own height.
#[derive(Serialize, Deserialize, Clone)]
pub struct DifferenceMap {
    /// Local x of the west edge and −z of the north edge.
    pub west: f64,
    pub north: f64,
    pub cell: f64,
    pub columns: usize,
    pub rows: usize,
    pub dz: Vec<Option<f64>>,
    #[serde(default)]
    pub design: Vec<Option<f64>>,
}

#[derive(Serialize)]
pub struct EarthworkReport {
    pub cut: f64,
    pub fill: f64,
    /// Fill − cut: positive when soil has to be brought in. No swell or shrinkage.
    pub net: f64,
    pub cut_area: f64,
    pub fill_area: f64,
    pub max_cut: f64,
    pub max_fill: f64,
    pub design_area: f64,
    /// Part of the design over measured ground.
    pub compared_area: f64,
    pub map: DifferenceMap,
}

/// 1, 2 or 5 times a power of ten, at least `v`.
fn round_up(v: f64) -> f64 {
    let p = 10f64.powf(v.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * p).find(|c| *c >= v * (1.0 - 1e-9)).unwrap_or(10.0 * p)
}

pub fn earthwork_report(req: &EarthworkRequest) -> Result<EarthworkReport, String> {
    let ground: Vec<[f64; 3]> = req.ground.iter().map(|p| [p[0], -p[1], p[2]]).collect();
    let (points, faces, _) = terrain_mesh(&ground, 0.0)?;
    let ground = Triangles { points: &points, faces: &faces };
    let positions: Vec<[f64; 3]> = req.positions.chunks_exact(3).map(|p| [p[0], -p[2], p[1]]).collect();
    let triangles: Vec<[u32; 3]> = req.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
    let design = Triangles { points: &positions, faces: &triangles };

    let CutFill { cut, fill, cut_area, fill_area, max_cut, max_fill, design_area, compared_area } = cut_fill(&ground, &design).map_err(|e| e.to_string())?;
    let cell = req.cell.unwrap_or_else(|| {
        let used = || req.indices.iter().filter_map(|&i| positions.get(i as usize));
        let side = |k: usize| used().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max) - used().map(|p| p[k]).fold(f64::INFINITY, f64::min);
        round_up((side(0).max(side(1)) / 250.0).max(0.05))
    });
    let r = earthwork::Raster::sample(&design, cell).map_err(|e| e.to_string())?;
    let below = r.sample_like(&ground).map_err(|e| e.to_string())?;
    let some = |v: f64| (!v.is_nan()).then_some(v);
    Ok(EarthworkReport {
        cut,
        fill,
        net: fill - cut,
        cut_area,
        fill_area,
        max_cut,
        max_fill,
        design_area,
        compared_area,
        map: DifferenceMap {
            west: r.west,
            north: r.north,
            cell: r.cell,
            columns: r.columns,
            rows: r.rows,
            dz: r.z.iter().zip(&below).map(|(d, g)| some(d - g)).collect(),
            design: r.z.iter().map(|z| some(*z)).collect(),
        },
    })
}

#[derive(Deserialize)]
pub struct MapExportRequest {
    pub map: DifferenceMap,
    pub format: String,
    pub name: String,
    pub projected: Option<Projected>,
}

/// The cut/fill map as a grid file: metres, positive where the design is above the ground.
pub fn map_export(req: &MapExportRequest) -> Result<Exported, String> {
    let m = &req.map;
    let values = m.dz.iter().map(|v| v.unwrap_or(f64::NAN)).collect();
    let scene = Scene {
        name: req.name.clone(),
        epsg: req.projected.as_ref().map(|p| p.epsg),
        origin: req.projected.as_ref().map_or([0.0; 3], |p| p.origin),
        raster: Some(Raster { west: m.west, north: m.north, cell: m.cell, columns: m.columns, rows: m.rows, values }),
        ..Default::default()
    };
    let mut out = write(export::format(&req.format).map_err(|e| e.to_string())?, &scene)?;
    out.notes.push("values: design minus ground, metres; fill is positive".into());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{import_report, ImportRequest};

    fn projected() -> Option<Projected> {
        Some(Projected { epsg: 2193, origin: [1000.0, 2000.0, 100.0] })
    }

    fn ground() -> Vec<[f64; 3]> {
        (0..=10).flat_map(|i| (0..=10).map(move |j| [i as f64 * 4.0 - 20.0, j as f64 * 4.0 - 20.0, 5.0 + 0.1 * (i as f64 * 4.0 - 20.0)])).collect()
    }

    #[test]
    fn the_ground_in_every_format() {
        for f in export::FORMATS {
            for contour_interval in [0.0, 1.0] {
                let r = ExportRequest { points: ground(), format: f.id.into(), name: "g".into(), projected: projected(), contour_interval, cell: Some(2.0) };
                let out = terrain_export(&r).unwrap_or_else(|e| panic!("{}: {e}", f.id));
                assert!(!out.notes.iter().any(|n| n.contains("left out")), "{} {:?}", f.id, out.notes);
            }
        }
        // the grid holds real heights: 5 + 0.1 x + 100 at x = -19
        let r = ExportRequest { points: ground(), format: "asc".into(), name: "g".into(), projected: projected(), contour_interval: 0.0, cell: Some(2.0) };
        let text = String::from_utf8(terrain_export(&r).unwrap().bytes).unwrap();
        assert!(text.contains("xllcorner 980.0000\nyllcorner 1980.0000\n") && text.contains("\n103.100 103.300 "), "{text}");
    }

    /// A platform at 5 m, 20 m wide, on ground rising 1 in 10: 100 m³ each way.
    #[test]
    fn earthwork_of_an_imported_platform() {
        let pad = [[-10.0, -10.0, 5.0], [10.0, -10.0, 5.0], [10.0, 10.0, 5.0], [-10.0, 10.0, 5.0]].to_vec();
        let file = terrain_export(&ExportRequest { points: pad, format: "landxml".into(), name: "pad".into(), projected: projected(), contour_interval: 0.0, cell: None }).unwrap().bytes;
        let place = ImportRequest { projected: projected(), bounds: [-50.0, -50.0, 50.0, 50.0], centre: [0.0, 0.0], ground: 0.0 };
        let i = import_report(&file, &place).unwrap();
        assert_eq!(i.items[0].faces, Some([0, 2]));
        let r = earthwork_report(&EarthworkRequest { ground: ground(), positions: i.positions.iter().map(|v| *v as f64).collect(), indices: i.indices, cell: Some(1.0) }).unwrap();
        for (got, expected) in [(r.cut, 100.0), (r.fill, 100.0), (r.net, 0.0), (r.max_cut, 1.0), (r.max_fill, 1.0), (r.design_area, 400.0), (r.compared_area, 400.0)] {
            assert!((got - expected).abs() < 1e-3, "{got} {expected}");
        }
        // west, where the ground is low, is fill
        assert!((r.map.dz[0].unwrap() - 0.95).abs() < 1e-3 && (r.map.dz[19].unwrap() + 0.95).abs() < 1e-3);
        let out = map_export(&MapExportRequest { map: r.map, format: "asc".into(), name: "d".into(), projected: projected() }).unwrap();
        assert!(String::from_utf8(out.bytes).unwrap().contains("xllcorner 990.0000\nyllcorner 1990.0000\n"));

        // and the file itself converts, in place
        let dxf = String::from_utf8(convert(&file, "pad", "dxf", None).unwrap().bytes).unwrap();
        assert!(dxf.contains("990.0000") && dxf.contains("105.0000"));
        assert!(convert(&file, "pad", "geojson", None).is_err());
        assert_eq!(convert(&file, "pad", "tif", Some(5.0)).unwrap().extension, "tif");
        assert_eq!([0.031, 0.2, 4.0, 51.0].map(round_up), [0.05, 0.2, 5.0, 100.0]);
    }
}
