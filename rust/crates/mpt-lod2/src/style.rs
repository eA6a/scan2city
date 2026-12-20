//! LoD2 paint properties and filter (MapLibre expressions, evaluated by `expr`) into the per-feature
//! colour table the native shaders read. Same layout and bytes as the web layer
//! (`src/map/lod2/style.ts`):
//! - RGBA8, `width` texels per row, 2 rows per `width` features: walls, then roofs;
//! - RGB as MapLibre holds colours (premultiplied by the colour's own alpha), A = alpha × opacity;
//! - filtered-out features get A = 0, which the shaders discard.

use serde_json::{json, Value as J};

use crate::expr::{eval, uses_feature, uses_zoom, Ctx, Props, Value};

pub const PROPERTIES: [&str; 5] = ["roof-color", "roof-opacity", "wall-color", "wall-opacity", "height-scale"];

pub fn default_paint(name: &str) -> J {
    match name {
        "roof-color" => json!(["match", ["get", "roof:shape"], "flat", "#9aa3ab", "gabled", "#b5553c", "hipped", "#a0603f", "half-hipped", "#9b4f3a", "mansard", "#6f5a4e", "pyramidal", "#8c6450", "skillion", "#7b8794", "#8a8a8a"]),
        "wall-color" => json!("#ece6dc"),
        _ => json!(1),
    }
}

/// A feature as the style sees it.
pub struct StyleFeature<'a> {
    pub id: Option<f64>,
    pub props: &'a Props,
}

#[derive(Clone, Debug)]
pub struct Style {
    paint: [J; 5],
    filter: Option<J>,
    /// bumps whenever a property or the filter changes
    pub revision: u64,
}

impl Default for Style {
    fn default() -> Self {
        Style { paint: PROPERTIES.map(default_paint), filter: None, revision: 0 }
    }
}

fn slot(name: &str) -> Result<usize, String> {
    PROPERTIES.iter().position(|&p| p == name).ok_or_else(|| format!("unknown LoD2 paint property {name}"))
}

impl Style {
    /// `{"paint": {...}, "filter": [...]}`; missing properties take the defaults.
    pub fn from_json(s: &str) -> Result<Style, String> {
        let j: J = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let mut st = Style::default();
        if let Some(p) = j.get("paint").and_then(J::as_object) {
            for (k, v) in p {
                st.set_paint(k, v.clone())?;
            }
        }
        if let Some(f) = j.get("filter") {
            st.set_filter(f.clone());
        }
        Ok(st)
    }

    pub fn set_paint(&mut self, name: &str, value: J) -> Result<(), String> {
        let i = slot(name)?;
        self.paint[i] = if value.is_null() { default_paint(name) } else { value };
        self.revision += 1;
        Ok(())
    }

    pub fn paint(&self, name: &str) -> Option<&J> {
        slot(name).ok().map(|i| &self.paint[i])
    }

    pub fn set_filter(&mut self, f: J) {
        self.filter = if f.is_null() { None } else { Some(f) };
        self.revision += 1;
    }

    /// True when some table value depends on zoom (re-evaluate on zoom change).
    pub fn zoom_dependent(&self) -> bool {
        self.paint[..4].iter().any(uses_zoom) || self.filter.as_ref().is_some_and(uses_zoom)
    }

    /// The height scale at a zoom (feature-constant expressions only; data-driven scales use 1).
    pub fn height_scale(&self, zoom: f64) -> f64 {
        let e = &self.paint[4];
        if uses_feature(e) {
            return 1.0;
        }
        let p = Props::new();
        match eval(e, &Ctx { zoom, id: None, props: &p }, false).as_num() {
            Some(v) if v.is_finite() => v.max(0.0),
            _ => 1.0,
        }
    }

    pub fn table_rows(n: usize, width: usize) -> usize {
        n.div_ceil(width).max(1) * 2
    }

