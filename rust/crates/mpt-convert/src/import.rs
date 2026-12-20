//! `mpt import`: read a LandXML, CityGML or IFC file and report what it holds.

use anyhow::{Context, Result};
use engineering_interop::import::import_bytes;
use engineering_interop::primitives::InteropGeometry;
use serde_json::json;
use std::path::Path;

pub fn run(input: &Path, out: Option<&Path>) -> Result<()> {
    let bytes = std::fs::read(input).with_context(|| input.display().to_string())?;
    let r = import_bytes(&bytes).with_context(|| input.display().to_string())?;
    let features: Vec<_> = r
        .features
        .iter()
        .map(|f| {
            let mut m = json!({ "type": format!("{:?}", f.feature_type), "properties": f.properties });
            let mut set = |k: &str, v: serde_json::Value| m[k] = v;
            match &f.geometry {
                InteropGeometry::Surface(s) => {
                    let (area, plan) = s.areas();
                    set("triangles", s.triangles.as_ref().map_or(0, Vec::len).into());
                    set("area", area.into());
                    set("plan_area", plan.into());
                    set("volume", s.closed_volume().into());
                }
                InteropGeometry::Parcel(p) => set("area", p.area.into()),
                InteropGeometry::Alignment(a) => set("length", a.horizontal.iter().map(|e| e.length).sum::<f64>().into()),
                _ => {}
            }
            let crs = f.crs.as_ref().map(|c| format!("{}:{}", c.authority, c.code));
            (m, crs, f)
        })
        .collect();
    let mut report = json!({
        "format": format!("{:?}", r.format),
        "crs": features.iter().find_map(|(_, c, _)| c.clone()),
        "statistics": r.statistics,
        "warnings": r.warnings,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    if let Some(out) = out {
        let all: Result<Vec<_>> = features
            .into_iter()
            .map(|(mut m, _, f)| {
                m["geometry"] = serde_json::to_value(&f.geometry)?;
                Ok(m)
            })
            .collect();
        report["features"] = all?.into();
        std::fs::write(out, serde_json::to_vec(&report)?)?;
    }
    Ok(())
}
