# MPT3D — Master Plan Tiles 3D

One format for everything the platform shows in 3D: architect models (glTF/GLB, Draco included),
LiDAR scans (LAS/LAZ), and city context (baked OpenStreetMap sites). It takes the column-oriented
ideas of MapLibre Tile (MLT): typed streams, delta/zigzag varints, dictionary strings, RLE and
presence bitmaps. It extends them to what MLT v2 3D does not cover: textured PBR meshes, point
clouds, mesh LODs, a tile hierarchy with geometric error, and a georeference.

> **It is not byte-compatible with MLT.** MLT v2's 3D support is experimental, untextured, and no
> MapLibre renderer reads it yet. MPT3D is read by this platform's own Rust/WASM decoder.

## Pipeline

```
GLB / glTF ─┐                         ┌─ worker: fetch → Rust/WASM decode → ImageBitmaps
LAS / LAZ  ─┼─ mpt (Rust CLI) ─ .mpt ─┤
site JSON  ─┘    + tileset.json       └─ main thread: zero-copy typed arrays → three.js
```

| Piece | Where |
|---|---|
| Format, codecs, encoder/decoder | `rust/crates/mpt-format` |
| Converter CLI `mpt` | `rust/crates/mpt-convert` |
| WASM export `decode_mpt_tile` | `rust/crates/wasm-bindings` |
| GPU buffer → three.js, feature picking | `src/mpt/gpu.ts` |
| Worker pool, model loader (`useMptModel`) | `src/mpt/loader.ts`, `src/workers/mpt.worker.ts` |
| Streaming LOD layer | `src/scene/TilesetLayer.tsx` |

## Commands

```powershell
npm run mpt:build
npm run models:mpt
npm run mpt -- model public/models/souq.glb -o public/tiles/souq
npm run mpt -- lidar scan1.laz scan2.las -o public/tiles/narjis-lidar --epsg 32638
npm run mpt -- site public/sites/narjis.json -o public/tiles/narjis
npm run mpt -- info public/tiles/narjis/tileset.json
npm run mpt -- buildings scan.laz -o public/tiles/narjis-buildings --epsg 32638
npm run mpt -- reverse-test public/models/souq.glb -o rust/target/reverse-test/souq
npm run lidar:reverse-test
```

- `model … -o x.mpt` writes one full-detail tile, placed like a GLB. `-o dir` writes a tileset with
  simplified LODs (`--lods`, `--lod-min-triangles`).
- `lidar`: point quadtree (`--max-points` per tile), an adaptive terrain quadtree, and the
  reconstructed building models in their own LOD quadtree (`--mesh-cell`, `--terrain-error`,
  `--no-buildings`, `--no-points`). The CRS is read from the file (GeoTIFF keys or WKT1/WKT2,
  including compound CRSs such as NZTM2000 + NZVD2016) or given with `--epsg`. Any Transverse
  Mercator grid (UTM, NZTM 2193, ETRS89/NAD83 UTM) is converted with the Krüger series to n⁴
  (sub-millimetre). The grid convergence is written as the tileset's `crs.rotation`, so the data
  lines up with north on the map. For other CRSs give `--origin LAT,LON`.
- `info` on a `.las`/`.laz`/`.copc.laz` prints version, point format, COPC, density, extent, CRS,
  centre latitude/longitude, convergence and a class histogram.
- `site`: buildings (one pickable feature each, with `height`), roads, greens and water.
- `buildings`: LiDAR -> 3D building models (below). `-o x.glb`, `-o x.mpt`, or `-o dir` for
  `tileset.json` (kind `buildings`, a quadtree, below) + `buildings.glb` + `buildings.json` +
  `report.json` and `diff.png` (accuracy against the classified points themselves). Tuning:
  `--cell`, `--tolerance`, `--min-area` (default 10 m², the LINZ / OSM outline threshold),
  `--step`, `-v` for one line per building.
- `reverse-test`: model -> simulated survey -> reconstruction -> comparison (below).

Showing tilesets: list them on a site preset (`tilesets: [...]` in `src/config/sites.ts`). A tileset
of kind `city` replaces the in-browser OSM geometry. Preview any tileset with
`/?tileset=/tiles/x/tileset.json` (repeatable, `&sse=4` for sharper LOD).

## `.mpt` tile

```
"MPT3" | u16 version (1) | u16 flags (1 = zstd) | u32 body length | body (zstd)
body: varint layer count, then per layer:
  u8 kind (1 mesh, 2 points) | str name | 6 × f64 bounds (min xyz, max xyz) | payload
```

Local frame: metres, x east, y up, z south (three.js; north = −z).

