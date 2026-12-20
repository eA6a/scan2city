//! The readers against small files with known answers, and against our own writers.
use engineering_interop::import::{import_str, landxml::elevation};
use engineering_interop::primitives::{InteropFormat as F, *};
use engineering_interop::terrain_export::{citygml, ifc, landxml, TerrainMesh};
use std::f64::consts::PI;

fn surface(f: &InteropFeature) -> &TerrainSurface {
    let InteropGeometry::Surface(s) = &f.geometry else { panic!("{:?}", f.geometry) };
    s
}

fn near(a: f64, b: f64, tolerance: f64) {
    assert!((a - b).abs() < tolerance, "{a} is not {b}");
}

#[test]
fn what_we_write_reads_back() {
    let mesh = TerrainMesh {
        name: "أرض".into(),
        epsg: Some(2193),
        origin: [1_800_000.0, 5_800_000.0, 10.0],
        points: vec![[0.0, 0.0, 1.0], [10.0, 0.0, 2.0], [10.0, 20.0, 3.0], [0.0, 20.0, 4.0]],
        faces: vec![[0, 1, 2], [0, 2, 3]],
        ..Default::default()
    };
    for (format, text) in [(F::LandXML, landxml(&mesh)), (F::CityGML, citygml(&mesh)), (F::IFC, ifc(&mesh))] {
        let r = import_str(format, &text.unwrap()).unwrap();
        assert_eq!((r.features.len(), r.warnings.len()), (1, 0), "{format:?} {:?}", r.warnings);
        let f = &r.features[0];
        assert_eq!(f.feature_type, InteropFeatureType::Terrain);
        assert_eq!(f.properties["name"], "أرض");
        assert_eq!(f.crs.as_ref().map(|c| c.code), Some(2193), "{format:?}");
        let s = surface(f);
        assert_eq!((s.points.len(), s.triangles.as_ref().unwrap().len()), (4, 2));
        near(s.areas().1, 200.0, 1e-6);
        let b = r.statistics.bounds.unwrap();
        for (a, e) in [(b.min_x, 1_800_000.0), (b.max_x, 1_800_010.0), (b.min_y, 5_800_000.0), (b.max_y, 5_800_020.0), (b.min_z, 11.0), (b.max_z, 14.0)] {
            near(a, e, 1e-6);
        }
    }
}

const LANDXML: &str = r#"<?xml version="1.0"?><l:LandXML xmlns:l="x"><l:Units><l:Imperial linearUnit="foot" diameterUnit="inch"/></l:Units>
<l:CgPoints><l:CgPoint name="1" code="BM">200 100 10</l:CgPoint></l:CgPoints>
<l:Surfaces><l:Surface name="s"><l:Definition surfType="TIN"><l:Pnts><l:P id="7">0 0 0</l:P><l:P id="8">0 10 0</l:P><l:P id="9">10 0 0</l:P><l:P id="10">10 10 0</l:P></l:Pnts>
<l:Faces><l:F>7 8 9</l:F><l:F i="1">8 10 9</l:F><l:F>8 10 99</l:F></l:Faces></l:Definition></l:Surface></l:Surfaces>
<l:Parcels><l:Parcel name="D"><l:CoordGeom><l:Line><l:Start>0 0</l:Start><l:End>0 20</l:End></l:Line>
<l:Curve rot="ccw"><l:Start>0 20</l:Start><l:Center>0 10</l:Center><l:End>0 0</l:End></l:Curve></l:CoordGeom></l:Parcel>
<l:Parcel name="open"><l:CoordGeom><l:Line><l:Start>0 0</l:Start><l:End>0 20</l:End></l:Line></l:CoordGeom></l:Parcel></l:Parcels>
<l:Alignments><l:Alignment name="a" staStart="100"><l:CoordGeom><l:Line><l:Start>0 0</l:Start><l:End>100 0</l:End></l:Line>
<l:Curve rot="cw"><l:Start>100 0</l:Start><l:Center>100 50</l:Center><l:End>150 50</l:End></l:Curve></l:CoordGeom>
<l:Profile><l:ProfAlign><l:PVI>100 10</l:PVI><l:ParaCurve length="40">150 11</l:ParaCurve><l:PVI>200 9</l:PVI></l:ProfAlign></l:Profile></l:Alignment></l:Alignments>
<l:PipeNetworks><l:PipeNetwork><l:Structs><l:Struct name="A" elevRim="12"><l:Center>0 0</l:Center><l:Invert elev="5" refPipe="p"/></l:Struct>
<l:Struct name="B" elevRim="11"><l:Center>0 100</l:Center><l:Invert elev="4" refPipe="p"/></l:Struct></l:Structs>
<l:Pipes><l:Pipe name="p" refStart="A" refEnd="B"><l:CircPipe diameter="12"/></l:Pipe></l:Pipes></l:PipeNetwork></l:PipeNetworks></l:LandXML>"#;

