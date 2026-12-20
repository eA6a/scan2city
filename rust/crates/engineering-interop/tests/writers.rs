//! The feature writers export one terrain surface and refuse everything else.
use engineering_geometry::primitives::{FeatureId, Point3D};
use engineering_interop::*;
use std::collections::HashMap;

fn feature(feature_type: InteropFeatureType, geometry: InteropGeometry) -> InteropFeature {
    InteropFeature {
        id: FeatureId::new(),
        feature_type,
        geometry,
        properties: HashMap::new(),
        crs: None,
        metadata: FeatureMetadata { created_at: chrono::Utc::now(), source: String::new(), version: String::new(), tags: Vec::new() },
    }
}

#[test]
fn surfaces_export_and_the_rest_is_refused() {
    let p = |x, y, z| Point3D::new(x, y, z);
    let surface = feature(
        InteropFeatureType::Surface,
        InteropGeometry::Surface(TerrainSurface { surface_type: "TIN".into(), points: vec![p(0., 0., 1.), p(9., 0., 1.), p(0., 9., 1.)], triangles: Some(vec![[0, 1, 2]]), breaklines: vec![] }),
    );
    let road = feature(InteropFeatureType::Alignment, InteropGeometry::Alignment(AlignmentData { name: "r".into(), horizontal: vec![], vertical: vec![], stations: vec![] }));

    let o = InteropOptions::default;
    let run = |f: &[InteropFeature]| {
        let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
        let ok = [
            LandXmlWriter::new(o()).export_to_writer(&mut a, f).is_ok(),
            CityGmlWriter::new(o()).export_to_writer(&mut b, f).is_ok(),
            IfcWriter::new(o()).export_to_writer(&mut c, f).is_ok(),
        ];
        (ok, [a, b, c].map(|v| String::from_utf8(v).unwrap()))
    };
    let (ok, text) = run(std::slice::from_ref(&surface));
    assert_eq!(ok, [true; 3]);
    assert!(text[0].contains("<F>1 2 3</F>") && text[1].contains("<gml:Triangle>") && text[2].contains("((1,2,3))"));
    for bad in [vec![road.clone()], vec![surface, road], vec![]] {
        let (ok, text) = run(&bad);
        assert_eq!(ok, [false; 3]);
        assert!(text.iter().all(String::is_empty), "nothing is written on refusal");
    }
}