**Mesh payload.** Vertex count, index count, attribute flags (1 normals, 2 UVs, 4 colours,
8 feature ids).

| Stream | Encoding |
|---|---|
| positions | u16 quantized to the layer bounds; per-axis planar delta + zigzag varint |
| normals | octahedral 2 × u8, byte-planar |
| UVs | f32 min/max + u16 quantized, delta |
| colours | sRGB RGBA8, byte-planar |
| feature ids | RLE |
| indices | high-water-mark code: 0 = next new vertex, d ≥ 2 = recent vertex, 1 = escape |
| groups | start, count, material |
| materials | glTF PBR: base colour, metallic, roughness, emissive, alpha mode/cutoff, double-sided, 4 texture slots |
| textures | MIME + wrap + original bytes (PNG, JPEG, WebP, AVIF; KTX2 is stored but not drawn) |
| feature table | columns of str (dictionary), f64, i64 (delta), bool, each with a presence bitmap |

Vertices are welded, ordered for the vertex cache (meshoptimizer), then renumbered in first-use
order, which makes the index stream mostly 0s and small numbers.

**Points payload.** Count and flags (1 class, 2 intensity, 4 RGB). Positions are u16 quantized and
Morton-sorted, then delta-coded. Classes are stored raw, intensity is delta-coded, RGB is byte-planar.

## tileset.json

```json
{ "format": "mpt-tileset", "version": 1, "name": "narjis-lidar", "kind": "lidar",
  "crs": { "origin": {"lat": 24.83, "lon": 46.68, "h": 612},
           "projected": {"epsg": 32638, "origin": [670000, 2747000, 612]}, "rotation": 0 },
  "root": { "bounds": {"min": [...], "max": [...]}, "error": 2.0, "refine": "add",
            "content": "tiles/r.mpt", "children": [ ... ] },
  "stats": { "tiles": 0, "bytes": 0, "triangles": 0, "points": 0, "features": 0, "sourceBytes": 0 } }
```

- `error`: metres of error if this tile is drawn without its children. The renderer refines while
  `error × pixels-per-metre / distance > maxScreenError`.
- `refine`: `add` means children add detail (points, terrain + buildings). `replace` means children
  replace the parent (mesh LODs). The parent stays visible until its children have loaded.
- `crs.rotation`: degrees clockwise from north that the frame's −z axis points to. A site frame is
  rotated to its streets. The renderer places a tileset with one yaw, one offset and one scale
  (`tilesetPlacement`).

## GPU buffer (decoder output)

`decode_mpt_tile(bytes) → [u32 header length][JSON header][8-aligned payloads]`. Each attribute is a
view `{offset, length, type, itemSize}` that becomes a `THREE.BufferAttribute` without copying.

- Positions stay `u16` normalized, and each layer object gets `position = bounds.min` and
  `scale = size`.
- Normals are `i16` normalized, pre-multiplied by the scale, so the normal matrix brings back unit
  normals.

## Results (the 11 builtin models)

| | Draco GLB | MPT3D |
|---|---|---|
| total size | 3.15 MB | 2.27 MB (−28%) |
| decoder | Draco WASM + JS | the platform's own Rust WASM (zstd, no Draco) |
| GPU vertex memory | f32 positions | u16 positions, i16 normals |

## 3D buildings from LiDAR (`mpt buildings`)

`rust/crates/mpt-convert/src/reconstruct.rs` turns a classified point cloud into watertight LOD2
models, one pickable feature per building:

1. **Candidates:** class 6 points 2 m or more above the ground raster (any non-ground,
   non-vegetation class when the cloud has no class 6).
2. **Footprints:** cells with building returns, closed over cells the pulses missed but not over
   cells where the ground was measured (pergola gaps, light wells), opened to drop parts
   narrower than about a metre (compound walls), split into buildings. Holes under 16 m² with
   no ground returns (dark or wet roofing) are filled.
3. **Grid:** per building, aligned to the minimum-area rectangle of its points. Outer grid
   lines are moved to the walls' sub-cell positions (outermost points ± half the spacing), and
   sliver bands that would notch the outline are dropped.
4. **Roof planes:** sequential RANSAC (slope ≤ 70°, least-squares refit), cell labels by
   majority vote, mode filter, small planes merged away.
5. **Joins:** neighbouring planes whose mean gap is within `--step` (0.5 m) meet exactly at
   their intersection: a ridge (lower envelope) or a valley (upper envelope). Otherwise a
   vertical step wall is built.