#[test]
fn landxml_in_feet() {
    const FT: f64 = 0.3048;
    let r = import_str(F::LandXML, LANDXML).unwrap();
    let s = &r.statistics;
    assert_eq!((s.points, s.surfaces, s.parcels, s.alignments, s.structures, s.pipes), (1, 1, 1, 1, 2, 1));
    assert_eq!(r.warnings.len(), 2, "{:?}", r.warnings); // the bad face, the open parcel
    for f in &r.features {
        match &f.geometry {
            // northing first in the file
            InteropGeometry::Point(p) => assert_eq!((p.x, p.y, p.z), (100.0 * FT, 200.0 * FT, 10.0 * FT)),
            InteropGeometry::Surface(t) => near(t.areas().0, 50.0 * FT * FT, 1e-12),
            // half a disc of radius 10: exact, not the area of the chords
            InteropGeometry::Parcel(p) => near(p.area, 50.0 * PI * FT * FT, 1e-9),
            InteropGeometry::Pipe(p) => {
                near(p.slope, 0.01, 1e-12);
                near(p.diameter, FT, 1e-12);
                near(p.start_point.z, 5.0 * FT, 1e-12);
            }
            InteropGeometry::Alignment(a) => {
                near(a.horizontal.iter().map(|e| e.length).sum(), (100.0 + 25.0 * PI) * FT, 1e-9);
                let last = a.stations.last().unwrap();
                near(last.station, (200.0 + 25.0 * PI) * FT, 1e-9);
                near(last.direction, PI / 2.0, 1e-9); // now eastbound
                // g1 = 2%, g2 = -4%, curve 130..170: at its middle 11 - 0.06 * 40 / 8
                for (station, z) in [(100.0, 10.0), (130.0, 10.6), (150.0, 10.7), (170.0, 10.2), (200.0, 9.0)] {
                    near(elevation(&a.vertical, station * FT).unwrap(), z * FT, 1e-9);
                }
                assert!(elevation(&a.vertical, 201.0 * FT).is_none());
            }
            InteropGeometry::Structure(_) => {}
            g => panic!("{g:?}"),
        }
    }
}

