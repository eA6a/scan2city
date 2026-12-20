//! GeoPackage 1.3 (OGC 12-128r18) vector features, through SQLite.
//!
//! One table per feature type, geometry as WKB with Z. Surfaces are stored as the polygons of
//! their triangles, alignments as their centre line; every property goes into a JSON column.
//! Raster tiles are neither read nor written.

use crate::error::*;
use crate::import::Collector;
use crate::primitives::*;
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::path::Path;

/// "GPKG"
const APPLICATION_ID: i32 = 0x4750_4B47;

/// GeoPackage reader
#[derive(Default)]
pub struct GeoPackageReader;

impl GeoPackageReader {
    pub fn new() -> Self {
        Self
    }

    /// Read every feature table of a file
    pub fn import_from_file<P: AsRef<Path>>(&self, path: P) -> InteropResult<ImportResult> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut c = Collector::default();
        let layers: Vec<(String, String, i64)> = conn
            .prepare("SELECT c.table_name, g.column_name, g.srs_id FROM gpkg_contents c JOIN gpkg_geometry_columns g USING (table_name) WHERE c.data_type = 'features' ORDER BY 1")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let others: i64 = conn.query_row("SELECT count(*) FROM gpkg_contents WHERE data_type <> 'features'", [], |r| r.get(0))?;
        if others > 0 {
            c.warn(format!("{others} tables that are not features not read"));
        }
        for (table, column, srs) in layers {
            c.crs = conn
                .query_row("SELECT organization, organization_coordsys_id FROM gpkg_spatial_ref_sys WHERE srs_id = ?", [srs], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .ok()
                .filter(|(_, id)| *id > 0)
                .map(|(org, id)| CrsRef::new(org.to_uppercase(), id as u32));
            read_layer(&conn, &table, &column, &mut c)?;
        }
        Ok(c.finish(InteropFormat::GeoPackage))
    }
}

/// GeoPackage writer
#[derive(Default)]
pub struct GeoPackageWriter;

impl GeoPackageWriter {
    pub fn new() -> Self {
        Self
    }

    /// Write features to a new file; an existing file is refused
    pub fn export_to_file<P: AsRef<Path>>(&self, path: P, features: &[InteropFeature]) -> InteropResult<ExportResult> {
        export_geopackage_sqlite(path, features)
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn table_of(t: InteropFeatureType) -> &'static str {
    use InteropFeatureType as T;
    match t {
        T::Point => "points",
        T::LineString => "lines",
        T::Polygon => "polygons",
        T::Alignment => "alignments",
        T::Parcel => "parcels",
        T::Pipe => "pipes",
        T::Structure => "structures",
        T::Building => "buildings",
        T::Surface | T::Terrain => "surfaces",
        _ => "other",
    }
}

// ---------------------------------------------------------------- writing

/// Write features to a new GeoPackage.
pub fn export_geopackage_sqlite<P: AsRef<Path>>(path: P, features: &[InteropFeature]) -> InteropResult<ExportResult> {
    let path = path.as_ref();
    if path.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, path.display().to_string()).into());
    }
    if features.is_empty() {
        return Err(InteropError::InvalidGeometry("no features".into()));
    }
    let mut blobs = Vec::with_capacity(features.len());
    for f in features {
        blobs.push(wkb(&f.geometry)?);
    }
    let result = write(path, features, &blobs);
    if result.is_err() {
        let _ = std::fs::remove_file(path); // ours, and incomplete
    }
    result?;
    Ok(ExportResult {
        format: InteropFormat::GeoPackage,
        file_path: path.display().to_string(),
        file_size_bytes: std::fs::metadata(path)?.len(),
        features_exported: features.len(),
        errors: Vec::new(),
        processing_time_ms: 0,
    })
}