6. **Mesh:** roof, step walls and outer walls down to the local ground, floor. Every wall is
   zipped through all vertices on its corner lines, so the mesh is closed (no T-junctions). It
   is then simplified with meshopt at 5 cm and flat shaded. Materials: walls, roofs.
7. **Features:** `class`, `height`, `footprint_m2`, `roof_type` (flat, shed, gable, hip,
   complex, mixed), `roof_planes`, `lidar_points`, as MPT3D feature columns and in GLB node
   extras (`_FEATURE_ID_0` + `EXT_mesh_features`).

### Tiling: buildings and terrain

**Buildings** (`src/tiling.rs`): a quadtree split on building centres, so a building is never
cut. Leaves hold at most 64k triangles at full detail. A parent holds only the buildings big
enough to see at its size (√area ≥ size/256), each simplified with meshopt over its welded
surface. The tolerance doubles until the tile fits the budget. Refine is `replace`. The node
error is the largest of the tolerance, the biggest building it leaves out, and twice its
children's error. Every tile has a `building_id` feature column, so a pick at any level names
the same building.

**Terrain** (`lidar.rs`): ground raster (class-2 mean per cell). Cells with no ground return get
a harmonic fill: BFS seed, then Jacobi relaxation, so there are no terraces under buildings. A
smoothing pass that keeps edges (only neighbours within 0.15 m) removes centimetre noise. A node
samples its area every `step` cells (≤ 256² vertices) and is simplified with meshopt, with the
border locked. Its error is *measured*: the largest gap between the full raster and the sampled
surface, plus the tolerance. Leaves are full resolution within `--terrain-error` (0.15 m). Each
tile has a skirt as deep as its error, so neighbours at different levels never show cracks.

### Real data: LINZ Waikato LiDAR 2024 (Port Waikato, NZ)

Input: six COPC LAZ 1.4 tiles (format 6, NZTM2000 + NZVD2016, 286 MB), 37.0M points over
1920 × 1440 m. Machine: Windows laptop, release build.

| | Result |
|---|---|
| `buildings`: read + reconstruct | 5.8 s + 2.7 s (rayon per building, bucketed ground index), peak 1.0 GB |
| Buildings | 675 (min area 10 m²), 222k triangles at full detail; tileset 10 tiles, 2.4 MB (121× smaller than the LAZ) |
| Footprints vs class-6 points (0.5 m) | completeness 0.83 (0.96 with 1 cell tolerance), correctness 1.00 |
| Roof height vs points | MAE 0.07 m, RMSE 0.19 m, 97% within 50 cm |
| Detected, by size | 10–20 m² 28/41, 20–50 m² 91/97, > 50 m² 432/433 |
| Terrain (adaptive quadtree) | 4 levels; ground surface vs 11.2M ground points: RMSE 0.038 m, 99% within 0.15 m |
| `lidar --no-points` (terrain + buildings) | 12 s, 79 tiles, 5.4 MB (53× smaller) |
| `lidar` (all points kept) | 118 s, 462 tiles, 232 MB (zstd 19; `--level 3` for quick runs) |

Per frame in the web viewer, 1920 × 1080, `sse=16`, terrain + buildings layer only (from
`window.__mpt` in dev):

| View | Tiles | Draw calls | Triangles | GPU buffers |
|---|---|---|---|---|
| Whole town, 60° pitch | 6 | 8 | 47k | 1.1 MB |
| 300 m away, 70° pitch | 13 | 17 | 207k | 4.8 MB |
| Same, with the point cloud layer | 47 | 51 | 251k + 1.56M points | 24 MB |

### Realistic look from the LiDAR alone (`lidar`, default; `--plain` turns it off)

The survey has no colour (point format 6), and no imagery is used. The look is built from what
the scanner does measure (`src/appearance.rs`, `src/trees.rs`):

- **Ground: pseudo-orthophoto, 0.5 m/pixel.** At 1064 nm asphalt returns little energy, concrete
  and soil more, grass a lot. The ground-return intensity (normalised by its 2nd–98th percentile)
  picks asphalt → concrete → soil → grass, and low-vegetation, canopy and water returns (class
  fractions over 2.5 m) blend grass, leaf litter and water in. Two corrections keep it honest:
  under canopy the beam reaching the ground is weak, so low intensity there means shade, not
  asphalt; and dense low-vegetation returns mean grass even when dark (wet pasture). Ambient
  occlusion is the sky-view factor of the ground over a surface model of ground, buildings and
  trees (8 directions, 24 m), so the ground darkens beside walls and under trees. Each terrain
  tile carries its own JPEG (≤ 1024², clamp), so finer tiles get sharper ground.
