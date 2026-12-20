//! True-colour orthophoto from a tiled GeoTIFF / COG (such as the LINZ aerial imagery on the
//! public `nz-imagery` bucket), cropped to the local frame of a LiDAR tileset.
//!
//! Only what such files use is read: classic or BigTIFF, one tiled RGB(A) 8-bit image, WebP
//! (GDAL code 50001), georeferenced by ModelPixelScale + ModelTiepoint in the same
//! projected grid as the points. Only the tiles over the requested extent are decoded.

use crate::appearance::Ortho;
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

struct Ifd {
    width: usize,
    height: usize,
    tile_w: usize,
    tile_h: usize,
    compression: u64,
    offsets: Vec<u64>,
    counts: Vec<u64>,
    scale: [f64; 2],
    /// grid coordinates of the top-left corner of pixel (0, 0)
    tie: [f64; 2],
}

/// Reads IFD 0 (the full-resolution image) of a little- or big-endian classic or BigTIFF.
fn read_ifd(f: &mut File) -> Result<Ifd> {
    let mut head = [0u8; 16];
    f.read_exact(&mut head)?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => bail!("not a TIFF"),
    };
    let u16_ = |b: &[u8]| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) } as u64;
    let u32_ = |b: &[u8]| if le { u32::from_le_bytes(b[..4].try_into().unwrap()) } else { u32::from_be_bytes(b[..4].try_into().unwrap()) } as u64;
    let u64_ = |b: &[u8]| if le { u64::from_le_bytes(b[..8].try_into().unwrap()) } else { u64::from_be_bytes(b[..8].try_into().unwrap()) };
    let f64_ = |b: &[u8]| f64::from_bits(u64_(b));
    let big = match u16_(&head[2..]) {
        42 => false,
        43 => true,
        m => bail!("bad TIFF magic {m}"),
    };
    let ifd_at = if big { u64_(&head[8..]) } else { u32_(&head[4..]) };
    f.seek(SeekFrom::Start(ifd_at))?;
    let mut nb = [0u8; 8];
    f.read_exact(&mut nb[..if big { 8 } else { 2 }])?;
    let n = if big { u64_(&nb) } else { u16_(&nb) } as usize;
    let es = if big { 20 } else { 12 };
    let mut entries = vec![0u8; n * es];
    f.read_exact(&mut entries)?;

    // (tag, type, count, raw value/offset field)
    let mut ifd = Ifd { width: 0, height: 0, tile_w: 0, tile_h: 0, compression: 1, offsets: vec![], counts: vec![], scale: [0.0; 2], tie: [0.0; 2] };
    for e in entries.chunks(es) {
        let tag = u16_(&e[0..]);
        let ty = u16_(&e[2..]);
        let (count, field) = if big { (u64_(&e[4..]) as usize, &e[12..20]) } else { (u32_(&e[4..]) as usize, &e[8..12]) };
        let size = match ty {
            3 => 2,
            4 => 4,
            12 | 16 => 8,
            _ => 1,
        };
        let bytes = if size * count <= field.len() {
            field[..size * count].to_vec()
        } else {
            let at = if big { u64_(field) } else { u32_(field) };
            let pos = f.stream_position()?;
            f.seek(SeekFrom::Start(at))?;
            let mut v = vec![0u8; size * count];
            f.read_exact(&mut v)?;
            f.seek(SeekFrom::Start(pos))?;
            v
        };
        let ints = || -> Vec<u64> {
            bytes
                .chunks(size)
                .map(|c| match ty {
                    3 => u16_(c),
                    4 => u32_(c),
                    16 => u64_(c),
                    _ => c[0] as u64,
                })
                .collect()
        };
        let reals = || -> Vec<f64> { bytes.chunks(8).map(f64_).collect() };
        match tag {
            256 => ifd.width = ints()[0] as usize,
            257 => ifd.height = ints()[0] as usize,
            259 => ifd.compression = ints()[0],
            322 => ifd.tile_w = ints()[0] as usize,
            323 => ifd.tile_h = ints()[0] as usize,
            324 => ifd.offsets = ints(),
            325 => ifd.counts = ints(),
            33550 => {
                let s = reals();
                ifd.scale = [s[0], s[1]];
            }
            33922 => {
                let t = reals();
                // raster (i, j) -> grid (x, y), pixel-is-area (TIFF tags are sorted: the scale is known)
                ifd.tie = [t[3] - t[0] * ifd.scale[0], t[4] + t[1] * ifd.scale[1]];
            }
            _ => {}
        }
    }
    if ifd.tile_w == 0 || ifd.offsets.is_empty() {
        bail!("only tiled TIFFs are supported (a COG is)");
    }
    if ifd.scale[0] <= 0.0 || (ifd.scale[0] - ifd.scale[1]).abs() > 1e-9 {
        bail!("no square-pixel georeference (ModelPixelScale)");
    }
    if ifd.compression != 50001 {
        bail!("compression {} not supported (WebP COGs only)", ifd.compression);
    }
    Ok(ifd)
}