fn write(path: &Path, features: &[InteropFeature], blobs: &[(&str, Vec<u8>)]) -> InteropResult<()> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "application_id", APPLICATION_ID)?;
    conn.pragma_update(None, "user_version", 10300)?;
    let tx = conn.transaction()?;
    tx.execute_batch(
        "CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT NOT NULL, srs_id INTEGER NOT NULL PRIMARY KEY, organization TEXT NOT NULL,
           organization_coordsys_id INTEGER NOT NULL, definition TEXT NOT NULL, description TEXT);
         CREATE TABLE gpkg_contents (table_name TEXT NOT NULL PRIMARY KEY, data_type TEXT NOT NULL, identifier TEXT UNIQUE, description TEXT DEFAULT '',
           last_change DATETIME NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')), min_x DOUBLE, min_y DOUBLE, max_x DOUBLE, max_y DOUBLE, srs_id INTEGER,
           CONSTRAINT fk_gc_r_srs_id FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys(srs_id));
         CREATE TABLE gpkg_geometry_columns (table_name TEXT NOT NULL, column_name TEXT NOT NULL, geometry_type_name TEXT NOT NULL, srs_id INTEGER NOT NULL,
           z TINYINT NOT NULL, m TINYINT NOT NULL, CONSTRAINT pk_geom_cols PRIMARY KEY (table_name, column_name), CONSTRAINT uk_gc_table_name UNIQUE (table_name),
           CONSTRAINT fk_gc_tn FOREIGN KEY (table_name) REFERENCES gpkg_contents(table_name), CONSTRAINT fk_gc_srs FOREIGN KEY (srs_id) REFERENCES gpkg_spatial_ref_sys (srs_id));
         INSERT INTO gpkg_spatial_ref_sys VALUES ('Undefined cartesian SRS', -1, 'NONE', -1, 'undefined', 'undefined cartesian coordinate reference system'),
           ('Undefined geographic SRS', 0, 'NONE', 0, 'undefined', 'undefined geographic coordinate reference system'),
           ('WGS 84 geodetic', 4326, 'EPSG', 4326, 'GEOGCS[\"WGS 84\",DATUM[\"WGS_1984\",SPHEROID[\"WGS 84\",6378137,298.257223563,AUTHORITY[\"EPSG\",\"7030\"]],AUTHORITY[\"EPSG\",\"6326\"]],PRIMEM[\"Greenwich\",0,AUTHORITY[\"EPSG\",\"8901\"]],UNIT[\"degree\",0.0174532925199433,AUTHORITY[\"EPSG\",\"9122\"]],AUTHORITY[\"EPSG\",\"4326\"]]', 'longitude/latitude coordinates');",
    )?;

    // a table holds one type in one reference system
    let mut tables: BTreeMap<(&str, i64), Vec<usize>> = BTreeMap::new();
    for (i, f) in features.iter().enumerate() {
        let srs = f.crs.as_ref().filter(|c| c.authority.eq_ignore_ascii_case("EPSG")).map_or(-1, |c| c.code as i64);
        tables.entry((table_of(f.feature_type), srs)).or_default().push(i);
    }
    for (&(base, srs), rows) in &tables {
        let table = if tables.keys().filter(|(b, _)| *b == base).count() > 1 { format!("{base}_{}", srs.max(0)) } else { base.to_string() };
        if srs > 0 {
            // the definition stays open: readers take it from the EPSG code
            tx.execute("INSERT OR IGNORE INTO gpkg_spatial_ref_sys VALUES (?1, ?2, 'EPSG', ?2, 'undefined', NULL)", params![format!("EPSG:{srs}"), srs])?;
        }
        let mut bounds = BoundingBox::new();
        rows.iter().flat_map(|&i| features[i].geometry.points()).for_each(|p| bounds.expand(p));
        let kind = blobs[rows[0]].0;
        let kind = if rows.iter().all(|&i| blobs[i].0 == kind) { kind } else { "GEOMETRY" };
        tx.execute(
            "INSERT INTO gpkg_contents (table_name, data_type, identifier, min_x, min_y, max_x, max_y, srs_id) VALUES (?1, 'features', ?1, ?2, ?3, ?4, ?5, ?6)",
            params![table, bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y, srs],
        )?;
        tx.execute("INSERT INTO gpkg_geometry_columns VALUES (?, 'geom', ?, ?, 1, 0)", params![table, kind, srs])?;
        tx.execute_batch(&format!(
            "CREATE TABLE {} (fid INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, geom {kind}, feature_id TEXT, feature_type TEXT, name TEXT, properties TEXT)",
            quote(&table)
        ))?;
        let mut insert = tx.prepare(&format!("INSERT INTO {} (geom, feature_id, feature_type, name, properties) VALUES (?, ?, ?, ?, ?)", quote(&table)))?;
        for &i in rows {
            let f = &features[i];
            // "GP", version 0, little endian without an envelope
            let mut blob = vec![b'G', b'P', 0, 1];
            blob.extend((srs as i32).to_le_bytes());
            blob.extend(&blobs[i].1);
            let name = f.properties.get("name").and_then(|v| v.as_str());
            insert.execute(params![blob, f.id.to_string(), format!("{:?}", f.feature_type), name, serde_json::to_string(&f.properties)?])?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn head(out: &mut Vec<u8>, kind: u32, count: Option<usize>) {
    out.push(1);
    out.extend((1000 + kind).to_le_bytes()); // with Z
    if let Some(n) = count {
        out.extend((n as u32).to_le_bytes());
    }
}

fn coords<'a>(out: &mut Vec<u8>, points: impl IntoIterator<Item = &'a Point3D>) {
    points.into_iter().flat_map(|p| [p.x, p.y, p.z]).for_each(|v| out.extend(v.to_le_bytes()));
}

fn polygon<'a>(out: &mut Vec<u8>, rings: impl ExactSizeIterator<Item = Vec<&'a Point3D>>) -> InteropResult<()> {
    head(out, 3, Some(rings.len()));
    for mut r in rings {
        if r.first().zip(r.last()).is_some_and(|(a, b)| (a.x, a.y, a.z) != (b.x, b.y, b.z)) {
            r.push(r[0]);
        }
        if r.len() < 4 {
            return Err(InteropError::InvalidGeometry("polygon ring with fewer than three corners".into()));
        }
        out.extend((r.len() as u32).to_le_bytes());
        coords(out, r);
    }
    Ok(())
}

