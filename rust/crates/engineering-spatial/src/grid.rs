//! Grid convergence and point scale factor of Transverse Mercator grids (UTM, NZTM, Gauss-Krueger),
//! from Krueger's series in the form of Karney (2011), "Transverse Mercator with an accuracy of a few
//! nanometres", J. Geodesy 85. Terms to n^4 keep the grid within a millimetre near the central meridian.

use crate::crs::{CrsType, ProjectionMethod};

/// A Transverse Mercator grid on an ellipsoid. Angles in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TmGrid {
    pub a: f64,
    pub f: f64,
    pub lat0: f64,
    pub lon0: f64,
    pub k0: f64,
    pub false_easting: f64,
    pub false_northing: f64,
}

/// What the grid does to directions and lengths at one point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridFactors {
    /// Bearing of grid north measured clockwise from true north, in degrees: positive east of the
    /// central meridian in the northern hemisphere.
    pub convergence: f64,
    /// Grid length over length on the ellipsoid.
    pub scale: f64,
}

const WGS84: (f64, f64) = (6_378_137.0, 1.0 / 298.257_223_563);
const GRS80: (f64, f64) = (6_378_137.0, 1.0 / 298.257_222_101);
const BESSEL: (f64, f64) = (6_377_397.155, 1.0 / 299.152_812_8);

impl TmGrid {
    fn new((a, f): (f64, f64), lat0: f64, lon0: f64, k0: f64, false_easting: f64, false_northing: f64) -> Self {
        Self { a, f, lat0, lon0, k0, false_easting, false_northing }
    }

    /// UTM zones (EPSG 326xx, 327xx), NZTM 2000 (2193) and MGI / Austria GK West, Central, East
    /// (31254-31256). Other codes: None.
    pub fn for_epsg(code: u32) -> Option<Self> {
        let utm = |zone: u32, south: bool| Self::new(WGS84, 0.0, zone as f64 * 6.0 - 183.0, 0.9996, 500_000.0, if south { 10_000_000.0 } else { 0.0 });
        match code {
            32601..=32660 => Some(utm(code - 32600, false)),
            32701..=32760 => Some(utm(code - 32700, true)),
            2193 => Some(Self::new(GRS80, 0.0, 173.0, 0.9996, 1_600_000.0, 10_000_000.0)),
            31254..=31256 => Some(Self::new(BESSEL, 0.0, 10.0 + 1.0 / 3.0 + 3.0 * (code - 31254) as f64, 1.0, 0.0, -5_000_000.0)),
            _ => None,
        }
    }

    /// A projected CRS whose projection is Transverse Mercator or UTM.
    pub fn from_crs(crs: &CrsType) -> Option<Self> {
        let CrsType::Projected(p) = crs else { return None };
        let e = &p.base_geographic_crs.datum.ellipsoid;
        let ell = (e.semi_major_axis, 1.0 / e.inverse_flattening);
        let v = |k: &str, d: f64| p.projection.parameters.get(k).copied().unwrap_or(d);
        match p.projection.method {
            ProjectionMethod::UniversalTransverseMercator => {
                let zone = v("zone", 0.0);
                (1.0..=60.0).contains(&zone).then(|| Self::new(ell, 0.0, zone * 6.0 - 183.0, 0.9996, 500_000.0, if v("hemisphere", 1.0) == 0.0 { 10_000_000.0 } else { 0.0 }))
            }
            ProjectionMethod::TransverseMercator => Some(Self::new(
                ell,
                v("latitude_of_origin", 0.0),
                v("central_meridian", 0.0),
                v("scale_factor", 1.0),
                v("false_easting", 0.0),
                v("false_northing", 0.0),
            )),
            _ => None,
        }
    }

    fn n(&self) -> f64 {
        self.f / (2.0 - self.f)
    }

    fn e(&self) -> f64 {
        (self.f * (2.0 - self.f)).sqrt()
    }

    /// The rectifying radius.
    fn big_a(&self) -> f64 {
        let n2 = self.n().powi(2);
        self.a / (1.0 + self.n()) * (1.0 + n2 / 4.0 + n2 * n2 / 64.0)
    }

    fn alpha(&self) -> [f64; 4] {
        let n = self.n();
        let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
        [
            n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0,
            13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0,
            61.0 * n3 / 240.0 - 103.0 * n4 / 140.0,
            49561.0 * n4 / 161_280.0,
        ]
    }

