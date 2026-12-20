//! Writing tiles and tileset.json.

use anyhow::{Context, Result};
use mpt_format::tileset::*;
use mpt_format::{Layer, Tile};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Output {
    pub dir: PathBuf,
    pub level: i32,
    pub stats: Mutex<Stats>,
}

impl Output {
    pub fn new(dir: &Path, level: i32) -> Result<Output> {
        std::fs::create_dir_all(dir.join("tiles")).with_context(|| format!("creating {}", dir.display()))?;
        Ok(Output { dir: dir.to_path_buf(), level, stats: Mutex::new(Stats::default()) })
    }

    /// Encode and write `tiles/<name>.mpt`; returns the content path for the tile node.
    pub fn write(&self, name: &str, tile: &Tile) -> Result<String> {
        let bytes = mpt_format::encode::encode_tile(tile, self.level);
        let rel = format!("tiles/{name}.mpt");
        std::fs::write(self.dir.join(&rel), &bytes).with_context(|| format!("writing {rel}"))?;
        let mut s = self.stats.lock().unwrap();
        s.tiles += 1;
        s.bytes += bytes.len() as u64;
        for l in &tile.layers {
            match l {
                Layer::Mesh(m) => {
                    s.triangles += m.indices.len() as u64 / 3;
                    s.features += m.features.count as u64;
                }
                Layer::Points(p) => s.points += p.positions.len() as u64,
            }
        }
        Ok(rel)
    }

    pub fn finish(self, name: &str, kind: &str, crs: Crs, root: TileNode, source_bytes: u64) -> Result<Tileset> {
        let mut stats = self.stats.into_inner().unwrap();
        stats.source_bytes = source_bytes;
        let ts = Tileset { format: TILESET_FORMAT.into(), version: 1, name: name.into(), kind: kind.into(), crs, root, stats };
        std::fs::write(self.dir.join("tileset.json"), serde_json::to_string_pretty(&ts)?)?;
        Ok(ts)
    }
}

pub fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}