#[test]
fn citygml_references_holes_and_parts() {
    // a wall with a window hole, through a reference, and a part of its own
    let text = r##"<core:CityModel xmlns:core="c" xmlns:bldg="b" xmlns:gml="g" xmlns:xlink="x"><core:cityObjectMember><bldg:Building gml:id="B1"><gml:name>House</gml:name>
<bldg:measuredHeight uom="m">7.5</bldg:measuredHeight>
<bldg:lod1Solid><gml:Solid><gml:exterior/></gml:Solid></bldg:lod1Solid>
<bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember xlink:href="#w"/><gml:surfaceMember xlink:href="#gone"/></gml:MultiSurface></bldg:lod2MultiSurface>
<bldg:consistsOfBuildingPart><bldg:BuildingPart gml:id="P1"><bldg:lod2MultiSurface><gml:MultiSurface><gml:surfaceMember><gml:Polygon gml:id="w"><gml:exterior><gml:LinearRing>
<gml:pos>0 0 0</gml:pos><gml:pos>10 0 0</gml:pos><gml:pos>10 0 5</gml:pos><gml:pos>0 0 5</gml:pos><gml:pos>0 0 0</gml:pos></gml:LinearRing></gml:exterior>
<gml:interior><gml:LinearRing><gml:posList>2 0 1 2 0 2 4 0 2 4 0 1 2 0 1</gml:posList></gml:LinearRing></gml:interior></gml:Polygon></gml:surfaceMember></gml:MultiSurface></bldg:lod2MultiSurface></bldg:BuildingPart></bldg:consistsOfBuildingPart>
</bldg:Building></core:cityObjectMember></core:CityModel>"##;
    let r = import_str(F::CityGML, text).unwrap();
    assert_eq!(r.statistics.buildings, 2);
    assert_eq!(r.warnings, ["reference to something outside the file"]);
    for f in &r.features {
        near(surface(f).areas().0, 48.0, 1e-9);
    }
    assert_eq!((&r.features[0].properties["height"], &r.features[0].properties["lod"]), (&7.5.into(), &2.into()));
}

#[test]
fn ifc_units_placements_and_extrusions() {
    // millimetres; a 2 x 1 x 3 m box with a round hole of 0.25 m radius, placed on a turned storey
    let text = "ISO-10303-21;\nHEADER;FILE_SCHEMA(('IFC4'));ENDSEC;\nDATA;/* a comment; */
#1=IFCPROJECT('p',$,'P',$,$,$,$,(#9),#2);#2=IFCUNITASSIGNMENT((#4,#3));#3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);#4=IFCSIUNIT(*,.AREAUNIT.,$,.SQUARE_METRE.);
#5=IFCCARTESIANPOINT((10000.,0.,0.));#6=IFCDIRECTION((0.,1.,0.));#7=IFCAXIS2PLACEMENT3D(#5,$,#6);#8=IFCLOCALPLACEMENT($,#7);
#10=IFCCARTESIANPOINT((1000.,0.,500.));#11=IFCAXIS2PLACEMENT3D(#10,$,$);#12=IFCLOCALPLACEMENT(#8,#11);
#20=IFCCARTESIANPOINTLIST2D(((0.,0.),(2000.,0.),(2000.,1000.),(0.,1000.)));#21=IFCINDEXEDPOLYCURVE(#20,(IFCLINEINDEX((1,2,3,4,1))),$);
#22=IFCCARTESIANPOINTLIST2D(((750.,500.),(1000.,750.),(1250.,500.),(1000.,250.)));#23=IFCINDEXEDPOLYCURVE(#22,(IFCARCINDEX((1,2,3)),IFCARCINDEX((3,4,1))),$);
#24=IFCARBITRARYPROFILEDEFWITHVOIDS(.AREA.,$,#21,(#23));#25=IFCDIRECTION((0.,0.,1.));#26=IFCEXTRUDEDAREASOLID(#24,$,#25,3000.);
#27=IFCSHAPEREPRESENTATION(#9,'Body','SweptSolid',(#26,#99));#28=IFCPRODUCTDEFINITIONSHAPE($,$,(#27));
#29=IFCCOLUMN('guid',$,'it''s \\X2\\0639\\X0\\',$,$,#12,#28,$,$);#30=IFCSLAB('other',$,$,$,$,#12,#31,$,$);
#31=IFCPRODUCTDEFINITIONSHAPE($,$,(#32));#32=IFCSHAPEREPRESENTATION(#9,'Body','CSG',(#33));#33=IFCBOOLEANRESULT(.DIFFERENCE.,#26,#26);
ENDSEC;END-ISO-10303-21;";
    let r = import_str(F::IFC, text).unwrap();
    assert_eq!(r.features.len(), 1);
    assert_eq!(r.warnings, ["IFCBOOLEANRESULT not read", "IFCSLAB without readable geometry"]);
    let f = &r.features[0];
    assert_eq!((&f.properties["name"], &f.properties["global_id"]), (&"it's ع".into(), &"guid".into()));
    // the circle is a polygon of 64 sides
    near(surface(f).closed_volume().unwrap(), 3.0 * (2.0 - PI / 16.0), 2e-3);
    // x runs north from (10, 0): the column starts 1 m up the storey's axis and spreads west
    let b = r.statistics.bounds.as_ref().unwrap();
    for (a, e) in [(b.min_x, 9.0), (b.max_x, 10.0), (b.min_y, 1.0), (b.max_y, 3.0), (b.min_z, 0.5), (b.max_z, 3.5)] {
        near(a, e, 1e-9);
    }
}