    fn beta(&self) -> [f64; 4] {
        let n = self.n();
        let (n2, n3, n4) = (n * n, n * n * n, n * n * n * n);
        [
            n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0,
            n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0,
            17.0 * n3 / 480.0 - 37.0 * n4 / 840.0,
            4397.0 * n4 / 161_280.0,
        ]
    }

    /// (xi, eta, convergence in radians, scale) of a point; the scale includes k0.
    fn ahead(&self, lat: f64, lon: f64) -> (f64, f64, f64, f64) {
        let (phi, lam) = (lat.to_radians(), (lon - self.lon0).to_radians());
        let e = self.e();
        let t = (phi.sin().atanh() - e * (e * phi.sin()).atanh()).sinh();
        let xi1 = t.atan2(lam.cos());
        let eta1 = (lam.sin() / (1.0 + t * t).sqrt()).atanh();
        let (mut xi, mut eta, mut p, mut q) = (xi1, eta1, 1.0, 0.0);
        for (j, a) in self.alpha().iter().enumerate() {
            let k = 2.0 * (j + 1) as f64;
            xi += a * (k * xi1).sin() * (k * eta1).cosh();
            eta += a * (k * xi1).cos() * (k * eta1).sinh();
            p += k * a * (k * xi1).cos() * (k * eta1).cosh();
            q += k * a * (k * xi1).sin() * (k * eta1).sinh();
        }
        let gamma = (t / (1.0 + t * t).sqrt() * lam.tan()).atan() + q.atan2(p);
        let k1 = (1.0 - (e * phi.sin()).powi(2)).sqrt() / phi.cos() / (t * t + lam.cos().powi(2)).sqrt();
        let k2 = self.big_a() / self.a * (p * p + q * q).sqrt();
        (xi, eta, gamma, self.k0 * k1 * k2)
    }

    /// Easting and northing of a latitude and longitude.
    pub fn forward(&self, lat: f64, lon: f64) -> (f64, f64) {
        let (xi, eta, _, _) = self.ahead(lat, lon);
        let xi0 = self.ahead(self.lat0, self.lon0).0;
        let k = self.k0 * self.big_a();
        (self.false_easting + k * eta, self.false_northing + k * (xi - xi0))
    }

    /// Latitude and longitude of an easting and northing.
    pub fn inverse(&self, easting: f64, northing: f64) -> (f64, f64) {
        let k = self.k0 * self.big_a();
        let xi = (northing - self.false_northing) / k + self.ahead(self.lat0, self.lon0).0;
        let eta = (easting - self.false_easting) / k;
        let (mut xi1, mut eta1) = (xi, eta);
        for (j, b) in self.beta().iter().enumerate() {
            let k = 2.0 * (j + 1) as f64;
            xi1 -= b * (k * xi).sin() * (k * eta).cosh();
            eta1 -= b * (k * xi).cos() * (k * eta).sinh();
        }
        let chi = (xi1.sin() / eta1.cosh()).asin();
        let lam = eta1.sinh().atan2(xi1.cos());
        // conformal to geodetic latitude
        let e = self.e();
        let mut phi = chi;
        for _ in 0..12 {
            let s = e * phi.sin();
            phi = 2.0 * ((std::f64::consts::FRAC_PI_4 + chi / 2.0).tan() * ((1.0 + s) / (1.0 - s)).powf(e / 2.0)).atan() - std::f64::consts::FRAC_PI_2;
        }
        (phi.to_degrees(), self.lon0 + lam.to_degrees())
    }

    /// Convergence and scale at a latitude and longitude.
    pub fn factors_at(&self, lat: f64, lon: f64) -> GridFactors {
        let (_, _, gamma, scale) = self.ahead(lat, lon);
        GridFactors { convergence: gamma.to_degrees(), scale }
    }