    /// Fill `out` (width × `table_rows` × 4 bytes) for `features`.
    pub fn evaluate(&self, features: &[StyleFeature], zoom: f64, width: usize, out: &mut [u8]) {
        let need = width * Self::table_rows(features.len(), width) * 4;
        assert!(out.len() >= need, "table too small: {} < {need}", out.len());
        let put = |o: &mut [u8], c: Value, op: Value| {
            let c = c.to_color().unwrap_or([0.5, 0.5, 0.5, 1.0]);
            let op = op.as_num().filter(|v| v.is_finite()).map_or(1.0, |v| v.clamp(0.0, 1.0));
            let b = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            o[0] = b(c[0] * c[3]);
            o[1] = b(c[1] * c[3]);
            o[2] = b(c[2] * c[3]);
            o[3] = b(c[3] * op);
        };
        for (k, f) in features.iter().enumerate() {
            let row = k / width * 2;
            let wall = (row * width + k % width) * 4;
            let roof = wall + width * 4;
            let ctx = Ctx { zoom, id: f.id, props: f.props };
            if self.filter.as_ref().is_some_and(|e| !eval(e, &ctx, true).truthy()) {
                out[wall + 3] = 0;
                out[roof + 3] = 0;
                continue;
            }
            let [rc, ro, wc, wo, _] = &self.paint;
            put(&mut out[wall..wall + 4], eval(wc, &ctx, false), eval(wo, &ctx, false));
            put(&mut out[roof..roof + 4], eval(rc, &ctx, false), eval(ro, &ctx, false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(j: J) -> Props {
        j.as_object().unwrap().iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect()
    }

    /// The same cases as `src/map/lod2/lod2.test.ts` ('lod2 style'), byte for byte.
    #[test]
    fn same_table_as_the_web_layer() {
        let (a, b) = (props(json!({"roof:shape": "gabled", "height": 5})), props(json!({"roof:shape": "flat", "height": 20})));
        let feats = [StyleFeature { id: Some(1.0), props: &a }, StyleFeature { id: Some(2.0), props: &b }];
        let s = Style::from_json(r##"{"paint": {"roof-color": ["match", ["get", "roof:shape"], "gabled", "#ff0000", "#0000ff"], "wall-color": "#00ff00", "wall-opacity": 0.5}}"##).unwrap();
        let mut t = vec![0u8; 4 * Style::table_rows(2, 4) * 4];
        s.evaluate(&feats, 16.0, 4, &mut t);
        assert_eq!(&t[0..4], &[0, 255, 0, 128]);
        assert_eq!(&t[16..20], &[255, 0, 0, 255]);
        assert_eq!(&t[20..24], &[0, 0, 255, 255]);
        assert!(!s.zoom_dependent());

        let mut s = Style::from_json(r#"{"paint": {"roof-opacity": ["interpolate", ["linear"], ["zoom"], 14, 0, 16, 1]}, "filter": [">", ["get", "height"], 10]}"#).unwrap();
        s.evaluate(&feats, 15.0, 4, &mut t);
        assert_eq!(t[3], 0);
        assert_eq!(t[16 + 4 + 3], 128);
        assert!(s.zoom_dependent());
        let r = s.revision;
        s.set_paint("roof-color", json!(["interpolate", ["linear"], ["get", "height"], 0, "#000000", 20, "#ffffff"])).unwrap();
        assert!(s.revision > r);
        s.evaluate(&feats, 16.0, 4, &mut t);
        assert_eq!(t[16 + 4], 255);
        assert!(s.set_paint("nope", json!(1)).is_err());
    }

    #[test]
    fn height_scale_grows_buildings_in() {
        let mut s = Style::default();
        s.set_paint("height-scale", json!(["interpolate", ["linear"], ["zoom"], 14, 0, 15, 1])).unwrap();
        assert_eq!(s.height_scale(14.5), 0.5);
        s.set_paint("height-scale", json!(["get", "x"])).unwrap();
        assert_eq!(s.height_scale(14.5), 1.0);
    }
}
