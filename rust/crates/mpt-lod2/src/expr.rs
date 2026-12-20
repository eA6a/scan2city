//! MapLibre style expressions, evaluated per feature: the subset LoD2 paint properties and filters
//! use, with MapLibre's semantics (checked against `@maplibre/maplibre-gl-style-spec` by the
//! fixtures in `tests/expr_fixtures.json`). Shared by the Android and iOS layers through the C
//! ABI, because MapLibre Native's mobile SDKs do not expose their C++ expression engine.
//!
//! Supported: literal, get, has, id, zoom, geometry-type, ==, !=, <, <=, >, >=, !, all, any, case,
//! match, coalesce, interpolate (linear, exponential, cubic-bezier), step, + - * / % ^, min, max,
//! abs, round, floor, ceil, sqrt, ln, log10, concat, downcase, upcase, in, length, at,
//! to-number, to-string, to-boolean, to-color, number, string, boolean, rgb, rgba; legacy filters
//! (`["==", "key", value]`, `["in", "key", ...]`, `["has", "key"]`).

use serde_json::Value as J;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    /// non-premultiplied RGBA, 0..1
    Color([f64; 4]),
    Array(Vec<Value>),
}

pub type Props = BTreeMap<String, Value>;

/// What an expression sees of a feature.
pub struct Ctx<'a> {
    pub zoom: f64,
    pub id: Option<f64>,
    pub props: &'a Props,
}

impl Value {
    pub fn from_json(j: &J) -> Value {
        match j {
            J::Null => Value::Null,
            J::Bool(b) => Value::Bool(*b),
            J::Number(n) => Value::Num(n.as_f64().unwrap_or(f64::NAN)),
            J::String(s) => Value::Str(s.clone()),
            J::Array(a) => Value::Array(a.iter().map(Value::from_json).collect()),
            J::Object(_) => Value::Null,
        }
    }
    pub fn truthy(&self) -> bool {
        // MapLibre's `!`/`all`/`any`/`case` need booleans; coerce like to-boolean
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Str(s) => !s.is_empty(),
            _ => true,
        }
    }
    pub fn as_num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }
    pub fn to_string_value(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Bool(b) => b.to_string(),
            Value::Num(n) => fmt_num(*n),
            Value::Str(s) => s.clone(),
            Value::Color(c) => format!("rgba({},{},{},{})", (c[0] * 255.0).round(), (c[1] * 255.0).round(), (c[2] * 255.0).round(), fmt_num(c[3])),
            Value::Array(a) => format!("[{}]", a.iter().map(|v| v.to_string_value()).collect::<Vec<_>>().join(",")),
        }
    }
    /// Coerce to a colour (strings are parsed as CSS colours).
    pub fn to_color(&self) -> Option<[f64; 4]> {
        match self {
            Value::Color(c) => Some(*c),
            Value::Str(s) => parse_color(s),
            Value::Array(a) if a.len() == 3 || a.len() == 4 => {
                let n: Vec<f64> = a.iter().filter_map(Value::as_num).collect();
                (n.len() == a.len()).then(|| [n[0] / 255.0, n[1] / 255.0, n[2] / 255.0, *n.get(3).unwrap_or(&1.0)])
            }
            _ => None,
        }
    }
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// CSS colour: #rgb, #rgba, #rrggbb, #rrggbbaa, rgb(), rgba(), hsl(), hsla(), common names.
pub fn parse_color(s: &str) -> Option<[f64; 4]> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        let d: Vec<u32> = h.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
        let f = |v: u32| v as f64 / 255.0;
        return match d.len() {
            3 | 4 => Some([f(d[0] * 17), f(d[1] * 17), f(d[2] * 17), if d.len() == 4 { f(d[3] * 17) } else { 1.0 }]),
            6 | 8 => Some([f(d[0] * 16 + d[1]), f(d[2] * 16 + d[3]), f(d[4] * 16 + d[5]), if d.len() == 8 { f(d[6] * 16 + d[7]) } else { 1.0 }]),
            _ => None,
        };
    }
    if let Some((name, rest)) = s.split_once('(') {
        let args: Vec<&str> = rest.trim_end_matches(')').split(|c| c == ',' || c == '/' || c == ' ').map(str::trim).filter(|a| !a.is_empty()).collect();
        let num = |a: &str, scale: f64| -> Option<f64> { a.strip_suffix('%').map_or_else(|| a.parse::<f64>().ok().map(|v| v / scale), |p| p.parse::<f64>().ok().map(|v| v / 100.0)) };
        let alpha = |i: usize| args.get(i).map_or(Some(1.0), |a| num(a, 1.0));
        return match name {
            "rgb" | "rgba" if args.len() >= 3 => Some([num(args[0], 255.0)?, num(args[1], 255.0)?, num(args[2], 255.0)?, alpha(3)?].map(|v| v.clamp(0.0, 1.0))),
            "hsl" | "hsla" if args.len() >= 3 => {
                let h = args[0].trim_end_matches("deg").parse::<f64>().ok()?.rem_euclid(360.0) / 360.0;
                let (sat, l) = (num(args[1], 100.0)?, num(args[2], 100.0)?);
                let q = if l < 0.5 { l * (1.0 + sat) } else { l + sat - l * sat };
                let p = 2.0 * l - q;
                let ch = |t: f64| {
                    let t = t.rem_euclid(1.0);
                    if t < 1.0 / 6.0 { p + (q - p) * 6.0 * t } else if t < 0.5 { q } else if t < 2.0 / 3.0 { p + (q - p) * (2.0 / 3.0 - t) * 6.0 } else { p }
                };
                Some([ch(h + 1.0 / 3.0), ch(h), ch(h - 1.0 / 3.0), alpha(3)?])
            }
            _ => None,
        };
    }
    let rgb = |r: u8, g: u8, b: u8| Some([r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0]);
    match s.as_str() {
        "transparent" => Some([0.0; 4]),
        "black" => rgb(0, 0, 0),
        "white" => rgb(255, 255, 255),
        "red" => rgb(255, 0, 0),
        "green" => rgb(0, 128, 0),
        "lime" => rgb(0, 255, 0),
        "blue" => rgb(0, 0, 255),
        "yellow" => rgb(255, 255, 0),
        "orange" => rgb(255, 165, 0),
        "purple" => rgb(128, 0, 128),
        "gray" | "grey" => rgb(128, 128, 128),
        "silver" => rgb(192, 192, 192),
        "brown" => rgb(165, 42, 42),
        "navy" => rgb(0, 0, 128),
        "teal" => rgb(0, 128, 128),
        "maroon" => rgb(128, 0, 0),
        "olive" => rgb(128, 128, 0),
        "beige" => rgb(245, 245, 220),
        "tan" => rgb(210, 180, 140),
        _ => None,
    }
}

