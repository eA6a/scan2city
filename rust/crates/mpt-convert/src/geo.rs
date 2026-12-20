//! Georeferencing: any Transverse Mercator grid (UTM, NZTM2000, national TM grids) read from the
//! LAS WKT or a known EPSG code, projected with the Krüger n-series to n^4 (Karney 2011: 5 nm
//! error within 3,900 km of the central meridian), plus the grid convergence so the local frame is
//! turned to true north instead of grid north.

/// A Transverse Mercator projection on an ellipsoid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tm {
    pub a: f64,
    pub f: f64,
    pub lat0: f64,
    pub lon0: f64,
    pub k0: f64,
    pub fe: f64,
    pub fnorth: f64,
    /// Datum shift to WGS84 (older national datums lie up to several hundred metres off).
    pub shift: Option<Helmert>,
}

/// Seven-parameter shift to WGS84: metres, arc seconds (position-vector signs, as in `+towgs84`),
/// parts per million.
pub type Helmert = [f64; 7];

/// MGI (Austria), EPSG transformation 1618, 1.5 m.
const MGI: Helmert = [577.326, 90.129, 463.919, 5.137, 1.474, 5.297, 2.4232];
/// DHDN (Germany), EPSG 1777, 3 m.
const DHDN: Helmert = [598.1, 73.7, 418.2, 0.202, 0.045, -2.455, 6.7];
/// OSGB36 (Great Britain), EPSG 1314, 2 m.
const OSGB36: Helmert = [446.448, -125.157, 542.06, 0.15, 0.247, 0.842, -20.489];
const BESSEL: (f64, f64) = (6_377_397.155, 1.0 / 299.152_812_8);
const AIRY: (f64, f64) = (6_377_563.396, 1.0 / 299.324_964_6);

/// Geographic position on one ellipsoid -> the same place on the other, at ellipsoid height 0.
fn change_datum((lat, lon): (f64, f64), (a, f): (f64, f64), (a2, f2): (f64, f64), h: &Helmert, forward: bool) -> (f64, f64) {
    let (phi, lam) = (lat.to_radians(), lon.to_radians());
    let e2 = f * (2.0 - f);
    let n = a / (1.0 - e2 * phi.sin().powi(2)).sqrt();
    let p = [n * phi.cos() * lam.cos(), n * phi.cos() * lam.sin(), n * (1.0 - e2) * phi.sin()];
    let s = (1.0f64 / 3600.0).to_radians();
    let (rx, ry, rz, m) = (h[3] * s, h[4] * s, h[5] * s, 1.0 + h[6] * 1e-6);
    let apply = |p: [f64; 3]| [h[0] + m * (p[0] - rz * p[1] + ry * p[2]), h[1] + m * (rz * p[0] + p[1] - rx * p[2]), h[2] + m * (-ry * p[0] + rx * p[1] + p[2])];
    let q = if forward {
        apply(p)
    } else {
        // the inverse by iteration: the shift is nearly a translation
        let mut q = p;
        for _ in 0..6 {
            let r = apply(q);
            q = [q[0] + p[0] - r[0], q[1] + p[1] - r[1], q[2] + p[2] - r[2]];
        }
        q
    };
    let (e2, d) = (f2 * (2.0 - f2), q[0].hypot(q[1]));
    let mut phi = q[2].atan2(d * (1.0 - e2));
    for _ in 0..6 {
        let n = a2 / (1.0 - e2 * phi.sin().powi(2)).sqrt();
        phi = (q[2] + e2 * n * phi.sin()).atan2(d);
    }
    (phi.to_degrees(), q[1].atan2(q[0]).to_degrees())
}

const WGS84: (f64, f64) = (6_378_137.0, 1.0 / 298.257_223_563);
const GRS80: (f64, f64) = (6_378_137.0, 1.0 / 298.257_222_101);

struct Series {
    n: f64,
    big_a: f64,
    alpha: [f64; 4],
    beta: [f64; 4],
    delta: [f64; 4],
}