- **Viewer ground detail.** Two octaves of value noise in metres (0.3 m and 1.4 m, ±20%) break up
  the 0.5 m texels close to the camera and fade out where a cell gets smaller than a pixel.
  Texture anisotropy is 16.
- **Buildings.** The roof brightness of each building comes from the mean intensity of its own
  roof returns, and its colour is a roofing colour (painted long-run iron, tile, membrane) of that
  brightness. Pitched roofs get ribbed sheeting running down the slope. Walls are weatherboard
  with a window per 3 m bay and floor; buildings under 25 m² or 2.6 m tall get none. Colours are
  vertex colours on two shared 128² textures, so it still draws as two draw calls per tile.
- **Trees, one model per tree.** Canopy height model at 0.5 m (classes 4 and 5 minus the ground,
  smoothed). Tree tops are local maxima within a radius that grows with height
  (`1 + 0.09·h`, ≤ 4.5 m) and h ≥ 3 m. Crown radius is the mean distance along 8 directions to
  where the canopy falls below 55% of the top or rises towards a neighbour. A narrow, tall crown
  is a conifer (cone); otherwise the crown is a cluster of 4–7 leaf masses (jittered
  icosahedra, radial normals, darker underneath), with a trunk. Trees go in their own quadtree:
  leaves ≤ 2,500 trees at full detail, parents one octahedron for each of the largest crowns.
  Each tree is a feature with `height`, `crown_diameter` and `conifer`.

On the Waikato tiles: 692 buildings, 12,258 trees; `lidar --no-points` with imagery runs in 18–24 s for 86
tiles, 23.3 MB (2.6M triangles across all levels; 12.3× smaller than the LAZ). At 1080p,
`sse=16`, the whole town at 60° draws 10 tiles in 14 draw calls (492k triangles, 12 MB GPU), and
a street view from 160 m draws 12 tiles in 19 draw calls (826k triangles, 22.5 MB GPU).

![Port Waikato overview](images/lidar-realistic-overview.jpg)
![Street view](images/lidar-realistic-street.jpg)

Hue is synthesised. Brightness, layout, every edge, roof shape and tree size are measured.

### True colour from aerial imagery (`lidar --imagery photo.tiff`)

`--imagery` drapes a real orthophoto instead of the pseudo-orthophoto (`src/imagery.rs`):

- **Source:** LINZ open imagery on the public `nz-imagery` S3 bucket. No key is needed. It is
  CC BY 4.0, so credit Toitū Te Whenua LINZ. The six LiDAR tiles all fall in one 1:5000 sheet
  of *Waikato 0.3 m Rural Aerial Photos (2023–2024)*: `waikato/waikato_2023-2024_0.3m/rgb/2193/BC31_5000_0409.tiff`.
  It is 124 MB, and its SHA-256 matches the multihash in its STAC item. The 2021–22 5 cm and
  2025–26 7.5 cm urban sets do not cover this town.
- **Reader:** a cloud-optimised GeoTIFF reader with no GDAL. It handles classic or BigTIFF and
  IFD 0 tiles, uses ModelPixelScale + ModelTiepoint for the georeference, and decodes WebP tiles
  (GDAL code 50001) with `image-webp`. Only the 130 tiles of 512² over the cloud are read and
  decoded, in parallel.
- **Frame:** the photo is in the same grid as the points (EPSG 2193), so local
  `x = E − origin.E` and `z = −(N − origin.N)`. There is no resampling between projections.
  Pixels the photo does not cover, or marks transparent, fall back to the pseudo-orthophoto.
- **Roofs:** each 1 m roof cell takes the photo's mean colour. A building takes the per-channel
  median over its roof-triangle centres, which skips the eave cells a leaning photo smears onto
  the ground. A slight contrast lift counters the haze.
- **Cost:** 6400×4800 px at 0.3 m. The conversion takes 32 s instead of 22 s, and the output is
  26.3 MB (92 tiles) instead of 18.3 MB, because terrain JPEGs hold real texture.

### Buildings sit on the terrain

The wall base used to be one height per building: the median ground around the footprint. On a
slope the walls then floated on the downhill side and sank on the uphill side. Each wall foot now
follows the terrain at its corner (bilinear ground) and is sunk by `FOOTING = 0.4 m`. That
hides the seam where the simplified terrain mesh (0.15 m tolerance) dips against a wall.
`BuildingInfo.base` keeps the median for the height attribute and the facade bays.

### Tileset viewer: city-builder camera