/// True when the expression reads `["zoom"]` (its value changes with the camera).
pub fn uses_zoom(e: &J) -> bool {
    match e {
        J::Array(a) => a.first().and_then(J::as_str) == Some("zoom") || a.iter().any(uses_zoom),
        _ => false,
    }
}

/// True when the expression reads feature data.
pub fn uses_feature(e: &J) -> bool {
    match e {
        J::Array(a) => matches!(a.first().and_then(J::as_str), Some("get" | "has" | "id" | "geometry-type" | "properties")) || a.iter().any(uses_feature),
        _ => false,
    }
}

fn get(ctx: &Ctx, key: &str) -> Value {
    ctx.props.get(key).cloned().unwrap_or(Value::Null)
}

fn cmp(op: &str, a: &Value, b: &Value) -> bool {
    match op {
        "==" => a == b,
        "!=" => a != b,
        _ => {
            let o = match (a, b) {
                (Value::Num(x), Value::Num(y)) => x.partial_cmp(y),
                (Value::Str(x), Value::Str(y)) => Some(x.cmp(y)),
                _ => None,
            };
            match (op, o) {
                (_, None) => false,
                ("<", Some(o)) => o.is_lt(),
                ("<=", Some(o)) => o.is_le(),
                (">", Some(o)) => o.is_gt(),
                (">=", Some(o)) => o.is_ge(),
                _ => false,
            }
        }
    }
}

fn lerp(a: &Value, b: &Value, t: f64) -> Value {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => Value::Num(x + (y - x) * t),
        _ => match (a.to_color(), b.to_color()) {
            (Some(x), Some(y)) => Value::Color([0, 1, 2, 3].map(|i| x[i] + (y[i] - x[i]) * t)),
            _ => {
                if let (Value::Array(x), Value::Array(y)) = (a, b) {
                    Value::Array(x.iter().zip(y).map(|(p, q)| lerp(p, q, t)).collect())
                } else {
                    a.clone()
                }
            }
        },
    }
}

fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    // solve the curve's x(t) = x by Newton then bisection (as MapLibre's UnitBezier)
    let (cx, cy) = (3.0 * x1, 3.0 * y1);
    let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
    let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
    let sx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let mut t = x;
    for _ in 0..8 {
        let e = sx(t) - x;
        if e.abs() < 1e-6 {
            return ((ay * t + by) * t + cy) * t;
        }
        let d = (3.0 * ax * t + 2.0 * bx) * t + cx;
        if d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    t = x;
    for _ in 0..20 {
        let v = sx(t);
        if (v - x).abs() < 1e-6 {
            break;
        }
        if x > v { lo = t } else { hi = t }
        t = (lo + hi) / 2.0;
    }
    ((ay * t + by) * t + cy) * t
}

/// Evaluate an expression (`filter`: legacy filter syntax allowed).
pub fn eval(e: &J, ctx: &Ctx, filter: bool) -> Value {
    let J::Array(a) = e else { return Value::from_json(e) };
    let Some(op) = a.first().and_then(J::as_str) else { return Value::Array(a.iter().map(Value::from_json).collect()) };
    let arg = |i: usize| a.get(i).map_or(Value::Null, |x| eval(x, ctx, false));
    let num = |i: usize| arg(i).as_num().unwrap_or(f64::NAN);
    // legacy filters: ["==", "key", value], ["in", "key", v1, v2...], ["has", "key"], ["!in", ...]
    if filter {
        let key = a.get(1).and_then(J::as_str);
        match (op, key) {
            ("==" | "!=" | "<" | "<=" | ">" | ">=", Some(k)) if a.len() == 3 && !a[2].is_array() => {
                let v = match k {
                    "$type" => Value::Str("Polygon".into()),
                    "$id" => ctx.id.map_or(Value::Null, Value::Num),
                    _ => get(ctx, k),
                };
                return Value::Bool(cmp(op, &v, &Value::from_json(&a[2])));
            }
            ("in" | "!in", Some(k)) if a.len() >= 2 && a.get(2).map_or(true, |v| !v.is_array() || a.len() > 3) => {
                let v = get(ctx, k);
                let hit = a[2..].iter().any(|x| Value::from_json(x) == v);
                return Value::Bool(hit == (op == "in"));
            }
            ("!has", Some(k)) => return Value::Bool(!ctx.props.contains_key(k)),
            ("all" | "any" | "none", _) => {
                let mut it = a[1..].iter().map(|x| eval(x, ctx, true).truthy());
                return Value::Bool(match op {
                    "all" => it.all(|b| b),
                    "any" => it.any(|b| b),
                    _ => !it.any(|b| b),
                });
            }
            _ => {}
        }
    }
    match op {
        "literal" => a.get(1).map_or(Value::Null, Value::from_json),
        "get" => match arg(1) {
            Value::Str(k) => get(ctx, &k),
            _ => Value::Null,
        },
        "has" => match arg(1) {
            Value::Str(k) => Value::Bool(ctx.props.contains_key(&k)),
            _ => Value::Bool(false),
        },
        "id" => ctx.id.map_or(Value::Null, Value::Num),
        "zoom" => Value::Num(ctx.zoom),
        "geometry-type" => Value::Str("Polygon".into()),
        "properties" => Value::Null,
        "==" | "!=" | "<" | "<=" | ">" | ">=" => Value::Bool(cmp(op, &arg(1), &arg(2))),
        "!" => Value::Bool(!arg(1).truthy()),
        "all" => Value::Bool(a[1..].iter().all(|x| eval(x, ctx, false).truthy())),
        "any" => Value::Bool(a[1..].iter().any(|x| eval(x, ctx, false).truthy())),
        "case" => {
            let mut i = 1;
            while i + 1 < a.len() {
                if eval(&a[i], ctx, false).truthy() {
                    return eval(&a[i + 1], ctx, false);
                }
                i += 2;
            }
            arg(a.len() - 1)
        }
        "match" => {
            let input = arg(1);
            let mut i = 2;
            while i + 1 < a.len() {
                let hit = match &a[i] {
                    J::Array(labels) => labels.iter().any(|l| Value::from_json(l) == input),
                    l => Value::from_json(l) == input,
                };
                if hit {
                    return eval(&a[i + 1], ctx, false);
                }
                i += 2;
            }
            arg(a.len() - 1)
        }
        "coalesce" => a[1..].iter().map(|x| eval(x, ctx, false)).find(|v| *v != Value::Null).unwrap_or(Value::Null),
        "step" => {
            let x = num(1);
            let mut out = arg(2);
            let mut i = 3;
            while i + 1 < a.len() {
                let stop = a[i].as_f64().unwrap_or(f64::INFINITY);
                if x >= stop {
                    out = eval(&a[i + 1], ctx, false);
                } else {
                    break;
                }
                i += 2;
            }
            out
        }
        "interpolate" | "interpolate-hcl" | "interpolate-lab" => {
            let kind = a.get(1).and_then(J::as_array);
            let x = num(2);
            let stops: Vec<(f64, &J)> = a[3..].chunks(2).filter(|c| c.len() == 2).map(|c| (c[0].as_f64().unwrap_or(0.0), &c[1])).collect();
            if stops.is_empty() {
                return Value::Null;
            }
            if x.is_nan() || x <= stops[0].0 {
                return eval(stops[0].1, ctx, false);
            }
            let last = stops[stops.len() - 1];
            if x >= last.0 {
                return eval(last.1, ctx, false);
            }
            let k = stops.iter().position(|s| s.0 > x).unwrap();
            let ((x0, v0), (x1, v1)) = (stops[k - 1], stops[k]);
            let lin = (x - x0) / (x1 - x0);
            let t = match kind.and_then(|k| k.first()).and_then(J::as_str) {
                Some("exponential") => {
                    let base = kind.and_then(|k| k.get(1)).and_then(J::as_f64).unwrap_or(1.0);
                    if (base - 1.0).abs() < 1e-12 { lin } else { (base.powf(x - x0) - 1.0) / (base.powf(x1 - x0) - 1.0) }
                }
                Some("cubic-bezier") => {
                    let p: Vec<f64> = kind.unwrap()[1..].iter().filter_map(J::as_f64).collect();
                    if p.len() == 4 { bezier(p[0], p[1], p[2], p[3], lin) } else { lin }
                }
                _ => lin,
            };
            lerp(&eval(v0, ctx, false), &eval(v1, ctx, false), t)
        }
        "+" => Value::Num(a[1..].iter().map(|x| eval(x, ctx, false).as_num().unwrap_or(f64::NAN)).sum()),
        "*" => Value::Num(a[1..].iter().map(|x| eval(x, ctx, false).as_num().unwrap_or(f64::NAN)).product()),
        "-" => Value::Num(if a.len() == 2 { -num(1) } else { num(1) - num(2) }),
        "/" => Value::Num(num(1) / num(2)),
        "%" => Value::Num(num(1) % num(2)),
        "^" => Value::Num(num(1).powf(num(2))),
        "min" => Value::Num(a[1..].iter().map(|x| eval(x, ctx, false).as_num().unwrap_or(f64::NAN)).fold(f64::INFINITY, f64::min)),
        "max" => Value::Num(a[1..].iter().map(|x| eval(x, ctx, false).as_num().unwrap_or(f64::NAN)).fold(f64::NEG_INFINITY, f64::max)),
        "abs" => Value::Num(num(1).abs()),
        "round" => Value::Num({
            // JS Math.round semantics for halves of negatives aside, MapLibre rounds half away from zero
            let v = num(1);
            v.signum() * v.abs().round()
        }),
        "floor" => Value::Num(num(1).floor()),
        "ceil" => Value::Num(num(1).ceil()),
        "sqrt" => Value::Num(num(1).sqrt()),
        "ln" => Value::Num(num(1).ln()),
        "log10" => Value::Num(num(1).log10()),
        "concat" => Value::Str(a[1..].iter().map(|x| eval(x, ctx, false).to_string_value()).collect()),
        "downcase" => Value::Str(arg(1).to_string_value().to_lowercase()),
        "upcase" => Value::Str(arg(1).to_string_value().to_uppercase()),
        "length" => match arg(1) {
            Value::Str(s) => Value::Num(s.chars().count() as f64),
            Value::Array(v) => Value::Num(v.len() as f64),
            _ => Value::Null,
        },
        "at" => match (arg(1), arg(2)) {
            (Value::Num(i), Value::Array(v)) => v.get(i as usize).cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "in" => match (arg(1), arg(2)) {
            (Value::Str(n), Value::Str(h)) => Value::Bool(h.contains(&n)),
            (n, Value::Array(h)) => Value::Bool(h.contains(&n)),
            _ => Value::Bool(false),
        },
        "to-number" => a[1..]
            .iter()
            .map(|x| match eval(x, ctx, false) {
                Value::Num(n) => Some(n),
                Value::Bool(b) => Some(b as u8 as f64),
                Value::Null => Some(0.0),
                Value::Str(s) => s.trim().parse().ok(),
                _ => None,
            })
            .find_map(|v| v)
            .map_or(Value::Null, Value::Num),
        "number" => a[1..].iter().map(|x| eval(x, ctx, false)).find(|v| matches!(v, Value::Num(_))).unwrap_or(Value::Null),
        "string" => a[1..].iter().map(|x| eval(x, ctx, false)).find(|v| matches!(v, Value::Str(_))).unwrap_or(Value::Null),
        "boolean" => a[1..].iter().map(|x| eval(x, ctx, false)).find(|v| matches!(v, Value::Bool(_))).unwrap_or(Value::Null),
        "to-string" => Value::Str(arg(1).to_string_value()),
        "to-boolean" => Value::Bool(arg(1).truthy()),
        "to-color" => a[1..].iter().find_map(|x| eval(x, ctx, false).to_color()).map_or(Value::Null, Value::Color),
        "rgb" => Value::Color([num(1) / 255.0, num(2) / 255.0, num(3) / 255.0, 1.0]),
        "rgba" => Value::Color([num(1) / 255.0, num(2) / 255.0, num(3) / 255.0, num(4)]),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn props(j: J) -> Props {
        j.as_object().unwrap().iter().map(|(k, v)| (k.clone(), Value::from_json(v))).collect()
    }

    #[test]
    fn colours_parse_like_css() {
        assert_eq!(parse_color("#f00"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(parse_color("rgba(0, 255, 0, 0.5)"), Some([0.0, 1.0, 0.0, 0.5]));
        let h = parse_color("hsl(120, 100%, 50%)").unwrap();
        assert!((h[1] - 1.0).abs() < 1e-9 && h[0].abs() < 1e-9);
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn legacy_and_expression_filters_agree() {
        let p = props(json!({"roof:shape": "gabled", "height": 7}));
        let c = Ctx { zoom: 16.0, id: Some(3.0), props: &p };
        assert_eq!(eval(&json!(["==", "roof:shape", "gabled"]), &c, true), Value::Bool(true));
        assert_eq!(eval(&json!(["==", ["get", "roof:shape"], "gabled"]), &c, true), Value::Bool(true));
        assert_eq!(eval(&json!(["in", "roof:shape", "flat", "gabled"]), &c, true), Value::Bool(true));
        assert_eq!(eval(&json!(["all", [">", "height", 5], ["!has", "x"]]), &c, true), Value::Bool(true));
    }

    /// Cases evaluated by MapLibre's own engine (scripts/lod2-expr-fixtures.mjs).
    #[test]
    fn matches_maplibre_fixtures() {
        let cases: J = serde_json::from_str(include_str!("../tests/expr_fixtures.json")).unwrap();
        let mut n = 0;
        for c in cases.as_array().unwrap() {
            let p = props(c["properties"].clone());
            let ctx = Ctx { zoom: c["zoom"].as_f64().unwrap(), id: None, props: &p };
            let got = eval(&c["expression"], &ctx, c["filter"].as_bool().unwrap_or(false));
            let want = &c["result"];
            let ok = match c["type"].as_str().unwrap() {
                "color" => {
                    let g = got.to_color().unwrap_or([f64::NAN; 4]);
                    let w: Vec<f64> = want.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
                    (0..4).all(|i| (g[i] - w[i]).abs() < 1.5e-3)
                }
                "number" => (got.as_num().unwrap_or(f64::NAN) - want.as_f64().unwrap()).abs() < 1e-6,
                _ => got.truthy() == want.as_bool().unwrap(),
            };
            assert!(ok, "{}: got {got:?}, MapLibre {want}", c["expression"]);
            n += 1;
        }
        assert!(n >= 20);
    }
}