impl Tm {
    pub fn utm(zone: u32, north: bool) -> Tm {
        Tm::utm_on(zone, north, WGS84)
    }

    fn utm_on(zone: u32, north: bool, (a, f): (f64, f64)) -> Tm {
        Tm { a, f, lat0: 0.0, lon0: (zone as f64 - 1.0) * 6.0 - 180.0 + 3.0, k0: 0.9996, fe: 500_000.0, fnorth: if north { 0.0 } else { 10_000_000.0 }, shift: None }
    }

    /// Projections known by EPSG code alone (used when a file carries only GeoTIFF keys).
    pub fn for_epsg(code: u32) -> Option<Tm> {
        Some(match code {
            32601..=32660 => Tm::utm(code - 32600, true),
            32701..=32760 => Tm::utm(code - 32700, false),
            // ETRS89 / UTM 28N-38N and NAD83 / UTM 1N-23N (GRS80; < 1 m from WGS84)
            25828..=25838 => Tm::utm_on(code - 25800, true, GRS80),
            26901..=26923 => Tm::utm_on(code - 26900, true, GRS80),
            // NZGD2000 / New Zealand Transverse Mercator 2000
            2193 => Tm { a: GRS80.0, f: GRS80.1, lat0: 0.0, lon0: 173.0, k0: 0.9996, fe: 1_600_000.0, fnorth: 10_000_000.0, shift: None },
            // MGI / Austria GK West, Central, East and the M28, M31, M34 grids
            31254..=31259 => {
                let k = ((code - 31254) % 3) as usize;
                let fe = if code >= 31257 { [150_000.0, 450_000.0, 750_000.0][k] } else { 0.0 };
                Tm { a: BESSEL.0, f: BESSEL.1, lat0: 0.0, lon0: 10.0 + 1.0 / 3.0 + 3.0 * k as f64, k0: 1.0, fe, fnorth: -5_000_000.0, shift: Some(MGI) }
            }
            // DHDN / Gauss-Krueger zones 2 to 5
            31466..=31469 => {
                let z = (code - 31464) as f64;
                Tm { a: BESSEL.0, f: BESSEL.1, lat0: 0.0, lon0: 3.0 * z, k0: 1.0, fe: z * 1e6 + 500_000.0, fnorth: 0.0, shift: Some(DHDN) }
            }
            // OSGB36 / British National Grid
            27700 => Tm { a: AIRY.0, f: AIRY.1, lat0: 49.0, lon0: -2.0, k0: 0.999_601_271_7, fe: 400_000.0, fnorth: -100_000.0, shift: Some(OSGB36) },
            _ => return None,
        })
    }

    /// The projection a WKT (1 or 2) describes, if it is Transverse Mercator in metres.
    pub fn from_wkt(wkt: &str) -> Option<Tm> {
        let lower = wkt.to_ascii_lowercase();
        if !(lower.contains("transverse_mercator") || lower.contains("transverse mercator")) || lower.contains("south_orientated") {
            return None;
        }
        let (mut a, mut f) = WGS84;
        for key in ["spheroid[", "ellipsoid["] {
            if let Some(i) = lower.find(key) {
                let nums = numbers(&wkt[i..]);
                if nums.len() >= 2 && nums[0] > 6e6 {
                    a = nums[0];
                    f = if nums[1] > 0.0 { 1.0 / nums[1] } else { 0.0 };
                }
                break;
            }
        }
        let mut tm = Tm { a, f, lat0: 0.0, lon0: 0.0, k0: 1.0, fe: 0.0, fnorth: 0.0, shift: datum_shift(&lower) };
        if tm.shift.is_none() && (a - WGS84.0).abs() > 1.0 {
            eprintln!("warning: the shift from this file's datum to WGS84 is not known: positions on the map can be off by up to several hundred metres (heights, sizes and the source coordinates are not affected)");
        }
        let mut rest = &wkt[..];
        while let Some(i) = rest.to_ascii_lowercase().find("parameter[") {
            rest = &rest[i + 10..];
            let end = rest.find(']').unwrap_or(rest.len());
            let item = &rest[..end];
            let name = item.split(',').next().unwrap_or("").to_ascii_lowercase();
            let Some(v) = item.split(',').nth(1).and_then(|s| s.trim().parse::<f64>().ok()) else {
                continue;
            };
            if name.contains("latitude") {
                tm.lat0 = v;
            } else if name.contains("longitude") || name.contains("central_meridian") {
                tm.lon0 = v;
            } else if name.contains("scale") {
                tm.k0 = v;
            } else if name.contains("easting") {
                tm.fe = v;
            } else if name.contains("northing") {
                tm.fnorth = v;
            }
        }
        Some(tm)
    }

