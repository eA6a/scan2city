//! Version-delta archives of tilesets (`mpt pack` / `mpt unpack`).
//!
//! Successive conversions of the same survey share most of their bytes, but every `.mpt` is already
//! one zstd frame, so a general-purpose archiver finds nothing left to squeeze. A pack is stored
//! *relative to a base tileset* (normally the current conversion of the same area):
//!   - `ref`    the file is byte-identical to some file of the base: 0 bytes, just its path;
//!   - `delta`  a tile whose decompressed body is coded with zstd using the base tile of the same
//!              name (decompressed) as a raw-content dictionary, so unchanged columns (terrain, trees,
//!              textures) cost almost nothing and only what the converter changed is stored;
//!   - `raw`    a tile with no counterpart in the base: its body re-coded with zstd 22, long window;
//!   - `store`  anything else (tileset.json...), zstd 22 with the base file of the same name as dictionary.
//! Tiles are rebuilt by compressing the body again at the level that reproduced the original frame
//! exactly (found while packing) behind the tile's original 12-byte header. Every entry is unpacked
//! and compared while packing, and each file carries an FNV-1a hash checked on unpack, so a restore is
//! byte-exact or fails loudly; a tile that cannot be reproduced falls back to `store`.
//!
//! Layout: `"MPTPACK1" | u32 manifest length | manifest JSON | blobs`.

use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"MPTPACK1";
/// zstd levels tried, in order, to reproduce an original tile frame.
const LEVELS: [i32; 6] = [19, 22, 3, 9, 15, 21];

#[derive(Serialize, Deserialize)]
struct Manifest {
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    len: u64,
    hash: String,
    mode: String,
    /// `ref`: the base file holding the same bytes
    #[serde(default, skip_serializing_if = "Option::is_none")]
    src: Option<String>,
    /// `delta` / `raw`: original tile header (hex) and the zstd level that rebuilds the frame
    #[serde(default, skip_serializing_if = "Option::is_none")]
    header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<i32>,
    #[serde(default)]
    off: u64,
    #[serde(default)]
    size: u64,
}