    /// Convergence and scale at an easting and northing.
    pub fn factors(&self, easting: f64, northing: f64) -> GridFactors {
        let (lat, lon) = self.inverse(easting, northing);
        self.factors_at(lat, lon)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Radii of curvature, to measure the grid against the ellipsoid without the series.
    fn radii(g: &TmGrid, lat: f64) -> (f64, f64) {
        let e2 = g.f * (2.0 - g.f);
        let w = (1.0 - e2 * lat.to_radians().sin().powi(2)).sqrt();
        (g.a * (1.0 - e2) / w.powi(3), g.a / w)
    }

    #[test]
    fn factors_match_the_grid_measured_by_small_steps() {
        let checks = [(32633, 48.2, 16.37), (32760, -36.85, 174.76), (32633, 60.0, 18.0), (2193, -41.29, 175.5), (31256, 48.2, 16.37)];
        for (code, lat, lon) in checks {
            let g = TmGrid::for_epsg(code).unwrap();
            let d = 1e-5;
            let (e0, n0) = g.forward(lat, lon);
            let (e1, n1) = g.forward(lat + d, lon);
            let (e2, n2) = g.forward(lat, lon + d);
            let (m, nu) = radii(&g, lat);
            // a step north on the ellipsoid
            let along = m * d.to_radians();
            let across = nu * lat.to_radians().cos() * d.to_radians();
            let f = g.factors_at(lat, lon);
            assert!((f.scale - (e1 - e0).hypot(n1 - n0) / along).abs() < 2e-7, "{code} {} {}", f.scale, (e1 - e0).hypot(n1 - n0) / along);
            // conformal: the same scale east-west
            assert!((f.scale - (e2 - e0).hypot(n2 - n0) / across).abs() < 2e-7);
            // true north on the grid is turned anticlockwise from grid north by the convergence
            let gamma = (-(e1 - e0)).atan2(n1 - n0).to_degrees();
            assert!((f.convergence - gamma).abs() < 2e-6, "{code} {} {gamma}", f.convergence);
        }
    }

    #[test]
    fn known_values_and_round_trip() {
        let utm = TmGrid::for_epsg(32633).unwrap();
        // on the central meridian: no convergence, the scale is k0
        let f = utm.factors_at(48.0, 15.0);
        assert!(f.convergence.abs() < 1e-12 && (f.scale - 0.9996).abs() < 1e-12);
        // Vienna: about d_lon sin(lat) east of the meridian, and the scale grows with the square of the distance
        let f = utm.factors_at(48.2, 16.37);
        assert!((f.convergence - 1.37 * 48.2f64.to_radians().sin()).abs() < 0.005, "{}", f.convergence);
        assert!(f.scale > 0.9996 && f.scale < 0.99975, "{}", f.scale);
        // south of the equator, east of the meridian: negative
        assert!(TmGrid::for_epsg(32760).unwrap().factors_at(-36.85, 177.5).convergence < 0.0);
        // the equator on the central meridian of zone 33 is at 500 km E, 0 N
        let (e, n) = utm.forward(0.0, 15.0);
        assert!((e - 500_000.0).abs() < 1e-6 && n.abs() < 1e-6);
        // one degree of latitude on the meridian is 0.9996 of its length on the ellipsoid (110,574.4 m at 0-1 deg)
        let (_, n1) = utm.forward(1.0, 15.0);
        assert!((n1 / 0.9996 - 110_574.389).abs() < 0.01, "{}", n1 / 0.9996);
        for code in [32633, 32760, 2193, 31256] {
            let g = TmGrid::for_epsg(code).unwrap();
            let (lat, lon) = if code == 32633 || code == 31256 { (48.2, 16.37) } else { (-41.0, 174.0) };
            let (e, n) = g.forward(lat, lon);
            let (la, lo) = g.inverse(e, n);
            assert!((la - lat).abs() < 1e-10 && (lo - lon).abs() < 1e-10, "{code} {la} {lo}");
            let f = g.factors(e, n);
            assert_eq!(f, g.factors_at(la, lo));
        }
        assert!(TmGrid::for_epsg(4326).is_none());
    }

    #[test]
    fn grids_from_crs_definitions_agree_with_epsg_codes() {
        use crate::crs::predefined;
        let a = TmGrid::from_crs(&predefined::nztm2000()).unwrap();
        let b = TmGrid::for_epsg(2193).unwrap();
        assert!((a.forward(-41.0, 174.0).0 - b.forward(-41.0, 174.0).0).abs() < 1e-6);
        let u = TmGrid::from_crs(&predefined::utm_zone(60, false)).unwrap();
        assert_eq!(u.forward(-36.0, 175.0), TmGrid::for_epsg(32760).unwrap().forward(-36.0, 175.0));
        assert!(TmGrid::from_crs(&predefined::wgs84_geo()).is_none());
    }
}