    fn series(&self) -> Series {
        let n = self.f / (2.0 - self.f);
        let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
        Series {
            n,
            big_a: self.a / (1.0 + n) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0),
            alpha: [
                n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0,
                13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0,
                61.0 * n3 / 240.0 - 103.0 * n4 / 140.0,
                49561.0 * n4 / 161280.0,
            ],
            beta: [
                n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0,
                n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0,
                17.0 * n3 / 480.0 - 37.0 * n4 / 840.0,
                4397.0 * n4 / 161280.0,
            ],
            delta: [
                2.0 * n - 2.0 * n2 / 3.0 - 2.0 * n3 + 116.0 * n4 / 45.0,
                7.0 * n2 / 3.0 - 8.0 * n3 / 5.0 - 227.0 * n4 / 45.0,
                56.0 * n3 / 15.0 - 136.0 * n4 / 35.0,
                4279.0 * n4 / 630.0,
            ],
        }
    }

    /// Unshifted (xi, eta) * k0 * A for a geographic position.
    fn raw(&self, s: &Series, lat: f64, lon: f64) -> (f64, f64) {
        let phi = lat.to_radians();
        let dl = (lon - self.lon0).to_radians();
        let e = 2.0 * s.n.sqrt() / (1.0 + s.n);
        let t = (phi.sin().atanh() - e * (e * phi.sin()).atanh()).sinh();
        let xi1 = (t / dl.cos()).atan();
        let eta1 = (dl.sin() / (1.0 + t * t).sqrt()).atanh();
        let (mut xi, mut eta) = (xi1, eta1);
        for j in 0..4 {
            let k = 2.0 * (j + 1) as f64;
            xi += s.alpha[j] * (k * xi1).sin() * (k * eta1).cosh();
            eta += s.alpha[j] * (k * xi1).cos() * (k * eta1).sinh();
        }
        (self.k0 * s.big_a * eta, self.k0 * s.big_a * xi)
    }

    /// WGS84 (lat, lon) degrees -> (easting, northing) metres.
    pub fn forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        let (lat, lon) = self.shift.as_ref().map_or((lat, lon), |h| change_datum((lat, lon), WGS84, (self.a, self.f), h, false));
        let s = self.series();
        let (x, y) = self.raw(&s, lat, lon);
        let (_, m0) = self.raw(&s, self.lat0, self.lon0);
        (self.fe + x, self.fnorth + y - m0)
    }

    /// (easting, northing) metres -> WGS84 (lat, lon) degrees.
    pub fn inverse(&self, e: f64, n: f64) -> (f64, f64) {
        let s = self.series();
        let (_, m0) = self.raw(&s, self.lat0, self.lon0);
        let xi = (n - self.fnorth + m0) / (self.k0 * s.big_a);
        let eta = (e - self.fe) / (self.k0 * s.big_a);
        let (mut xi1, mut eta1) = (xi, eta);
        for j in 0..4 {
            let k = 2.0 * (j + 1) as f64;
            xi1 -= s.beta[j] * (k * xi).sin() * (k * eta).cosh();
            eta1 -= s.beta[j] * (k * xi).cos() * (k * eta).sinh();
        }
        let chi = (xi1.sin() / eta1.cosh()).asin();
        let mut phi = chi;
        for j in 0..4 {
            phi += s.delta[j] * (2.0 * (j + 1) as f64 * chi).sin();
        }
        let lon = self.lon0.to_radians() + (eta1.sinh() / xi1.cos()).atan();
        let own = (phi.to_degrees(), lon.to_degrees());
        self.shift.as_ref().map_or(own, |h| change_datum(own, (self.a, self.f), WGS84, h, true))
    }

    /// Degrees clockwise from true north to grid north at a grid position (the local frame's
    /// -z axis is grid north, so this is the tileset's `crs.rotation`).
    pub fn grid_north_bearing(&self, e: f64, n: f64) -> f64 {
        let (lat, lon) = self.inverse(e, n);
        let (e1, n1) = self.forward(lat + 1e-4, lon);
        // true north in grid coordinates, clockwise from grid north; grid north is the opposite
        -(e1 - e).atan2(n1 - n).to_degrees()
    }
}

