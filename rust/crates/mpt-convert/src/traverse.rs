//! `mpt traverse`: adjust a closed-loop traverse from a CSV of stations.

use anyhow::{bail, Context, Result};
use master_plan_wasm::engineering::{traverse_report, TraverseLeg, TraverseRequest};
use std::path::Path;

/// Decimal degrees ("90.25") or degrees-minutes-seconds ("90-15-00", "90 15 00").
fn angle(s: &str) -> Option<f64> {
    let s = s.trim();
    let f: Vec<&str> = s.split(['-', ' ', '°', '\'', '"']).filter(|p| !p.is_empty()).collect();
    if let [d, m, sec] = f[..] {
        let (d, m, sec): (u32, u32, f64) = (d.parse().ok()?, m.parse().ok()?, sec.parse().ok()?);
        return (m < 60 && (0.0..60.0).contains(&sec)).then(|| d as f64 + m as f64 / 60.0 + sec / 3600.0);
    }
    s.parse().ok().filter(|v: &f64| v.is_finite())
}

/// "id, angle right, distance[, zenith]" lines; blank lines and a header are skipped.
fn parse(text: &str) -> Result<Vec<TraverseLeg>> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split([',', ';', '\t']).map(str::trim).collect();
        let leg = (|| {
            let zenith = match f.get(3) {
                Some(z) if !z.is_empty() => Some(angle(z)?),
                _ => None,
            };
            Some(TraverseLeg { id: f[0].into(), angle: angle(f.get(1)?)?, distance: f.get(2)?.parse().ok()?, zenith })
        })();
        match leg {
            Some(l) => out.push(l),
            None if i == 0 => {}
            None => bail!("line {}: {line:?}", i + 1),
        }
    }
    Ok(out)
}

pub struct Options<'a> {
    pub stations: &'a Path,
    /// "easting,northing[,height]"
    pub start: &'a str,
    pub azimuth: &'a str,
    pub transit: bool,
    pub method: Option<&'a str>,
    pub angular_tolerance: f64,
    pub min_precision: f64,
    pub out: Option<&'a Path>,
}

pub fn run(o: &Options) -> Result<()> {
    let start: Vec<f64> = o.start.split(',').map(|v| v.trim().parse()).collect::<Result<_, _>>().context("--start easting,northing[,height]")?;
    let (easting, northing, height) = match start[..] {
        [e, n] => (e, n, None),
        [e, n, h] => (e, n, Some(h)),
        _ => bail!("--start easting,northing[,height]"),
    };
    let text = std::fs::read_to_string(o.stations).with_context(|| o.stations.display().to_string())?;
    let r = traverse_report(&TraverseRequest {
        easting,
        northing,
        height,
        azimuth: angle(o.azimuth).context("--azimuth in degrees or d-m-s")?,
        stations: parse(&text).with_context(|| o.stations.display().to_string())?,
        transit: o.transit,
        method: o.method.map(str::to_string),
        angular_tolerance: Some(o.angular_tolerance),
        min_precision: Some(o.min_precision),
    })
    .map_err(anyhow::Error::msg)?;
    let precision = r.precision.map_or("exact".into(), |p| format!("1:{p:.0}"));
    println!(
        "length {:.3} m, angular misclosure {:.1}\", linear {:.3} m, precision {precision} {}; area {:.1} m²",
        r.length, r.angular_misclosure, r.linear_misclosure, if r.passes { "PASS" } else { "FAIL" }, r.area
    );
    for p in &r.points {
        let h = p.height.map_or(String::new(), |h| format!(" {h:>10.3}"));
        println!("{:<10} {:>14.3} {:>14.3}{h}  corr {:.3}", p.id, p.easting, p.northing, p.correction);
    }
    if let Some(out) = o.out {
        std::fs::write(out, serde_json::to_string_pretty(&r)?)?;
    }
    if !r.passes {
        bail!("traverse misclosure above tolerance");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles() {
        for s in ["90.25", "90-15-00", "90 15 00", "90°15'00\""] {
            assert_eq!(angle(s), Some(90.25), "{s}");
        }
        assert_eq!(angle("90-75-00"), None);
        assert_eq!(angle(""), None);
    }

    #[test]
    fn stations() {
        let s = parse("id,angle,dist\nA,90,100\n\nB,90-00-00,50,89.5\n").unwrap();
        assert_eq!((s.len(), s[0].zenith, s[1].zenith), (2, None, Some(89.5)));
        assert!(parse("A,90,100\nB,90,\n").is_err());
        assert!(parse("A,90,100\nB,90,50,x\n").is_err());
    }
}