/// Several images as one over an extent: the first that knows a pixel gives it. Images that do not
/// overlap the extent are skipped, but one must.
pub fn load_all(paths: &[PathBuf], origin: [f64; 3], xa: f64, za: f64, xb: f64, zb: f64) -> Result<Ortho> {
    let mut all: Option<Ortho> = None;
    let mut last = None;
    for path in paths {
        let plain = path.extension().is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|k| e.eq_ignore_ascii_case(k)));
        match if plain { photo(path, origin, xa, za, xb, zb) } else { load(path, origin, xa, za, xb, zb) } {
            Ok(one) if paths.len() == 1 => return Ok(one),
            Ok(one) => {
                let o = all.get_or_insert_with(|| {
                    let (w, h) = (((xb - xa) / one.px).ceil() as usize, ((zb - za) / one.px).ceil() as usize);
                    Ortho { x0: xa, z0: za, px: one.px, w, h, rgb: vec![[f32::NAN; 3]; w * h], near: None }
                });
                let (w, px, x0, z0) = (o.w, o.px, o.x0, o.z0);
                o.rgb.par_chunks_mut(w).enumerate().for_each(|(j, row)| {
                    for (i, v) in row.iter_mut().enumerate().filter(|(_, v)| v[0].is_nan()) {
                        let (a, b) = ((x0 + (i as f64 + 0.5) * px - one.x0) / one.px, (z0 + (j as f64 + 0.5) * px - one.z0) / one.px);
                        if a >= 0.0 && b >= 0.0 && (a as usize) < one.w && (b as usize) < one.h {
                            *v = one.rgb[b as usize * one.w + a as usize];
                        }
                    }
                });
            }
            Err(e) => last = Some(e),
        }
    }
    match (all, last) {
        (Some(o), last) => {
            if let Some(e) = last {
                eprintln!("imagery: skipped: {e:#}");
            }
            Ok(o)
        }
        (None, Some(e)) => Err(e),
        (None, None) => bail!("no imagery"),
    }
}

/// A JPEG or PNG with a world file beside it (`x.jgw`, `x.pgw` or `x.wld`), north up.
fn photo(path: &Path, origin: [f64; 3], xa: f64, za: f64, xb: f64, zb: f64) -> Result<Ortho> {
    let world = ["jgw", "pgw", "wld", "jpgw", "pngw"].iter().map(|e| path.with_extension(e)).find(|p| p.exists()).with_context(|| format!("{}: no world file (.jgw, .pgw, .wld) beside it", path.display()))?;
    let n: Vec<f64> = std::fs::read_to_string(&world)?.split_whitespace().map(|t| t.parse().context("world file")).collect::<Result<_>>()?;
    let [px, turn_a, turn_b, py, east, north] = n[..] else { bail!("{}: six numbers expected", world.display()) };
    if px <= 0.0 || (px + py).abs() > 1e-9 || turn_a != 0.0 || turn_b != 0.0 {
        bail!("{}: turned, or not square pixels", world.display());
    }
    // it gives the first pixel's centre
    let (e0, n0) = (east - px / 2.0, north + px / 2.0);
    let (w, h) = image::ImageReader::open(path)?.with_guessed_format()?.into_dimensions()?;
    let clamp = |v: f64, n: u32| v.clamp(0.0, n as f64) as usize;
    let (c0, c1) = (clamp(((origin[0] + xa - e0) / px).floor(), w), clamp(((origin[0] + xb - e0) / px).ceil(), w));
    let (r0, r1) = (clamp(((n0 - (origin[1] - za)) / px).floor(), h), clamp(((n0 - (origin[1] - zb)) / px).ceil(), h));
    if c0 >= c1 || r0 >= r1 {
        bail!("{} does not overlap the extent", path.display());
    }
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    reader.no_limits();
    let img = reader.decode().with_context(|| path.display().to_string())?.into_rgb8();
    let raw = img.as_raw();
    let mut rgb = Vec::with_capacity((c1 - c0) * (r1 - r0));
    for r in r0..r1 {
        let row = &raw[(r * w as usize + c0) * 3..(r * w as usize + c1) * 3];
        rgb.extend(row.chunks_exact(3).map(|s| [s[0] as f32 / 255.0, s[1] as f32 / 255.0, s[2] as f32 / 255.0]));
    }
    eprintln!("imagery: {}x{} px at {px:.3} m from {}", c1 - c0, r1 - r0, path.display());
    Ok(Ortho { x0: e0 + c0 as f64 * px - origin[0], z0: origin[1] - (n0 - r0 as f64 * px), px, w: c1 - c0, h: r1 - r0, rgb, near: None })
}