`/?tileset=…` now opens with a city-builder camera (`src/scene/CityControls.tsx`) and hides the
sample compound. That compound's flat desert, sea and plot sit at y = 0 and would cut through
real terrain. Flags are in `src/scene/preview.ts`: `camera=orbit` and `demo=1` restore the old
view, and `credit=` sets the data credit.

| Input | Action |
|---|---|
| Left drag / one finger | Pan the ground (stays on the ground plane) |
| Right or middle drag / three fingers | Rotate and tilt |
| Wheel / pinch | Zoom toward the cursor |
| W A S D, arrows, screen edges | Pan relative to the view, faster when zoomed out |
| Q / E | Turn 45° |
| R / F | Tilt |
| + / − | Zoom |
| Home | Back to the start view |

Fog follows the zoom (near = 1.5·d + 40, far = 4·d + 320 scene units), so the whole town stays
clear from above. The near plane drops to 0.5 m for street-level views.

### Promo video

The video is `docs/video/mpt3d-port-waikato.mp4`: 32 s, 1920×1080, 30 fps, H.264. It is
rendered in the viewer frame by frame, so nothing is dropped. For each frame the camera is placed
on a Catmull-Rom path through 8 keyframes, with distance interpolated in log space so zooms
feel even. The renderer waits until the streamer reports `wanted = 0` and `inFlight = 0`, then
renders and adds the grade, the Arabic titles and the credit on a 2D canvas. The frame is posted
as JPEG to a local receiver that pipes it into `ffmpeg -c:v libx264 -crf 17`.

### Reverse test

`mpt reverse-test model.glb` checks the pipeline on a model whose answer is known:

1. Fly a simulated airborne survey over the model: 0.25 m jittered pulse spacing (16 pts/m²),
   3 cm vertical noise. Points are classified as a production classifier would: vegetation
   materials 3/5, vehicles 1, other surfaces 6, the rest ground 2.
2. Write it as a georeferenced LAZ (UTM 38N around Riyadh by default, `--origin`).
3. Read it back through the normal LiDAR loader and reconstruct.
4. Compare with the original's built geometry from above on a 10 cm grid:
   - The footprint is the surface 2 m or more above the ground, minus parts narrower than 1 m.
   - The report gives footprint IoU, roof height RMSE/MAE/p95, the share within 50 cm, and
     volume error.

Outputs are `scan.laz`, `tileset/`, `buildings.glb`, `buildings.mpt`, `report.json` and
`diff.png`. The PNG has three panels: original heights, reconstructed heights, and agreement
(grey: both, red: missed, blue: extra, amber: off by more than 0.5 m).

Synthetic unit tests (`cargo test -p mpt-convert reconstruct`):

| Case | Checks |
|---|---|
| Flat box | Exact height, ≤ 24 triangles, closed mesh |
| Gable roof | 2 planes |
| Hip roof | 4 planes |
| Rotated 30° gable | Walls follow the building's axis |
| L-shape with a 6 m step | Closed mesh at the step |
| Two separate buildings | 2 features |
| Round trip | GLB and MPT3D read back with the same triangle and feature counts |

Results on the 11 builtin models (0.25 m spacing, 3 cm noise):

| Model | Footprint IoU | Roof MAE | Roof RMSE | Within 50 cm | Volume | Triangles (original → rebuilt) | Buildings |
|---|---|---|---|---|---|---|---|
| heritage-hotel | 0.979 | 0.33 m | 1.06 m | 92.5% | +0.3% | 32,696 → 2,468 | 1 |
| office-tower | 0.982 | 0.98 m | 7.70 m | 96.2% | −1.2% | 7,776 → 1,706 | 1 |
| clinic | 0.982 | 0.14 m | 0.67 m | 94.4% | −0.5% | 7,460 → 986 | 2 |
| townhouses | 0.965 | 0.35 m | 1.21 m | 89.1% | +1.1% | 8,704 → 2,796 | 4 |
| salmani-villas | 0.964 | 0.18 m | 0.75 m | 93.1% | +0.9% | 11,040 → 1,424 | 5 |
| souq | 0.962 | 0.12 m | 0.65 m | 94.1% | −2.7% | 19,812 → 1,778 | 1 |
| compound-gate | 0.956 | 0.64 m | 1.92 m | 83.3% | +4.7% | 6,180 → 878 | 3 |
| najdi-villa | 0.933 | 0.23 m | 0.87 m | 90.4% | −1.9% | 13,272 → 1,408 | 2 |
| sales-pavilion | 0.908 | 0.03 m | 0.22 m | 98.3% | −7.1% | 6,544 → 906 | 1 |
| clubhouse | 0.809 | 0.16 m | 0.68 m | 95.5% | −10.7% | 5,852 → 810 | 3 |
| exhibition-centre | 0.999 | 0.15 m | 0.66 m | 91.8% | +0.4% | 3,004 → 30,840 | 1 |