/// The shift a (lower-case) WKT states, or the one of a datum known here.
fn datum_shift(wkt: &str) -> Option<Helmert> {
    if let Some(i) = wkt.find("towgs84[") {
        let v = numbers(&wkt[i + 8..]);
        if v.len() >= 3 && v.iter().any(|x| *x != 0.0) {
            let mut h = [0.0; 7];
            h.iter_mut().zip(v).for_each(|(h, v)| *h = v);
            return Some(h);
        }
    }
    // EPSG codes of the geographic CRS and of the datum
    let has = |codes: [&str; 2]| codes.iter().any(|c| wkt.contains(&format!("\"epsg\",\"{c}\"")) || wkt.contains(&format!("\"epsg\",{c}]")));
    if has(["4312", "6312"]) {
        Some(MGI)
    } else if has(["4314", "6314"]) {
        Some(DHDN)
    } else if has(["4277", "6277"]) {
        Some(OSGB36)
    } else {
        None
    }
}

fn numbers(s: &str) -> Vec<f64> {
    let end = s.find(']').unwrap_or(s.len());
    s[..end].split(',').filter_map(|t| t.trim().parse().ok()).collect()
}

#[cfg(test)]
pub fn utm_to_latlon(e: f64, n: f64, zone: u32, north: bool) -> (f64, f64) {
    Tm::utm(zone, north).inverse(e, n)
}

pub fn latlon_to_utm(lat: f64, lon: f64, zone: u32) -> (f64, f64) {
    Tm::utm(zone, lat >= 0.0).forward(lat, lon)
}

/// A LAS file's CRS: the projected EPSG code and the projection itself, from the WKT (VLR 2112)
/// or the GeoTIFF keys (VLR 34735). In a compound CRS the vertical code is skipped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FileCrs {
    pub epsg: Option<u32>,
    pub tm: Option<Tm>,
    pub name: Option<String>,
}

pub fn crs_from_vlrs<'a>(vlrs: impl Iterator<Item = (&'a str, u16, &'a [u8])>) -> FileCrs {
    let mut out = FileCrs::default();
    for (user, record, data) in vlrs {
        if user.trim_end_matches('\0') != "LASF_Projection" {
            continue;
        }
        if record == 34735 && data.len() >= 8 && out.epsg.is_none() {
            let w: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let keys = w[3] as usize;
            for k in 0..keys {
                let o = 4 + k * 4;
                if o + 3 >= w.len() {
                    break;
                }
                // ProjectedCSTypeGeoKey stored inline
                if w[o] == 3072 && w[o + 1] == 0 && w[o + 3] != 0 && w[o + 3] != 32767 {
                    out.epsg = Some(w[o + 3] as u32);
                }
            }
        }
        if record == 2112 {
            let wkt = String::from_utf8_lossy(data);
            let wkt = wkt.trim_end_matches('\0');
            let proj = projected_part(wkt);
            if let Some(code) = last_epsg(proj) {
                out.epsg = Some(code);
            }
            out.tm = Tm::from_wkt(proj);
            out.name = proj.split('"').nth(1).map(str::to_string);
        }
    }
    if out.tm.is_none() {
        out.tm = out.epsg.and_then(Tm::for_epsg);
    }
    out
}