/// The geometry type name and its WKB.
fn wkb(g: &InteropGeometry) -> InteropResult<(&'static str, Vec<u8>)> {
    if !g.points().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
        return Err(InteropError::InvalidGeometry("non-finite coordinate".into()));
    }
    let mut out = Vec::new();
    let mut line = |points: Vec<&Point3D>| {
        if points.len() < 2 {
            return Err(InteropError::InvalidGeometry("line with fewer than two points".into()));
        }
        head(&mut out, 2, Some(points.len()));
        coords(&mut out, points);
        Ok("LINESTRING")
    };
    let kind = match g {
        InteropGeometry::LineString(l) => line(l.iter().collect())?,
        InteropGeometry::Alignment(a) => line(a.stations.iter().map(|s| &s.point).collect())?,
        InteropGeometry::Pipe(p) => line(vec![&p.start_point, &p.end_point])?,
        InteropGeometry::Point(p) => {
            head(&mut out, 1, None);
            coords(&mut out, [p]);
            "POINT"
        }
        InteropGeometry::Structure(s) => {
            head(&mut out, 1, None);
            coords(&mut out, [&s.location]);
            "POINT"
        }
        InteropGeometry::Polygon(rings) if !rings.is_empty() => {
            polygon(&mut out, rings.iter().map(|r| r.iter().collect()))?;
            "POLYGON"
        }
        InteropGeometry::Parcel(p) => {
            let rings: Vec<_> = std::iter::once(&p.boundary).chain(&p.holes).collect();
            polygon(&mut out, rings.into_iter().map(|r| r.iter().collect()))?;
            "POLYGON"
        }
        InteropGeometry::Building(b) => {
            let rings: Vec<_> = std::iter::once(&b.footprint).chain(&b.holes).collect();
            polygon(&mut out, rings.into_iter().map(|r| r.iter().collect()))?;
            "POLYGON"
        }
        InteropGeometry::Surface(s) => {
            let triangles = s.triangles.as_deref().filter(|t| !t.is_empty()).ok_or_else(|| InteropError::InvalidGeometry("surface has no triangles".into()))?;
            head(&mut out, 6, Some(triangles.len()));
            for t in triangles {
                let corners: Option<Vec<&Point3D>> = t.iter().map(|i| s.points.get(*i)).collect();
                let corners = corners.ok_or_else(|| InteropError::InvalidGeometry("face index out of range".into()))?;
                polygon(&mut out, std::iter::once(corners))?;
            }
            "MULTIPOLYGON"
        }
        InteropGeometry::Polygon(_) => return Err(InteropError::InvalidGeometry("polygon without rings".into())),
        InteropGeometry::Raster(_) => return Err(InteropError::UnsupportedFeature("raster tiles in a GeoPackage".into())),
    };
    Ok((kind, out))
}

// ---------------------------------------------------------------- reading