#[test]
fn damaged_files_are_errors() {
    for (format, text) in [
        (F::LandXML, &LANDXML[..LANDXML.len() / 2]),
        (F::LandXML, "<LandXML><Surfaces/></LandXML>"), // no units
        (F::LandXML, "<CityModel/>"),
        (F::CityGML, "<CityModel><a></CityModel>"),
        (F::CityGML, ""),
        (F::IFC, "<ifcXML/>"),
        (F::IFC, "ISO-10303-21;DATA;#1=IFCWALL((1,2;ENDSEC;"),
        (F::IFC, "ISO-10303-21;DATA;#1=IFCWALL(1);"),
    ] {
        assert!(import_str(format, text).is_err(), "{format:?} {text:.40}");
    }
}

#[cfg(feature = "geopackage")]
#[test]
fn geopackage_round_trip() {
    use engineering_interop::geopackage::*;
    let dir = std::env::var("GPKG_DIR").map(Into::into).unwrap_or_else(|_| std::env::temp_dir());
    let path = dir.join(format!("interop-{}.gpkg", std::process::id()));
    let features = import_str(F::LandXML, LANDXML).unwrap().features;
    GeoPackageWriter::new().export_to_file(&path, &features).unwrap();
    assert!(GeoPackageWriter::new().export_to_file(&path, &features).is_err(), "an existing file stays");
    let r = GeoPackageReader::new().import_from_file(&path).unwrap();
    if std::env::var("GPKG_DIR").is_err() {
        std::fs::remove_file(&path).unwrap();
    }
    // the surface comes back as its one triangle
    assert_eq!((r.features.len(), r.warnings.len()), (features.len(), 0));
    for f in &features {
        let back = r.features.iter().find(|b| b.properties["feature_id"] == f.id.to_string()).unwrap();
        let ends = |g: &InteropGeometry| g.points().next().map(|p| (p.x, p.y, p.z)).unwrap();
        assert_eq!(ends(&f.geometry), ends(&back.geometry));
        assert_eq!(f.properties.get("name"), back.properties.get("name"));
        if !matches!(f.geometry, InteropGeometry::Surface(_)) {
            assert_eq!(f.geometry.points().count(), back.geometry.points().count());
        }
    }
}

#[test]
fn a_grid_becomes_a_surface() {
    use engineering_geometry::primitives::{CrsRef, Point2D};
    use engineering_terrain::surface::{EngineeringGrid, TerrainModel};
    let crs = CrsRef::new("EPSG".into(), 2193);
    let mut model = TerrainModel::new_dtm("g".into(), crs.clone());
    assert!(engineering_interop::landxml::engineering_surface_to_landxml(&model).is_err());
    let mut grid = EngineeringGrid::new(Point2D::new(100.0, 200.0), 2.0, 3, 3, crs);
    grid.values.fill(5.0);
    grid.values[8] = f32::NAN; // the far corner has no data
    model.grid = Some(grid);
    for f in [engineering_interop::landxml::engineering_surface_to_landxml(&model), engineering_interop::citygml::engineering_terrain_to_citygml(&model)] {
        let f = f.unwrap();
        near(surface(&f).areas().0, 12.0, 1e-9); // three whole cells
        assert_eq!((surface(&f).points[0].x, surface(&f).points[0].y, surface(&f).points[0].z), (101.0, 201.0, 5.0));
    }
}
