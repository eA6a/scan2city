//! Which format a file holds, and its text encoding.

use super::import_str;
use crate::error::{InteropError, InteropResult};
use crate::primitives::{ImportResult, InteropFormat};

/// The format by content, since `.xml` and `.gml` say little.
pub fn format_of(text: &str) -> Option<InteropFormat> {
    let head: String = text.chars().take(4000).collect();
    Some(if head.trim_start_matches('\u{feff}').trim_start().starts_with("ISO-10303-21") {
        InteropFormat::IFC
    } else if head.contains("<LandXML") {
        InteropFormat::LandXML
    } else if head.contains("CityModel") {
        InteropFormat::CityGML
    } else {
        return None;
    })
}

/// UTF-8, UTF-16 with a byte order mark, or else Latin-1.
fn decode(bytes: &[u8]) -> String {
    let utf16 = |unit: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|b| unit([b[0], b[1]])).collect::<Vec<_>>());
    match bytes {
        [0xff, 0xfe, ..] => utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] => utf16(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    }
}

/// Read a LandXML, CityGML or IFC (STEP) file.
pub fn import_bytes(bytes: &[u8]) -> InteropResult<ImportResult> {
    let text = decode(bytes);
    let format = format_of(&text).ok_or_else(|| InteropError::UnsupportedFormat("neither LandXML, CityGML nor IFC (STEP)".into()))?;
    import_str(format, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_latin1_and_utf16() {
        let xml = r#"<LandXML><Units><Metric linearUnit="meter"/></Units><Alignments><Alignment name="Skärgård" length="5" staStart="0"><CoordGeom><Line><Start>0 0</Start><End>3 4</End></Line></CoordGeom></Alignment></Alignments></LandXML>"#;
        let latin1: Vec<u8> = xml.chars().map(|c| c as u8).collect();
        let utf16: Vec<u8> = std::iter::once(0xfeff).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        for bytes in [xml.as_bytes(), &latin1, &utf16] {
            let r = import_bytes(bytes).unwrap();
            assert_eq!(r.features[0].properties["name"], "Skärgård");
        }
        assert!(import_bytes(b"AC1032").is_err() && import_bytes(b"").is_err());
    }
}