fn read_layer(conn: &Connection, table: &str, column: &str, c: &mut Collector) -> InteropResult<()> {
    let mut statement = conn.prepare(&format!("SELECT * FROM {}", quote(table)))?;
    let names: Vec<String> = statement.column_names().iter().map(|s| s.to_string()).collect();
    let at = names.iter().position(|n| n.eq_ignore_ascii_case(column)).ok_or_else(|| InteropError::MissingElement(format!("column {column} of {table}")))?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let mut props: Vec<(&str, serde_json::Value)> = vec![("layer", table.into())];
        for (i, n) in names.iter().enumerate().filter(|(i, _)| *i != at) {
            let value = match row.get_ref(i)? {
                ValueRef::Integer(v) => v.into(),
                ValueRef::Real(v) => v.into(),
                ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned().into(),
                _ => continue,
            };
            props.push((n, value));
        }
        let ValueRef::Blob(blob) = row.get_ref(at)? else {
            c.warn(format!("{table}: row without geometry"));
            continue;
        };
        let name = props.iter().find(|(k, _)| k.eq_ignore_ascii_case("name")).and_then(|(_, v)| v.as_str()).unwrap_or_default().to_string();
        let mut shapes = Vec::new();
        body(blob).and_then(|b| Wkb { b, i: 0 }.geometry(&mut shapes, 0)).ok_or_else(|| InteropError::InvalidGeometry(format!("{table}: geometry that is damaged or of a curved type")))?;
        if shapes.is_empty() {
            c.warn(format!("{table}: empty geometry"));
        }
        for g in shapes {
            let kind = match g {
                InteropGeometry::Point(_) => InteropFeatureType::Point,
                InteropGeometry::LineString(_) => InteropFeatureType::LineString,
                _ => InteropFeatureType::Polygon,
            };
            c.add(kind, &name, g, &props);
        }
    }
    Ok(())
}

/// The WKB behind the GeoPackage header.
fn body(b: &[u8]) -> Option<&[u8]> {
    if b.get(..2)? != b"GP" {
        return None;
    }
    let envelope = match (b.get(3)? >> 1) & 7 {
        0 => 0,
        1 => 32,
        2 | 3 => 48,
        4 => 64,
        _ => return None,
    };
    b.get(8 + envelope..)
}

struct Wkb<'a> {
    b: &'a [u8],
    i: usize,
}

impl Wkb<'_> {
    fn take<const N: usize>(&mut self, little: bool) -> Option<[u8; N]> {
        let mut v: [u8; N] = self.b.get(self.i..self.i + N)?.try_into().ok()?;
        self.i += N;
        if !little {
            v.reverse();
        }
        Some(v)
    }

    fn points(&mut self, little: bool, (z, m): (bool, bool), n: u32) -> Option<Vec<Point3D>> {
        let mut out = Vec::new();
        for _ in 0..n {
            let mut num = || Some(f64::from_le_bytes(self.take(little)?));
            let (x, y) = (num()?, num()?);
            let height = if z { num()? } else { 0.0 };
            if m {
                num()?;
            }
            out.push(Point3D::new(x, y, height));
        }
        Some(out)
    }

    /// Simple parts, whatever collection they come in.
    fn geometry(&mut self, out: &mut Vec<InteropGeometry>, depth: u32) -> Option<()> {
        let little = *self.b.get(self.i)? == 1;
        self.i += 1;
        let code = u32::from_le_bytes(self.take(little)?);
        // ISO adds 1000 for Z, 2000 for M; EWKB sets high bits
        let (iso, base) = ((code & 0xffff) / 1000, (code & 0xffff) % 1000);
        let dims = (iso == 1 || iso == 3 || code & 0x8000_0000 != 0, iso >= 2 || code & 0x4000_0000 != 0);
        let count = |s: &mut Self| Some(u32::from_le_bytes(s.take(little)?));
        match base {
            1 => {
                let p = self.points(little, dims, 1)?.remove(0);
                if !p.x.is_nan() {
                    out.push(InteropGeometry::Point(p));
                }
            }
            2 => {
                let n = count(self)?;
                let l = self.points(little, dims, n)?;
                if !l.is_empty() {
                    out.push(InteropGeometry::LineString(l));
                }
            }
            3 => {
                let n = count(self)?;
                let mut rings = Vec::new();
                for _ in 0..n {
                    let k = count(self)?;
                    rings.push(self.points(little, dims, k)?);
                }
                if !rings.is_empty() {
                    out.push(InteropGeometry::Polygon(rings));
                }
            }
            4..=7 if depth < 16 => {
                for _ in 0..count(self)? {
                    self.geometry(out, depth + 1)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
}

/// Convert engineering types to GeoPackage features
pub fn engineering_surface_to_geopackage(surface: &engineering_terrain::surface::TerrainModel) -> InteropResult<InteropFeature> {
    crate::landxml::engineering_surface_to_landxml(surface)
}
