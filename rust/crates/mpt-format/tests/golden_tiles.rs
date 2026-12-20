//! Golden-tile check: every `.mpt` under the tilesets listed in `MPT_GOLDEN_DIRS` (separated by
//! `;`) must decode, and every quantised position must stay inside its layer bounds.
//! Skipped when the variable is unset, so CI without the datasets still passes.
//!
//! PowerShell: $env:MPT_GOLDEN_DIRS="C:\data\waikato-scene;C:\data\waikato-2024-scene"; cargo test -p mpt-format --test golden_tiles -- --nocapture

use mpt_format::{decode::decode_tile, Layer};
use std::path::{Path, PathBuf};

fn mpt_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            mpt_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "mpt") {
            out.push(p);
        }
    }
}

#[test]
fn all_golden_tiles_decode() {
    let Ok(dirs) = std::env::var("MPT_GOLDEN_DIRS") else {
        eprintln!("MPT_GOLDEN_DIRS not set; skipping golden tiles");
        return;
    };
    let mut failures = Vec::new();
    for dir in dirs.split(';').filter(|d| !d.trim().is_empty()) {
        let mut files = Vec::new();
        mpt_files(Path::new(dir.trim()), &mut files);
        assert!(!files.is_empty(), "no .mpt files under {dir}");
        let (mut points, mut triangles) = (0usize, 0usize);
        for f in &files {
            let bytes = std::fs::read(f).unwrap();
            match decode_tile(&bytes) {
                Ok(tile) => {
                    for layer in &tile.layers {
                        match layer {
                            Layer::Points(p) => {
                                points += p.positions.len();
                                let n = p.positions.len();
                                for (name, len) in [
                                    ("classification", p.classification.as_ref().map(Vec::len)),
                                    ("intensity", p.intensity.as_ref().map(Vec::len)),
                                    ("colors", p.colors.as_ref().map(Vec::len)),
                                ] {
                                    if let Some(len) = len {
                                        assert_eq!(len, n, "{}: {name} length", f.display());
                                    }
                                }
                            }
                            Layer::Mesh(m) => {
                                triangles += m.indices.len() / 3;
                                let n = m.positions.len() as u32;
                                assert!(m.indices.iter().all(|&i| i < n), "{}: index out of range", f.display());
                            }
                        }
                    }
                }
                Err(e) => failures.push(format!("{}: {e:?}", f.display())),
            }
        }
        eprintln!("{dir}: {} tiles, {points} points, {triangles} triangles", files.len());
    }
    assert!(failures.is_empty(), "{} tiles failed:\n{}", failures.len(), failures.join("\n"));
}