/// The orthophoto over the local-frame extent [xa, xb] x [za, zb], where local x = E - origin.E
/// and local z = -(N - origin.N). Pixels the image does not cover (or marks transparent) are NaN.
pub fn load(path: &Path, origin: [f64; 3], xa: f64, za: f64, xb: f64, zb: f64) -> Result<Ortho> {
    let mut f = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let ifd = read_ifd(&mut f)?;
    let px = ifd.scale[0];
    let (e0, n0) = (ifd.tie[0], ifd.tie[1]);
    // the requested extent in image pixels (rows run south)
    let c0 = ((origin[0] + xa - e0) / px).floor().max(0.0) as usize;
    let c1 = (((origin[0] + xb - e0) / px).ceil().max(0.0) as usize).min(ifd.width);
    let r0 = ((n0 - (origin[1] - za)) / px).floor().max(0.0) as usize;
    let r1 = (((n0 - (origin[1] - zb)) / px).ceil().max(0.0) as usize).min(ifd.height);
    if c0 >= c1 || r0 >= r1 {
        bail!("{} does not overlap the point cloud", path.display());
    }
    let (w, h) = (c1 - c0, r1 - r0);
    let across = ifd.width.div_ceil(ifd.tile_w);
    let tiles: Vec<(usize, usize)> = (r0 / ifd.tile_h..r1.div_ceil(ifd.tile_h)).flat_map(|tr| (c0 / ifd.tile_w..c1.div_ceil(ifd.tile_w)).map(move |tc| (tr, tc))).collect();

    // read the compressed tiles in file order, decode them in parallel
    let mut raw = Vec::with_capacity(tiles.len());
    for &(tr, tc) in &tiles {
        let k = tr * across + tc;
        let mut b = vec![0u8; ifd.counts[k] as usize];
        f.seek(SeekFrom::Start(ifd.offsets[k]))?;
        f.read_exact(&mut b)?;
        raw.push(b);
    }
    let decoded: Vec<Result<(usize, Vec<u8>)>> = raw
        .par_iter()
        .map(|b| {
            if b.is_empty() {
                return Ok((0, vec![])); // sparse tile: nothing there
            }
            let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(b)).context("webp tile")?;
            let ch = if d.has_alpha() { 4 } else { 3 };
            let (tw, th) = d.dimensions();
            if tw as usize != ifd.tile_w || th as usize != ifd.tile_h {
                bail!("tile is {tw}x{th}, expected {}x{}", ifd.tile_w, ifd.tile_h);
            }
            let mut out = vec![0u8; d.output_buffer_size().context("webp size")?];
            d.read_image(&mut out).context("webp decode")?;
            Ok((ch, out))
        })
        .collect();

    let mut rgb = vec![[f32::NAN; 3]; w * h];
    for (&(tr, tc), t) in tiles.iter().zip(decoded) {
        let (ch, t) = t?;
        if t.is_empty() {
            continue;
        }
        for y in 0..ifd.tile_h {
            let r = tr * ifd.tile_h + y;
            if r < r0 || r >= r1 {
                continue;
            }
            for x in 0..ifd.tile_w {
                let c = tc * ifd.tile_w + x;
                if c < c0 || c >= c1 {
                    continue;
                }
                let s = &t[(y * ifd.tile_w + x) * ch..][..ch];
                if ch == 4 && s[3] == 0 {
                    continue;
                }
                rgb[(r - r0) * w + (c - c0)] = [s[0] as f32 / 255.0, s[1] as f32 / 255.0, s[2] as f32 / 255.0];
            }
        }
    }
    eprintln!("imagery: {} tiles, {w}x{h} px at {px} m from {}", tiles.len(), path.display());
    Ok(Ortho { x0: e0 + c0 as f64 * px - origin[0], z0: origin[1] - (n0 - r0 as f64 * px), px, w, h, rgb, near: None })
}