fn fnv(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    ensure!(s.len() % 2 == 0, "bad hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).context("bad hex")).collect()
}

/// All files under `dir`, as `/`-separated relative paths, sorted.
fn walk(dir: &Path) -> Result<Vec<String>> {
    fn rec(root: &Path, d: &Path, out: &mut Vec<String>) -> Result<()> {
        for e in fs::read_dir(d).with_context(|| format!("reading {}", d.display()))? {
            let p = e?.path();
            if p.is_dir() {
                rec(root, &p, out)?;
            } else {
                out.push(p.strip_prefix(root)?.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    rec(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn is_tile(b: &[u8]) -> bool {
    b.len() >= 12 && &b[..4] == b"MPT3" && u16::from_le_bytes([b[6], b[7]]) & 1 == 1
}

fn compress(data: &[u8], dict: Option<&[u8]>, level: i32) -> Result<Vec<u8>> {
    let mut c = match dict {
        Some(d) => zstd::bulk::Compressor::with_dictionary(level, d)?,
        None => zstd::bulk::Compressor::new(level)?,
    };
    c.long_distance_matching(true)?;
    c.window_log(27)?;
    Ok(c.compress(data)?)
}

fn decompress(data: &[u8], dict: Option<&[u8]>, cap: usize) -> Result<Vec<u8>> {
    let mut d = match dict {
        Some(x) => zstd::bulk::Decompressor::with_dictionary(x)?,
        None => zstd::bulk::Decompressor::new()?,
    };
    d.window_log_max(27)?;
    Ok(d.decompress(data, cap)?)
}

/// Rebuild a tile frame from its header and body at `level`.
fn reframe(header: &[u8], body: &[u8], level: i32) -> Result<Vec<u8>> {
    let mut out = header.to_vec();
    out.extend(zstd::bulk::compress(body, level)?);
    Ok(out)
}

struct Base {
    dir: PathBuf,
    by_hash: HashMap<String, String>,
}

impl Base {
    fn read(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join(rel)).ok()
    }
}

/// Restore one entry's bytes (shared by pack-time verification and unpack).
fn restore(e: &Entry, blob: &[u8], base: &Base) -> Result<Vec<u8>> {
    let cap = (e.len as usize).max(1) * 8 + (64 << 20);
    let same = || base.read(&e.path);
    let body_of = |b: Vec<u8>| -> Option<Vec<u8>> { mpt_format::decode::unframe(&b).ok() };
    let out = match e.mode.as_str() {
        "ref" => base.read(e.src.as_deref().unwrap_or(&e.path)).with_context(|| format!("base file missing for {}", e.path))?,
        "store" => decompress(blob, same().as_deref(), e.len as usize)?,
        "delta" | "raw" => {
            let dict = if e.mode == "delta" { Some(same().and_then(body_of).with_context(|| format!("base tile missing for {}", e.path))?) } else { None };
            let body = decompress(blob, dict.as_deref(), cap)?;
            reframe(&unhex(e.header.as_deref().unwrap_or(""))?, &body, e.level.unwrap_or(19))?
        }
        m => bail!("unknown mode {m}"),
    };
    ensure!(out.len() as u64 == e.len && fnv(&out) == e.hash, "{}: restored bytes do not match", e.path);
    Ok(out)
}

fn pack_one(rel: &str, bytes: &[u8], base: &Base) -> Result<(Entry, Vec<u8>)> {
    let hash = fnv(bytes);
    let mut e = Entry { path: rel.into(), len: bytes.len() as u64, hash: hash.clone(), mode: "ref".into(), src: None, header: None, level: None, off: 0, size: 0 };
    if let Some(src) = base.by_hash.get(&hash) {
        if base.read(src).as_deref() == Some(bytes) {
            if src != rel {
                e.src = Some(src.clone());
            }
            return Ok((e, Vec::new()));
        }
    }
    let same = base.read(rel);
    let mut best: Option<(Entry, Vec<u8>)> = None;
    let mut consider = |cand: Entry, blob: Vec<u8>| {
        if best.as_ref().is_none_or(|(_, b)| blob.len() < b.len()) && restore(&cand, &blob, base).is_ok() {
            best = Some((cand, blob));
        }
    };
    if is_tile(bytes) {
        if let Ok(body) = mpt_format::decode::unframe(bytes) {
            if let Some(level) = LEVELS.iter().copied().find(|&l| reframe(&bytes[..12], &body, l).ok().as_deref() == Some(bytes)) {
                let tile = |mode: &str| Entry {
                    path: rel.into(),
                    len: bytes.len() as u64,
                    hash: hash.clone(),
                    mode: mode.into(),
                    src: None,
                    header: Some(hex(&bytes[..12])),
                    level: Some(level),
                    off: 0,
                    size: 0,
                };
                if let Some(dict) = same.as_deref().and_then(|b| mpt_format::decode::unframe(b).ok()) {
                    consider(tile("delta"), compress(&body, Some(&dict), 22)?);
                }
                consider(tile("raw"), compress(&body, None, 22)?);
            }
        }
    }
    let store = Entry { mode: "store".into(), ..e };
    consider(store, compress(bytes, same.as_deref(), 22)?);
    best.with_context(|| format!("{rel}: no encoding round-trips"))
}

/// `mpt pack DIR --base BASE -o OUT.mptpack`
pub fn pack(dir: &Path, base_dir: &Path, out: &Path) -> Result<()> {
    let base_files = walk(base_dir)?;
    let by_hash: HashMap<String, String> = base_files.par_iter().map(|r| Ok((fnv(&fs::read(base_dir.join(r))?), r.clone()))).collect::<Result<_>>()?;
    let base = Base { dir: base_dir.to_path_buf(), by_hash };
    let files = walk(dir)?;
    let packed: Vec<(Entry, Vec<u8>)> = files.par_iter().map(|r| pack_one(r, &fs::read(dir.join(r))?, &base)).collect::<Result<_>>()?;
    let mut manifest = Manifest { files: Vec::new() };
    let mut blobs = Vec::new();
    let (mut total, mut counts) = (0u64, HashMap::<String, (usize, u64, u64)>::new());
    for (mut e, blob) in packed {
        e.off = blobs.len() as u64;
        e.size = blob.len() as u64;
        total += e.len;
        let c = counts.entry(e.mode.clone()).or_default();
        *c = (c.0 + 1, c.1 + e.len, c.2 + e.size);
        blobs.extend(blob);
        manifest.files.push(e);
    }
    let json = serde_json::to_vec(&manifest)?;
    let mut f = Vec::with_capacity(12 + json.len() + blobs.len());
    f.extend(MAGIC);
    f.extend((json.len() as u32).to_le_bytes());
    f.extend(&json);
    f.extend(&blobs);
    fs::write(out, &f)?;
    let mut modes: Vec<_> = counts.into_iter().collect();
    modes.sort();
    for (m, (n, a, b)) in modes {
        eprintln!("  {m:<6} {n:>4} files  {:>8.2} MB -> {:>7.3} MB", a as f64 / 1e6, b as f64 / 1e6);
    }
    eprintln!("packed {} files, {:.2} MB -> {:.3} MB ({:.0}x), every file verified", manifest.files.len(), total as f64 / 1e6, f.len() as f64 / 1e6, total as f64 / f.len() as f64);
    Ok(())
}

/// `mpt unpack IN.mptpack --base BASE --out DIR`
pub fn unpack(input: &Path, base_dir: &Path, out: &Path) -> Result<()> {
    let f = fs::read(input)?;
    ensure!(f.len() >= 12 && &f[..8] == MAGIC, "not an MPT pack");
    let n = u32::from_le_bytes(f[8..12].try_into()?) as usize;
    let manifest: Manifest = serde_json::from_slice(&f[12..12 + n])?;
    let blobs = &f[12 + n..];
    let base = Base { dir: base_dir.to_path_buf(), by_hash: HashMap::new() };
    manifest.files.par_iter().try_for_each(|e| -> Result<()> {
        ensure!(!e.path.contains("..") && !e.path.starts_with('/'), "unsafe path {}", e.path);
        let bytes = restore(e, &blobs[e.off as usize..(e.off + e.size) as usize], &base)?;
        let p = out.join(&e.path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, bytes)?;
        Ok(())
    })?;
    eprintln!("restored {} files into {} (all hashes match)", manifest.files.len(), out.display());
    Ok(())
}