/// The PROJCS / PROJCRS element of a WKT (the whole string if there is none).
fn projected_part(wkt: &str) -> &str {
    let Some(start) = ["PROJCS[", "PROJCRS[", "PROJECTEDCRS["].iter().filter_map(|k| wkt.find(k)).min() else {
        return wkt;
    };
    let mut depth = 0;
    for (i, c) in wkt[start..].char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => {
                depth -= 1;
                if depth == 0 {
                    return &wkt[start..start + i + 1];
                }
            }
            _ => {}
        }
    }
    &wkt[start..]
}

fn last_epsg(wkt: &str) -> Option<u32> {
    // the element's own identifier is the last EPSG authority in it (WKT1 AUTHORITY, WKT2 ID)
    let mut found = None;
    let mut rest = wkt;
    while let Some(i) = rest.find("EPSG\"") {
        rest = &rest[i + 5..];
        let digits: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(v) = digits.parse() {
            found = Some(v);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utm_round_trips_around_riyadh() {
        for (lat, lon) in [(24.834, 46.68), (21.4225, 39.8262), (26.4207, 50.0888), (-33.9, 18.4)] {
            let zone = ((lon + 180.0f64) / 6.0).floor() as u32 + 1;
            let (e, n) = latlon_to_utm(lat, lon, zone);
            let (la, lo) = utm_to_latlon(e, n, zone, lat >= 0.0);
            assert!((la - lat).abs() < 1e-10 && (lo - lon).abs() < 1e-10, "{lat},{lon} -> {la},{lo}");
        }
    }

    #[test]
    fn central_meridian_on_equator() {
        let (e, n) = latlon_to_utm(0.0, 45.0, 38);
        assert!((e - 500_000.0).abs() < 1e-6 && n.abs() < 1e-6);
    }

    /// Positions computed with PROJ from the same parameters.
    #[test]
    fn old_datums_match_proj() {
        for (code, e, n, lat, lon) in [
            (31256, 4092.0, 347820.0, 48.268724536, 16.387250066),
            (31254, 79000.0, 237000.0, 47.267117925, 11.376940922),
            (31258, 455000.0, 290000.0, 47.748613641, 13.399254900),
            (31468, 4468000.0, 5333000.0, 48.134224352, 11.568627371),
            (27700, 530000.0, 180000.0, 51.503990828, -0.128353940),
        ] {
            let tm = Tm::for_epsg(code).unwrap();
            let (la, lo): (f64, f64) = tm.inverse(e, n);
            let off = ((la - lat) * 111_200.0).hypot((lo - lon) * 111_200.0 * f64::cos(f64::to_radians(lat)));
            assert!(off < 0.02, "EPSG:{code}: {off} m off");
            let (e2, n2) = tm.forward(la, lo);
            assert!((e2 - e).abs() < 1e-3 && (n2 - n).abs() < 1e-3, "EPSG:{code} back: {e2} {n2}");
        }
    }

    #[test]
    fn a_wkt_names_its_datum() {
        let wkt = br#"PROJCS["MGI / Austria GK East",GEOGCS["MGI",DATUM["Militar-Geographische Institut",SPHEROID["Bessel 1841",6377397.155,299.1528128,AUTHORITY["EPSG","7004"]],AUTHORITY["EPSG","6312"]],PRIMEM["Greenwich",0],UNIT["degree",0.0174532925199433],AUTHORITY["EPSG","4312"]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",16.3333333333333],PARAMETER["scale_factor",1],PARAMETER["false_easting",0],PARAMETER["false_northing",-5000000],UNIT["metre",1],AUTHORITY["EPSG","31256"]]"#;
        let tm = crs_from_vlrs([("LASF_Projection", 2112, &wkt[..])].into_iter()).tm.unwrap();
        assert_eq!(tm.shift, Some(MGI));
        let (a, b) = (tm.inverse(4092.0, 347_820.0), Tm::for_epsg(31256).unwrap().inverse(4092.0, 347_820.0));
        assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
    }

    #[test]
    fn nztm_matches_linz() {
        // LINZ: NZTM2000 origin row (lat 0 at 173E -> 1,600,000 E / 10,000,000 N) and a tile corner
        let tm = Tm::for_epsg(2193).unwrap();
        let (e, n) = tm.forward(0.0, 173.0);
        assert!((e - 1_600_000.0).abs() < 1e-6 && (n - 10_000_000.0).abs() < 1e-6);
        // the centre of Waikato 2024 tile CL2_BC31_2024_1000_1943 (header bounds 1752160-1752640 E,
        // 5860320-5861040 N) lies inside the
        // clip box LINZ states for the layer: 36.787-37.406 S, 174.524-175.202 E
        let (lat, lon) = tm.inverse(1_752_400.0, 5_860_680.0);
        assert!((-37.406..=-36.787).contains(&lat) && (174.524..=175.202).contains(&lon), "{lat} {lon}");
        for (la, lo) in [(-34.4, 172.7), (-41.2784, 174.7767), (-46.6, 168.3)] {
            let (e, n) = tm.forward(la, lo);
            let (lat, lon) = tm.inverse(e, n);
            assert!((lat - la).abs() < 1e-10 && (lon - lo).abs() < 1e-10);
        }
    }

    #[test]
    fn reads_compound_wkt_and_skips_the_vertical_code() {
        let wkt = br#"COMPD_CS["NZGD2000 / New Zealand Transverse Mercator 2000 + NZVD2016 height",PROJCS["NZGD2000 / New Zealand Transverse Mercator 2000",GEOGCS["NZGD2000",DATUM["New_Zealand_Geodetic_Datum_2000",SPHEROID["GRS 1980",6378137,298.257222101,AUTHORITY["EPSG","7019"]],AUTHORITY["EPSG","6167"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4167"]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",173],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",1600000],PARAMETER["false_northing",10000000],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Northing",NORTH],AXIS["Easting",EAST],AUTHORITY["EPSG","2193"]],VERT_CS["NZVD2016 height",VERT_DATUM["New Zealand Vertical Datum 2016",2005,AUTHORITY["EPSG","1169"]],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Gravity-related height",UP],AUTHORITY["EPSG","7839"]]]"#;
        let c = crs_from_vlrs([("LASF_Projection", 2112, &wkt[..])].into_iter());
        assert_eq!(c.epsg, Some(2193));
        assert_eq!(c.tm, Tm::for_epsg(2193));
        assert_eq!(c.name.as_deref(), Some("NZGD2000 / New Zealand Transverse Mercator 2000"));
    }

    #[test]
    fn grid_convergence_has_the_right_sign() {
        // east of the central meridian in the north, grid north is east of true north... turned
        // the other way: true north lies west of grid north, so the bearing of grid north is +
        let utm = Tm::utm(38, true);
        let (e, n) = utm.forward(24.83, 46.68);
        let g = utm.grid_north_bearing(e, n);
        let expect = ((46.68f64 - 45.0).to_radians().tan() * 24.83f64.to_radians().sin()).atan().to_degrees();
        assert!((g - expect).abs() < 0.01, "{g} vs {expect}");
        // southern hemisphere east of the meridian flips the sign (Waikato ~ -1.1 deg)
        let nz = Tm::for_epsg(2193).unwrap();
        let (e, n) = nz.forward(-37.2, 175.0);
        assert!(nz.grid_north_bearing(e, n) < -1.0);
    }

    #[test]
    fn reads_geotiff_keys_and_wkt() {
        let keys: Vec<u8> = [1u16, 1, 0, 2, 1024, 0, 1, 1, 3072, 0, 1, 32638].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(crs_from_vlrs([("LASF_Projection", 34735, keys.as_slice())].into_iter()).tm, Some(Tm::utm(38, true)));
        let wkt = br#"PROJCS["WGS 84 / UTM zone 38N",GEOGCS["WGS 84",AUTHORITY["EPSG","4326"]],AUTHORITY["EPSG","32638"]]"#;
        assert_eq!(crs_from_vlrs([("LASF_Projection", 2112, &wkt[..])].into_iter()).epsg, Some(32638));
    }
}