Each model takes 0.2–1 s. The exhibition centre (76,000 m², 2 million points) takes about 9 s.

How to read the results:
- RMSE is driven by the 10 cm cells along the edges of tall walls, where one side is the roof
  and the other the ground. MAE and "within 50 cm" describe the roof itself.
- Known limits:
  - Curved roofs (the exhibition centre's barrel vault) are approximated by planes.
  - Open structures with members about 1 m wide (the clubhouse pergola) sit at the thin-part
    threshold.
  - Parapets, masts and other details under a metre are not modelled (LOD2).

## Streaming runtime and native maps

Tile selection is shared Rust code (`rust/crates/mpt-runtime`), not per-platform code:

- **LOD:** screen-space error `geometricError * sseFactor / distance`. Refinement stops at
  `maxScreenError` pixels. A `replace` parent stays drawn until all its children are loaded.
- **Culling:** frustum planes from the MVP against each tile's box.
- **Loading:** priority by screen error, bounded concurrency.
- **Memory:** an LRU budget. Off-screen tiles are evicted down to 80% of the budget.
- **Maps:** `mpt_runtime_update_map` takes MapLibre's projection matrix and zoom. It places the
  tileset with a Web Mercator model matrix from `crs.origin` and `crs.rotation`, and returns the
  MVP built in f64 relative to the origin.

The runtime is used in three places:

| Platform | Binding | Renderer |
|---|---|---|
| Web | `MptRuntime` (WASM) | `src/scene/TilesetLayer.tsx` (three.js) |
| Android | `libmpt.so` (C ABI, `rust/crates/mpt-ffi/include/mpt.h`) | `mobile/android/mpt-maplibre` (MapLibre custom layer, Vulkan or GL ES 3) |
| iOS | `MptCore.xcframework` (same C ABI) | `mobile/ios` (`MLNCustomStyleLayer`, Metal) |

See `mobile/README.md` for the build and the status, and `docs/research/state-of-the-art.md`
for the R&D background.

## Limits

- glTF input compressed with `EXT_meshopt_compression` is refused. Re-export without meshopt (Draco is fine).
- glTF textures in external image files next to the `.gltf` are not loaded. Embed them (GLB) instead.
- UVs are 16-bit over each layer's UV range. Very large tiling ranges lose precision.
- Exhibitor uploads in the studio are still GLB (converting them needs the CLI). `.mpt` URLs work anywhere a model URL does.
- Simplification keeps UV seams. A model that can't shed 10% of its triangles without breaking them keeps full detail only.

## Street kit (cars, people, palms, street furniture)

`public/models/street/` holds 11 small GLBs (1.9 MB in total): five Quaternius cars, a man and a woman with a walk clip,
a date palm, a fan palm, a street light and a bench. Sources and licences are in `public/models/street/CREDITS.md`.
All are CC0 except the date palm, which is CC BY 3.0; the UI shows its credit (`STREET_CREDIT`).

`src/scene/streetKit.ts` loads them once and bakes each into one instancing-ready geometry:
- material colours and small texture atlases become vertex colours;
- `aPaint` marks the car body and shirt, so `instanceColor` tints only those;
- `aGlow` marks head, tail and lamp lights, which become emissive;
- walkers are baked to a 16-frame vertex animation texture (positions and normals) played per instance by `aWalk`
  (phase, cycles per second), so a crowd stays one draw call per model;
- palms sway in the vertex shader by height².

`Cars`, `Traffic`, `People` and `Palms` use the kit when it has loaded and fall back to the procedural meshes until then.
Scale: 1 scene unit = 10 m (person 1.65–1.75 m, palm 6–11.5 m, street light 8 m).

## Facades on LiDAR buildings

The main view (`/` with no `tileset` flag) streams `public/tiles/port-waikato/` (`DEFAULT_TILESET` in
`src/scene/preview.ts`); `?demo=1` shows only the sample compound, `?tileset=...&demo=1` both.

`mpt lidar` writes building walls in RGBA vertex colours; the alpha is a facade code
`kind << 6 | style << 4 | floors` (`appearance::facade_code`): kind 0 house, 1 apartment / commercial
(footprint >= 600 m², or >= 2 storeys on >= 250 m²), 2 tower (>= 12 m); style 0..3 is the window family;
floors = round(eave / 3 m), 0 on plain faces (sheds, faces under 2 m). 255 means "no code".
Wall UVs are in 3 m bays: every face is fitted with a whole number of bays starting at a per-face
integer offset, so a window is never cut at a corner; v = height above the base / 3 m. u runs
leftward seen from outside.

`buildTileObject` turns the alpha into an `aBay` attribute and `src/mpt/facade.ts` patches the
"walls" and "roofs" materials: per cell (bay x storey) a module from the baked Poly Haven kit (window
family chosen per column, doors on the ground floor, balconies on apartments, bare wall above the
eave), weatherboard on houses and tinted plaster otherwise, glass with a box-projected room behind it
(interior mapping, Fresnel-weighted), and corrugated-iron relief on pitched roofs. The atlases are
rebuilt with `?bake=facade` in a dev build (see `src/dev/bakeFacade.ts`). Credits: `public/textures/CREDITS.md`.

## Version-delta archives (`mpt pack` / `mpt unpack`)

Old conversions of an area are kept as byte-exact deltas against the current one instead of full copies:

```
mpt pack public/tiles/waikato7 --base public/tiles/port-waikato -o archive/waikato7.mptpack
mpt unpack archive/waikato7.mptpack --base public/tiles/port-waikato -o public/tiles/waikato7
```

Each `.mpt` is already one zstd frame, so ordinary archivers gain nothing. A pack instead stores a file
identical to one in the base as a reference (0 bytes), and a changed tile as its *decompressed* body coded
with zstd 22 using the base tile of the same name (decompressed) as a raw-content dictionary: unchanged
columns, textures and terrain cost almost nothing. The tile is rebuilt by recompressing the body at the
level that reproduced the original frame (found while packing) behind its original header. Every entry is
restored and compared while packing, and checked against an FNV-1a hash on unpack. Source: `rust/crates/mpt-convert/src/pack.rs`.

A pack needs exactly the base it was made from. `waikato5` and `waikato7` (7 Dec 2026) no longer restore: their base
was replaced on 8 Dec 2026 (`mpt unpack` reports that the bytes do not match).

| set | files | original | pack | |
|---|---|---|---|---|
| waikato7 | 82 refs + 10 deltas | 26.31 MB | 0.68 MB | 39x |
| waikato5 (older reconstruction, different building geometry) | 13 refs + 79 deltas | 18.37 MB | 7.29 MB | 2.5x |

## LoD2 buildings as MapLibre Tiles (`mpt tiles`)

Buildings ship as **MLT vector tiles**: each feature holds a footprint plus parametric roof attributes. The renderer builds the roofs and walls at runtime with the shared Rust core (`rust/crates/mpt-lod2`: straight skeleton, roof generator, MLT decode). That core is compiled to WASM for the web and exposed through the C ABI (`mpt-ffi`, `mpt_lod2_*`) for Android and iOS.

```powershell
npm run mpt -- tiles public\gis\site\buildings.geojson -o public\gis\site\mlt --minzoom 13 --maxzoom 16
```

The output is `z/x/y.mlt` plus a TileJSON `metadata.json` with `encoding: "mlt"`.

**How features are placed in tiles:**
- Footprints are kept whole. A building is drawn by the tile that holds its centroid, so a roof is never cut at a tile edge.
- Inside a tile, features are ordered by importance (area × height), then along a Hilbert curve. Any prefix of a tile is therefore spatially coherent and shows the large buildings first.
- Below the max zoom, a tile keeps at most `--max-features` features (2000) and `--max-vertices` vertices (60000).

### Attribute schema (OSM Simple 3D Buildings names)

| attribute | meaning |
|---|---|
| `id` | stable building id, used for labels and validation |
| `height`, `min_height` | eave height and wall base, in m |
| `roof:shape` | `flat`, `skillion`, `gabled`, `hipped`, `half-hipped`, `mansard`, `pyramidal` or `complex` (no simple shape fits: drawn by its `building_parts.geojson` planes, see below; flat without them) |
| `roof:height` | ridge above eave, in m |
| `roof:direction` | ridge azimuth (for skillion, the slope azimuth), in degrees from north |
| `roof:angle` | mean pitch, in degrees |
| `roof:fit_rmse` | roof fit error against the LiDAR points, in m |
| `source` | `lidar`, `linz` or `osm` |

OSM and LINZ footprints that use these names render without changes.

**Building parts.** A roof that no simple shape fits is `complex`. `mpt extract` writes its roof planes to `building_parts.geojson`: one `flat` or `skillion` polygon per plane, with the building's own `id` and a `part` number from 0. `mpt tiles buildings.geojson --parts building_parts.geojson -o mlt` draws those buildings by their parts. `buildings.geojson` keeps one feature per building. On the map, parts take the colour of their own roof shape; a click answers with the whole building.

### Styling: MapLibre expressions

There are five paint properties:
- `roof-color` and `roof-opacity`;
- `wall-color` and `wall-opacity`;
- `height-scale`, which must be constant per feature and may depend on zoom.

The filter is an ordinary MapLibre filter.

Expressions are evaluated per feature into a colour table:
- RGBA8, 256 texels per row; walls are on even rows and roofs on odd rows;
- RGB is premultiplied the way MapLibre stores colours;
- A = alpha × opacity, and A = 0 means the feature is filtered out.

On the web, MapLibre's own style-spec engine evaluates the expressions. On native, the Rust evaluator does; it is checked against 216 MapLibre fixture cases, so a style gives the same bytes on every platform.

The table is re-evaluated only on `setPaintProperty` or `setFilter`, or on a zoom change when an expression uses `["zoom"]`.

```ts
import { createLod2Layer } from './map/lod2/lod2Layer'
const lod2 = createLod2Layer({
  url: '/gis/site/mlt/metadata.json',
  paint: {
    'roof-color': ['match', ['get', 'roof:shape'], 'gabled', '#b5553c', 'hipped', '#a0603f', 'flat', '#9aa3ab', '#8a8a8a'],
    'wall-color': ['interpolate', ['linear'], ['get', 'height'], 3, '#e8e4dc', 25, '#f6d2c4'],
    'roof-opacity': ['interpolate', ['linear'], ['zoom'], 14, 0, 15, 1],
  },
  filter: ['>=', ['get', 'height'], 2.5],
})
map.addLayer(lod2)
lod2.setPaintProperty('wall-color', '#ece6dc')
```

The native equivalents:
- **Kotlin:** `Lod2Layer.load(metadataUrl, paint, filter) { it.addTo(style) }`, then `setPaintProperty` and `setFilter`.
- **Swift:** `MPTLod2Layer`.

On Android, only the OpenGL flavour is supported; the Vulkan renderer is not written yet.

### Streaming

Each layer streams tiles as follows:
- Tiles are requested nearest to the view centre first.
- Builds run in workers. On the web, the first batch of a tile is drawn before the whole tile is built.
- Repeated house types reuse a footprint-shape cache.
- GPU uploads are capped per frame.
- Built tiles live under an LRU memory cap.
- Parent tiles stay drawn until their children are ready.

The layer reports live counters: `stats` on the web, `stats()` on native.

## Ground truth and validation (`mpt bench`, `mpt validate`)

- **`mpt bench -o bench`**
  - Builds a seeded synthetic town and generates the exact truth meshes with `mpt-lod2`. The town has rectangle, L, T and U footprints, every roof shape, pitches from 15° to 45° and trees over roofs.
  - Simulates surveys at every `--spacing` × `--noise`, then reconstructs, fits and scores the buildings.
  - Writes `report.md`, `report.json`, `truth.geojson` and `validation_*.geojson`.
- **`mpt validate buildings.geojson --reference outlines.geojson -o out`**
  - Matches each extracted building to a reference outline (LINZ, OSM) by maximum IoU (Hungarian assignment, IoU ≥ 0.5).
  - Leaves out reference buildings outside the extracted extent.
  - Because imagery outlines include roof overhangs, also reports the IoU with our footprints inset by 0.5 m.
- **`--labels labels.geojson`**
  - Scores against manual labels from the map view's annotation panel, matched by `id`.
  - Only labelled buildings are scored. `not_building` counts as a false positive; `footprint_wrong` scores IoU 0.

**Metrics:**
- **Detection:** completeness, correctness, quality.
- **Footprint:** IoU, PoLiS, Hausdorff, corner count, orientation.
- **Roof:** shape confusion matrix, ridge azimuth (mod 180°), pitch, eave and ridge height errors.

The output is `validation.json` (one row per building), `validation.md`, and `validation_<kind>.geojson` with a `status` for each building (`matched`, `poor`, `missed`, `false_positive`). The map view draws that file as the "LINZ check" layer.

**Port Waikato against LINZ NZ Building Outlines (CC BY 4.0):**

| metric | value |
|---|---|
| reference / tested / matched | 678 / 692 / 528 |
| completeness / correctness / quality | 0.779 / 0.763 / 0.627 |
| IoU median (inset 0.5 m) | 0.780 (0.763) |
| PoLiS / Hausdorff median | 0.576 m / 1.41 m |
| orientation median | 1.8° |

LINZ outlines carry no roof attributes, so roof accuracy on real data comes from the manual labels.
