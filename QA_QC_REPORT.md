# QA / QC report — 2026-12-14

Test data: Waikato 2024 LiDAR (6 COPC LAZ, EPSG:2193) → `waikato-2024-scene`
(495 tiles, 37,046,469 points, 2,790,149 triangles, 682 buildings, 12,258 trees, terrain RMSE 0.038 m, 515.7 s convert).

## Results

| Area | Check | Result |
|---|---|---|
| Rust workspace | `cargo test --workspace` (baseline) | 182 pass, 1 ignored, 0 fail |
| mpt-format | Golden tiles: every `.mpt` in `waikato-scene` (33) and `waikato-2024-scene` (495) decodes; attribute lengths and mesh indices valid (`tests/golden_tiles.rs`, set `MPT_GOLDEN_DIRS`) | PASS (after fix 1) |
| mpt-runtime | Unit tests | 12 pass |
| engineering-terrain | Known answers (`tests/known_answers.rs`): TIN count/area on scrambled grid, plane interpolation (1e-9), volume = 3000 m³, contours of z=x are 10 m lines | 4/4 PASS (after fixes 2–4) |
| engineering-qaqc | Known answers: RMSE/mean/σ, nearest-rank percentiles, magnitude percentiles, SEP pairing | 4/4 PASS (after fix 5) |
| engineering-survey | Known answers: 3-4-5 inverse, cardinal bearings, forward/inverse round trip, rectangle area | 4/4 PASS |
| engineering-features / interop | Existing unit tests | PASS (no known-answer tests yet) |
| wasm-bindings | `npm run wasm:build` | PASS (after fix 6) |
| Web app | `tsc -b --force` | 0 errors (after fix 7; was 12) |
| Web app | `vitest run` | 22 files, 138 tests PASS |
| Web app | Playwright e2e | NOT RUN |
| Clippy | `cargo clippy --workspace` | 1 error (`mpt-convert/src/extract.rs:370` approximate √2, deny lint), ~250 warnings (unused vars/imports, unused deps) |
| Native viewer | Renders Waikato 2024 (points, terrain, trees, buildings) | PASS. Intel UHD, Vulkan, SSE 3, budget 6 M: full view 60 FPS (vsync cap); close view (962 m, 147–201 tiles) 60 FPS with thinning while moving, 36–49 FPS at full density (3.1–3.2 M points + 2.5 M triangles, CPU 0.4 ms/frame, GPU-bound). Was ~10 FPS. Idle: no redraws |

## Defects found and fixed

1. **Tile decode `Truncated` on all older tiles** — engineering trailer byte made mandatory without a version bump. Now optional (`mpt-format/src/decode.rs`), regression test added.
2. **TIN triangulation** (ear-clipping on a point cloud) produced wrong triangles → replaced with `spade` constrained Delaunay (breaklines as constraints).
3. **TIN point location never matched** (`locate_in_envelope` instead of `…_intersecting`), so every interpolation fell back to nearest-vertex. Fixed and given a cached R-tree index.
4. **Contours always empty** (crossing points linked only within 1e-6, ≤2-vertex lines dropped, O(n²)) → rewritten as marching triangles with exact edge chaining.
5. **QA/QC statistics**: percentiles off by one rank and taken on signed errors (a −0.5 m error was invisible to the 95 % figure); SEP paired independently sorted H and V errors. Fixed to nearest-rank on magnitudes and per-point pairing.
6. **WASM build broken** (`getrandom` on wasm32) — `mpt-runtime` pulled in `rendering-engine` only for dead, always-empty `prepare_render_frame`/`load_tile_features` code. Removed.
7. **TypeScript**: stale LoD2 worker type (`levels`), wrong maplibre default import, `GeoJSON` namespace, filter/expression types, 6 unused imports.
8. **Viewer**: empty screen (root tile without content, points never drawn, a resolve pass painting white, camera under ground).

## Functions that returned fake or wrong values (fixed 15 Dec 2026)

The main results have known-answer tests; smaller corrections in each row were checked by reading only. Only the first row
was reachable from the web app or the CLI.

| Area | Was | Now |
|---|---|---|
| TIN elevation outside the surface | height of the nearest vertex, so volumes included ground that was not measured | error; volumes stop at the edge of the surface (see the changed figures below) |
| Alignments | curves turned the wrong way, wrong end points, spirals drawn as straight lines, parabola elevations wrong (7.42 m for 6.50 m; the test asserted the wrong value) | closed forms for curves, clothoid entry and exit spirals, exact stations and offsets |
| Corridors | every section placed at the same wrong spot | sections follow the alignment; superelevation and subassemblies return an error |
| Cross-sections, profiles | left and right swapped; last leg of a bent line ignored | fixed |
| Surface comparison | no change regions, caller's tolerance ignored, areas were fractions, TIN-grid sign reversed | regions with holes, area and volume; areas in m² |
| Grid interpolation | bicubic, IDW and kriging silently ran a bilinear shifted by half a cell | bilinear corrected; the other options removed |
| Site calibration | constant residuals (5 / 8 mm), rotation and scale ignored, CRS replaced by WGS 84 | weighted least squares with measured residuals; true north and projection scale return an error |
| CRS transformation without PROJ, geoid heights without a grid | input returned unchanged, or undulation 0 | error |
| Control network | corrections reported as residuals, chi-square always passed | least squares adjustment with a real test |
| Checkpoint network | nothing could pass; per-source results empty; no covered point counted as a pass | fixed |
| Polygon intersection | always empty | fixed |
| Storm sewer, culverts, ponds | fixed depths (80 % / 90 %), millimetres added to metres, constant structure results, pond volume in wrong units, water quality volume 83 times too large | Manning normal depth, critical depth, grade line, FHWA HDS-5 culvert headwater, pond storage. Circular pipes only |
| Water, sewer, power | head loss used L/s for m³/s; **fire flow always passed**; trace returned the wrong pipes; current missing √3 | fixed; fire flow returns an error |
| Parcels | lots crossed the boundary, setbacks moved outwards and used the smallest value, buildable area 0 | fixed; envelopes for convex parcels only |

A second search on the same day, this time also following compiler warnings about unused values, found
more. None was reachable from the web app or the CLI.

| Area | Was | Now |
|---|---|---|
| **QA validation report** (`ValidationReport`) | vertical and horizontal accuracy computed from **constant errors written in the code**, distribution from a made-up 1 km square, failed RMSE called a conditional pass | computed from the checkpoints; horizontal accuracy is "not measured" unless errors are supplied; failed RMSE fails; its LandXML form is valid against the XSD |
| Horizontal NSSDA | 2.4477 × radial RMSE (41 % too large) | 1.7308 × radial RMSE |
| Mean vertical error in checkpoint networks | mean of absolute errors, so a bias was hidden | signed, surface − checkpoint |
| Areas without checkpoints | always empty | areas beyond the spacing of an even grid; also in `mpt qa` and the Accuracy tab |
| Contours from a grid | always empty | same method as TIN contours; smoothing and minimum length now applied |
| Aspect, hillshade, curvature | aspect counter-clockwise from east; hillshade sine and cosine swapped; profile and plan curvature swapped | known-answer tests |
| GeoPackage | empty geometry, missing tables, counting only | writes and reads vector features through SQLite |
| LandXML, CityGML, IFC readers | counted elements; matched nothing in real CityGML or IFC files | import geometry, see below |
| Terrain models with only a grid | exported as an empty surface | the grid as triangles |

## File import (15 Dec 2026)

`mpt import <file> [-o features.json]` reads LandXML, CityGML and IFC (STEP), in metres, and lists
what it could not read. The **Import** tab of the Engineering panel uses the same reader and draws the file
in the 3D scene: in place when its CRS is the tileset's (or it names none and its coordinates fall on the
tileset), otherwise at the area centre, with a notice. Features without height are drawn at ground level.
Checked on public sample files:

| Files | Compared with | Result |
|---|---|---|
| LandXML: 10 files (Autodesk, Bentley, GeoMath, TopoCAD, from landxml.org) | areas and lengths stated in the files | 5 surfaces: relative difference under 1e-12; 103 parcels: under 1e-6 m²; alignments: within 0.05 mm, one of them 110 km with 126 spirals, each ending within 1 cm of its stated end |
| IFC 2x3, 4, 4.3: 14 files (buildingSMART) | ifcopenshell 0.9 | 13 files, 406 products: same products, extents within 2e-9 m, areas within 1e-7. In the 14th, ifcopenshell left the millimetres unconverted; ours agrees after conversion |
| CityGML 2.0: 6 files (OGC) | known dimensions of the example house | 10 × 10 m plan; 200 m³ |

Not read: LandXML roadways, cross-sections, survey observations and non-circular pipes (station
equations are ignored); CityGML library objects and geographic coordinates; IFC boolean results, sweeps and curved faces.
CityGML building interiors. Openings are not cut out of IFC walls. Each is named in the warnings. One LandXML sample has 12 faces
that use a point it does not define; they are left out and reported.

Web check, Port Waikato, 16 Dec 2026: an exported LandXML surface came back in its place with the same
area (38,953 m²); an IFC bridge, a CityGML house and two LandXML designs were read in 0.4-4.7 s. All 30 sample
files also pass through the WASM reader, each in at most 1.1 s. Found on the way: names in files that are not UTF-8 were garbled, and
skipped CityGML interiors were not reported; both fixed. In a headless browser with software rendering, the second
file was not finished within 2 minutes; with the graphics card it was.

## Cut and fill, and export formats (16 Dec 2026)

**Cut and fill** (`mpt earthwork`, or the Import tab once a design is placed by its coordinates): every pair of
overlapping ground and design triangles is clipped and integrated exactly; no grid. Solids, and designs that
are not on the tileset, are refused. Swell and shrinkage are not included.

| Check | Result |
|---|---|
| Flat pad, platform on a slope, pyramid, partly outside the ground | exact (unit tests) |
| 120 × 80 m platform on Waikato 2024 | cut 17,326.7 m³, fill 65,232.6 m³; SciPy on a 0.1 m grid of the same points: 17,326.8 and 65,232.6 |
| The same platform in the web app (Port Waikato terrain mesh, coarser) | 17,320.9 and 65,219.0 m³ |

The browser test found that a 5 m margin of ground around the design is too small where ground points are far
apart: 5.6 % of a design was left out. The margin now widens up to 100 m until the design is covered, and the
covered share is always reported.

**Export**: one scene model and one table of formats (`engineering-interop/src/export`) behind `mpt export`
and the new Export tab. Sources: the ground of an area, an imported file (converted in its own coordinates),
and the cut/fill map (GeoTIFF, ASCII). Every export lists what the format left out.

| Format | Checked with | Result |
|---|---|---|
| DXF (R12) | ezdxf audit, GDAL 3.13 | no errors or repairs; 17,595 triangles; area as LandXML. GDAL warns "non closed ring" for triangles, also for a file made by ezdxf |
| GLB, OBJ, STL | trimesh | same triangles; area within 1e-6 |
| GeoTIFF, Esri ASCII | GDAL 3.13, rasterio | EPSG:2193, 39,965 cells within 3 mm of the surface |
| GeoJSON, CSV | GDAL 3.13 | feature counts, extents and (GeoJSON) CRS right |
| LandXML, CityGML, IFC | same writers as before (XSD, ifcopenshell) | one terrain surface only |

Not opened in AutoCAD, Civil 3D or Revit. No DWG: it is a closed format; CAD programs open the DXF.
GeoJSON keeps the projected CRS, which web maps may not accept. GeoPackage is not among them, as it needs SQLite.

Removed because nothing used them and they had no real method behind them: `design_outlet`,
renderer `add_renderable`, `transform_coord`.

**Changed figures.** The same 200 m square, before and after: Waikato 2024 ground points
250,331 → 250,325 m³; Port Waikato terrain mesh 249,685 → 247,352 m³ (its mesh covers 38,953 of
40,000 m²; the rest used to be extrapolated).

## Scan to BIM (16 Dec 2026)

`mpt bim` and the panel's BIM tab take the buildings that `mpt lidar` modelled, measure them against the scan's
building points, and export them as IFC4 (building, storey, walls, roof, floor, quantities), CityGML 2.0 and
CityJSON 2.0 (LoD2 solids), GLB, OBJ, STL and DXF.

**Defects found and fixed**

- Only 107 of 682 models were closed solids. Flat triangles were dropped, and corners that moved to one place stayed
  separate. The mesh is now closed by construction, slivers are removed without opening it, and all are closed.
- A part cut off from a building by a thin link was thrown away; it is now a building of its own (682 -> 692).
- Ridges, hips and valleys followed the raster; their corners now lie on the line where the planes meet.
- Tile metadata claimed an accuracy of 1 % of the size and "EngineeringValidated". It now holds the measured
  scatter of the roof planes, and "pending validation" at most.

| Waikato 2024, whole scan | Before | After |
|---|---|---|
| Buildings, closed | 682, 107 | 692, 692 |
| Volume of the closed ones | 21,388 m³ | 239,399 m³ |
| Building points compared | 1,598,478 | 1,609,299 |
| Distance to the model: median / RMSE / 95 % | 0.026 / 0.196 / 0.524 m | 0.025 / 0.196 / 0.523 m |
| Within 10 cm | 78.2 % | 78.2 % |
| Points over 1 m from any model | 3.7 % | 3.0 % |
| Faces under 0.05 m² left out of the IFC | 4,795 | 860 |

So the models are now sound solids; their distance to the scan was good already and has not changed. This is a comparison
with the scan itself, not with survey points.

**Checked with other programs**

| Format | Result |
|---|---|
| IFC4 (ifcopenshell) | 0 schema errors; all 30,914 elements have geometry. In 317 of them (1 %) the volume differs by over 1 % from area x thickness, worst 24 %; 199 are not watertight |
| CityGML 2.0 | valid against the official XSD (a file broken on purpose was rejected); 692 closed solids, same volume |
| CityJSON 2.0 | 692 closed solids, same volume (own script; no schema validator) |
| GLB, OBJ, STL (trimesh) | same triangles and area in all three |
| DXF (ezdxf) | audit: 0 errors |

**Limits**

- Thickness is assumed (default 0.2 m). No storeys, rooms, doors or windows: an airborne scan does not show them.
- Some outline corners cannot follow the straightened outline without folding the mesh and stay up to 1.2 m off it:
  see the third round below for the count.
- Scenes converted before today keep the old models until `mpt lidar` runs again (`waikato-2024-scene`). The new
  conversion is in `waikato-2024-scene-v2`.
- Not opened in Revit, ArchiCAD or Civil 3D.

**Second round: steps and outlines**

Planes were joined by their mean gap, so a step that closes at one end was smeared into teeth. Where the planes do not
meet, the step now stays a step on a straightened line. Outline corners that would fold the mesh move back only as far
as needed, not all the way to the raster.

| Same scan | First round | Second round |
|---|---|---|
| Closed | 692 of 692 | 692 of 692 |
| Points within 10 cm | 78.2 % | 80.8 % |
| Median / RMSE / 95 % | 0.025 / 0.196 / 0.523 m | 0.024 / 0.193 / 0.524 m |
| Over 1 m from any model | 3.0 % | 3.1 % |
| Roof faces / wall faces | 12,315 / 18,767 | 7,975 / 20,011 |
| IFC | 44.8 MB | 39.6 MB, 0 schema errors |
| IFC elements over 1 % off area x thickness | 317 | 184 |
| Faces under 0.05 m² left out | 860 | 976 |

A known-answer test covers it: two planes that meet at one end and stand 0.9 m apart at the other give 0.039 m RMSE
(0.079 m with the old code, which fails the test). CityGML, CityJSON and DXF were checked again without errors. The
default site, its GIS layers and `waikato-2024-scene-v2` hold this version. Rust: 268 passed, 0 failed, 1 ignored;
clippy without errors; web 153 passed; the engineering browser test passed.

**Third round: outlines and complex roofs**

- The model's cells now follow the straightened outline before its corners are placed, so fewer corners would fold.
- A courtyard that ends up on or across a straightened wall is no longer written as a hole. That was the fault in building 6.
- Roofs that no simple shape fits are drawn by their planes (`building_parts.geojson`, `mpt tiles --parts`), on the map and
  in the 3D LoD2 view. Planes under 0.5 m above the ground (a courtyard) are left out. A click still answers with the whole
  building, and the map counter counts buildings, not parts.

| Same scan | Second round | Third round |
|---|---|---|
| Closed | 692 of 692 | 692 of 692 |
| Model corners over 0.5 m / 0.2 m off the GIS outline | 570 / 1,396 of 11,803 | 181 / 493 of 8,488 |
| Farthest corner | 3.10 m | 1.73 m |
| Invalid GIS outlines | 1 | 0 |
| Points within 10 cm; median / RMSE | 80.8 %; 0.024 / 0.193 m | 80.7 %; 0.024 / 0.195 m |
| Fit of the complex roofs to the scan, median / worst | 0.68 / 1.65 m (one shape) | 0.46 / 1.03 m (95 roofs, 1,946 parts) |
| LINZ: matched, completeness, correctness | 528, 0.779, 0.763 | 525, 0.774, 0.759 |
| IFC | 39.6 MB, 184 elements over 1 % off | 33.5 MB, 181 over 1 % off, 151 not watertight, 0 schema errors |

The corner count here measures the finished model against the GIS outline; the "123" reported earlier counted corners
inside the converter, so the two do not compare. Agreement with LINZ is slightly lower (3 fewer matches).
Parts take the colour of their own shape (flat or skillion) on the map. CityGML, CityJSON and DXF: no errors.

Tests, 16 Dec 2026: Rust 270 passed, 0 failed, 1 ignored; clippy without errors; web 155 passed. Playwright, full run:
15 of 16. The Arabic test failed there at the switch back to English (and failed in an earlier, interrupted run); alone it
passed 5 of 5. Cause not found.

**Default site rebuilt** (`public/tiles/port-waikato`, `public/gis/port-waikato`)

- Same scan, imagery and settings as before: 692 closed buildings, 23.3 MB. The previous version is in
  `archive/port-waikato-2026-12-08` (compared byte for byte before the replacement).
- Building numbers changed, so the GIS layers, vector tiles and LINZ check were made again. 3D and GIS numbers agree for
  all 692. The one manual label was matched by shape and keeps its number. Roads, trees, water, bridges and ground
  height are byte-identical.
- Against LINZ outlines: 528 of 678 matched (520 before), completeness 0.779 (0.767), correctness 0.763 (0.762),
  median IoU 0.780 (0.780).
- Found: `archive/waikato5.mptpack` and `waikato7.mptpack` do not restore. They failed with the previous site too.

**Test runs:** Rust workspace 267 passed, 0 failed, 1 ignored; clippy without errors; web 153 tests passed; the browser
test of the engineering panel, with the BIM tab, passed (5.4 min). After the
default site was rebuilt, all Playwright tests ran (49.8 min): 13 of 16 passed. The other three passed when their two
files ran alone: two had run out of time on software rendering, and in the kiosk test the attract screen had probably started
by itself during a load of over 60 s (not reproduced; the test now switches it off first).

## Known gaps

- Not implemented, returns an error: grid convergence and point scale factor on grids other than Transverse Mercator, carrier-phase GNSS
  processing, fire flow and pressure networks, non-circular drains, grid cross-sections,
  vertical circular curves, SCS time of concentration.
- Storm sewer: peak flows are added without travel time, and structure losses are left out.
- GeoPackage: checked with SQLite and our own reader, not with GDAL or QGIS; no raster tiles.
- The "ASPRS class 1-9" labels in `engineering-qaqc` are this code's own steps, not classes of the ASPRS standard.
- `rendering-engine`: PBR, shadow and post-process paths are never created.
- `engineering-features`: only parcel analysis, building envelope and the rational method reach the web app (Site tab); corridors, utilities, ponds and storm sewers do not.
- Rational method, trapezoidal channel and full pipe flow reproduce examples 4.3, 6.1 and 9.1 of FHWA HEC-22
  (4th edition, 2024) within 1 %. The other hydraulic and survey results were checked only against formulas and hand
  calculations. No licensed engineer has reviewed any of them.

## Phase 3, step 1: terrain + QA/QC in the platform (done)

One Rust implementation (`rust/crates/wasm-bindings/src/engineering.rs`) behind three front-ends:

| Front-end | Entry | Notes |
|---|---|---|
| Web app | Toolbar → **Engineering** (`src/ui/EngineeringPanel.tsx`), runs in `src/workers/engineering.worker.ts` | EN/AR; area, contours, datum; checkpoint CSV → RMSEz / NSSDA report |
| CLI | `mpt qa <tileset.json> --area cx,cz,size [--checkpoints cps.csv] [--tolerance 0.1] [-o report.json]` | exit 1 when RMSEz > tolerance (CI-friendly) |
| Library | `master_plan_wasm::engineering::{terrain_report, checkpoint_report}` | JSON in/out, also `terrain_report_json` / `checkpoint_report_json` in WASM |

Ground source: ASPRS class-2 points of the finest tiles over the area (lowest point per grid cell, ≤150k);
tilesets without a point cloud (web/mobile profiles) use their `terrain` mesh vertices.

Verified (same 200 m square at the tileset origin):

| Source | Volume above lowest point |
|---|---|
| Waikato 2024 ground points, CLI (89,862 pts) | 250,325 m³ |
| Waikato 2024 ground points, web test (36,117 pts) | 250,181 m³ |
| Port Waikato terrain mesh, CLI | 247,352 m³ |
| Port Waikato terrain mesh, **browser panel** | 247,353 m³ |

Checkpoints off the surface are excluded and reported.
Tests: Rust 198 pass / 0 fail; web 23 files, 143 tests pass; `tsc -b` clean.

## Phase 3, step 2: 3D overlay, export, survey (done)

**Defects fixed**
- Traverse: horizontal and vertical components of the slope distance were swapped; the back-bearing
  lacked 180°; the first angle was ignored; `adjustments` was always empty; Crandall and least squares
  silently ran the compass rule (they now return an error). Its only test asserted nothing.
- LandXML: invented `<TIN>` element, ids from 0, easting before northing, invalid unit names.
- CityGML relief: elements that do not exist in the schema, duplicate ids.
- IFC: printed to stdout, ignored its output, wrote literal `{:X}` as GUIDs.
- Checkpoint files: a malformed line was dropped silently; it is now an error naming the line.

**Checked**

| What | Result |
|---|---|
| `mpt export` IFC, Waikato 2024, 200 m square | opens in ifcopenshell, 0 schema issues, 7,262 vertices / 14,491 faces |
| LandXML 1.2 (with and without contours), CityGML 2.0, same area | **valid against the official XSD schemas** (lxml, 0 errors; files broken on purpose were rejected). Local stand-ins replaced three helper schemas on other sites (xlink, xAL, xml:lang), which the exports do not use |
| Same checkpoints, local and `--projected` | identical report |
| Browser panel (Port Waikato) | contours and area drawn on the terrain; picking; three exports; projected checkpoints; traverse |
| Traverse known answers | exact loop, 0.3 m distance error, 20" angle error, 80° zenith |

**Open**
- Not opened in Civil 3D, Revit or another commercial reader.
- CI now tests the whole Rust workspace; the workflow has not run on GitHub yet.

**Closed since**
- `mpt traverse` added; same numbers as the browser panel.
- The old LandXML, CityGML and IFC writers refuse anything but one terrain surface, and write no file then.
  They used to write invalid buildings and alignments, or drop features silently.

**Test runs, 16 Dec 2026**
- Rust workspace: 259 passed, 0 failed, 1 ignored; clippy without errors; WASM build passes.
- Web: 23 files, 152 tests passed; `tsc -b` clean.
- Playwright (software WebGL): 15 of 16 passed in one run (37.7 min), with a new test for import, cut and fill, and export.
  The studio test hit its 4-minute limit with no failed check; alone it passed in 5.9 min, and its limit is now 9 min.

| Playwright failure | Cause | Action |
|---|---|---|
| All tests | `/` opens the LiDAR scene, not the demo | helper opens `/?demo=1` |
| Move tool | the demo's clubhouse now occupies the drop point; the app refuses correctly | test clears the plot |
| Building outline | the attract screen closes the explorer after 60 s idle, as designed | test moves the mouse |
| Demo path | QR code was lazy-loaded and appeared after 30-60 s on slow rendering | **app fix**: loaded with the sheet; longer time limit. Also flaky when the camera was still moving or the attract screen started: the shared helper now waits for the camera and keeps the app awake |
| Studio | plan tracer is lazy-loaded, 20 s was too short | longer time limit |
| Draw-call budget | 311-315 calls per frame, limit was 120: the 11 built-in models (hotel, souq, villas...) have 15-26 materials each | limit raised to 340 (owner's decision) and longer time limit; rendering cost is unchanged, a texture atlas would lower it |

## Street-level scan (mobile mapping), 16 Dec 2026

Data: Kappazunder test data set 2020, City of Vienna, CC BY 4.0. 108.5 million coloured points without classes along
737 m of vehicle path, EPSG:31256. Details and links: `data-test-mobile-mapping/vienna-2020/SOURCE.md`.

| Found with this data | Before | Now |
|---|---|---|
| Datum shift of older national grids ignored (Austria MGI, Germany DHDN, Great Britain OSGB36) | scene 102 m off on the map | 0.001 m from PROJ; a file whose datum is not known gives a warning |
| No ground class in the file | lowest point per cell taken as ground; 0 ground points for QA | ground found from the shape (44 % of the points) |
| Roof models from a street scan | 15 invented buildings in the first file | a street scan is recognised and gets none, with a message |
| Terrain where nothing was measured | filled over the whole rectangle | only on measured ground and gaps up to 3 m (under cars) |
| Kerbs and road markings | 1 m grid, guessed colours | 0.25 m grid, colours of the points |
| Dark points in files with 16-bit colours | values under 256 came out bright | correct |
| Detail of the points on screen | one point per 16 pixels | one per 4 pixels |

| Accuracy of the converted ground, `mpt qa`, 246 points on the road | RMSEz | mean | NSSDA 95 % |
|---|---|---|---|
| Vehicle path less its constant height over the road (1.942 m, taken from this scan) | 0.010 m | 0.000 m | 0.020 m |
| City terrain model (independent, 1 m grid) | 0.038 m | -0.024 m | 0.074 m |

Ground against the city model away from the road: 1.1 % of the dense cells (over 1,000 points per m²) differ by more than
0.25 m, but 15-18 % of the thin ones (under 64 points per m²), at the edge of the scanner's range.

Conversion: 116 s, 737 MB (source 598 MB). An earlier version of the same conversion peaked at 3.3 GB of memory. Web viewer on Intel UHD, 808 x 842
pixels: 2.26 million points in 23-37 ms per frame. The aerial scan still gives 692 buildings with the same geometry.

The road layer of `mpt extract` was run on this scan (24,531 m²) but not checked. Other scanners and cities were not tried.

## Facades, poles and closed buildings from the street scan, 16 Dec 2026

`mpt lidar` and `mpt extract` now find facades with openings, poles and trees in a street scan. With
`--city outlines.geojson` the facades are joined with a city model into closed buildings
(`rust/crates/mpt-convert/src/city.rs`): outline edges within 0.6 m of a facade are moved onto it, heights come from the city.

| Street scan alone | Result |
|---|---|
| Found | 304 facades and walls (2,225 m), 719 openings, 84 poles, 38 trees |
| On a wall of the city's building model (independent, within 1 m) | 87 % of the length; median distance 0.073 m, RMSE 0.19 m |
| Trees of the city's register within 12 m of the car | 9 of 10 found, median distance 0.08 m; trunks 5 cm too thin (median) |
| Poles, 24 drawn and checked by eye (earlier run) | 17-18 right |

| Joined with the city model | Result |
|---|---|
| Closed buildings | 69 of 69 watertight; they take 171 of the 304 facades and walls |
| Walls that were measured | 140 of 2,015; property set `MPB_Source` says it for every wall |
| Kept the city's outline (moving it did not give a valid solid) | 9 |
| Points near the model | median 0.028 m, RMSE 0.136 m, 95 % within 0.312 m |
| Scan higher than the city's height by over 1.5 m / lower | 2 / 10. Lower mostly means hidden in the scan. Not checked one by one |
| IFC4, ifcopenshell | 0 messages; all 2,148 walls, 673 windows, 17 doors, 84 columns build; same result on a second run |

Fixed on the way: foliage taken for facades (49 fewer), results that differed slightly between runs, net wall area of closed
buildings that did not subtract windows.

Limits: the city model was used to make the buildings, so it no longer checks them. Roofs are flat, also where the real one
is pitched. Wall thickness is assumed. No storeys or rooms. Windows were only compared with the scan by eye; some are missed.
5 openings cross a wall's edge and are left out. One wall has an outline that touches itself; its solid is 5 % smaller than its area
says. Not opened in Revit or Civil 3D. GLB, DXF and CityJSON leave out the windows of closed buildings. Playwright was not run again.

Rust: 282 passed, 0 failed, 1 ignored. Web: 155 passed. The aerial scan's IFC is unchanged (692 buildings).

## Roof shapes and colours for the closed buildings, 17 Dec 2026

`mpt lidar --city ... --roofs <CityGML> --imagery <photo>` divides each building part along the edges of the city's roof model
and gives every piece its roof plane (`mpt-convert/src/roofs.rs`); walls stay on the scanned facades. Each roof plane takes the
median colour of the orthophoto under it, also in IFC. This replaces the level roofs of the section above.

| Check (Vienna, 69 buildings) | Level roofs before | Now |
|---|---|---|
| Watertight | 69 | 69 |
| Roof height against the city's 50 cm surface model, median of absolute differences | 1.18 m (61 buildings) | 0.28 m (63 buildings) |
| Roof cells within 0.5 m of it | 33 % | 67 % |
| Volume | 438,879 m3 | 484,387 m3 |
| Scan points to model: median / RMSE / 95 % | 0.028 / 0.136 / 0.312 m | 0.030 / 0.129 / 0.298 m |
| Buildings scanned over 1.5 m higher than modelled | 2 | 0 |

- 68 buildings have roof shapes, over 94 % of a footprint on average; one has none and stays level.
- Buildings where the surface model is over 3 m lower (6 now, 8 before) are left out of that comparison: most look newer than it,
  one has no roof shape. The surface model is older than the scan, and the roof model may come from related city data.
- IFC4: 0 validation messages, 0 duplicate ids, 2,658 walls and 668 windows all build. Profiles that cross themselves are now
  straightened or written as triangles; this also fixed the wall noted above. Two floor outlines still touch themselves.
- Rust 286 passed, 0 failed, 1 ignored; vitest and `tsc` pass; clippy 0 errors. Seen in the web app. Playwright not run.

Limits: the roof model is generalised (no small dormers or chimneys everywhere). Colours include the photo's shadows. The photo is
from 2024, the scan from 2020. 142 of 2,522 walls are measured. Not opened in Revit or Civil 3D.

## Car photos on the facades, 17 Dec 2026

`mpt lidar ... --photos <DIR>` lays the car's oriented photos on the walls at 3 cm a texel (`mpt-convert/src/photos.rs`). Each 48 cm
block takes the photo that sees it best with a free line of sight; photos far from the median of the others are avoided (cars, trees).

- Vienna: 1,210 photos, laid on 465 of 2,577 wall panels and 63 of 136 facades that stand alone; 90 % of their area is seen, the rest
  is filled from beside it. A wall that is only in the city model gets photos only where the scan has points on it.
- Photo against the scan's window edges (110 photos): mean -1 / +1 cm, median distance 7.6 cm, 90 % within 15.3 cm. The openings
  themselves were found on a 10 cm raster.
- The photos are textures in the web tiles only. IFC gets one median colour per wall (237 wall styles); GLB does not use the photos.
- IFC4: 0 validation messages, 2,658 walls, 668 windows, 17 doors build. 69 of 69 buildings closed; scan to model unchanged
  (median 0.030, RMSE 0.129 m).
- Rust 287 passed, 0 failed, 1 ignored; vitest and `tsc` pass; clippy 0 errors. Playwright and FPS not run.

## Photo-real facades with relief, 17 Dec 2026

Replaces the flat photo walls of the section above. As in COLMAP, photos are laid on a dense surface, but the photo poses are known and
the depth comes from the laser (`mpt-convert/src/relief.rs`); stereo from the photos alone had only 35 % of its texels within 5 cm.
Texels are 2 cm. Every texel takes only photos that see it past the facade's own relief.

- Two photos of a facade against each other (2 facades, prototype): median 2.3 -> 0.6 cm and 1.4 -> 0.6 cm on the relief.
- Vienna: 355 of 2,577 walls (bays and coplanar pieces are now joined, so fewer and larger) and 63 of 136 facades that stand alone;
  88 % of their area is seen, the rest is filled from beside it. 1.59 million relief triangles; scan points to the relief: median
  0.8 cm, 87 % within 5 cm, 90 % within 7.4 cm. This is a fit to the same scan, not an independent check.
- Roofs carry the 15 cm true orthophoto. Walls no photo shows (courtyards, backs) stay plain.
- GLB now has the relief and pictures (60 MB). IFC and the other formats keep the closed solids: 69 of 69 closed, scan to model
  unchanged (median 0.030, RMSE 0.129 m).
- Tile loading: near tiles are ordered by the error of the tile they replace, so sharp pictures no longer wait behind points.
- Rust 291 passed, 0 failed, 1 ignored; vitest 155 passed; `tsc` passes; clippy 0 errors. Seen in the web app. Playwright and FPS
  not run; the GLB was not opened in another viewer.

Limits: foliage and parked cars leave smears on some lower walls; the ground is still a coarse aerial photo.

## The street's ground from the car's photos, 17-18 Dec 2026

`--photos` now also lays the photos on the scanned ground at 2 cm (`photos::ground`), with the same choice of photo per block as on
the walls, on the ground's own heights. The car's own bonnet and the publisher's masks are found from what stays still in every
photo of a camera and left out. Blocks within 0.8 m of a parked car are not taken from the photos;
unseen ground near seen ground gets its spread colour plus the grain of the plainest seen block nearby. The aerial photo elsewhere is
brought to the photos' light. Street terrain tiles are 32 m, so the finest pictures are 1,600 px; the error of a parent counts 10
screen pixels per texel, so the sharp tile loads where it is seen.

- Vienna: photos show 50 % of 20,791 m² of scanned ground; 33 % more is made up beside it. Only parked cars are left out: cells
  with points 0.25-2.2 m up and almost no scanned ground under them (a car that drove by did not hide the ground). Before: all
  standing points, 43 % + 39 % with grey smears in the lanes; none, 69 % + 17 % with dark car stains.
- Test: a white line lands in place, the green bonnet is not laid, the ground under a car takes the paving's colour.
- Limits: the shadow of a car or tree on the day stays; moving traffic can leave a smear; under-car fill is invented, not measured.

## Checks, 18 Dec 2026

- Rust 292 passed, 0 failed, 1 ignored; clippy 0 errors; vitest 156 passed (24 files); `tsc` passes. Playwright not run.
- The selected building's panel shows its lists (measured walls, openings found, walls with photos) as counts, not as JSON text.
- Render time on the Vienna street scene (Intel UHD, 1280 x 960, 141 draw calls, 460 k triangles, timed with `gl.finish`):
  median 2.0 ms, 90 % within 3.0 ms per frame. The browser window was hidden, so this is the cost of a frame, not a measured frame
  rate; both views drew the same tiles, so the camera move may not have taken effect. Measure FPS with the window in view.

## Grid convergence and point scale factor, 18 Dec 2026

- `engineering_spatial::TmGrid` (Krueger series to n^4, after Karney 2011) for UTM, NZTM 2000 and MGI Austria GK
  (31254-31256), or any Transverse Mercator `CrsType`. Site calibration now does true north and projection scale with it.
  The web app has `grid_factors_json` in WASM.
- Checked against the grid itself, without the series: steps of 1e-5 degree north and east agree with the scale within
  2e-7 and with the convergence within 2e-6 degree, on five points in both hemispheres; one degree of meridian is
  110,574.389 m on WGS84; forward and back agree within 1e-10 degree. Not compared with PROJ or a published table.

## Site tab: parcel and runoff in the web app, 19 Dec 2026

- `engineering-features` is now connected: Engineering panel -> **Site** (`site_report_json` in WASM, run in the
  engineering worker). The selected area is the parcel, its south side on the street. Gives area, frontage and depth,
  the building envelope inside front, rear and side setbacks, shape index, Kirpich time of concentration over the
  parcel's diagonal, and peak runoff Q = C I A / 360. The slope comes from the terrain report when there is one.
- Checked in the browser on the 200 m demo area with 6/6/3 m setbacks, C 0.7 and 100 mm/h: 36,472 m² buildable
  (194 x 188), 6.8 min, 777.8 L/s, the same as by hand. Rust and web tests cover a 30 x 40 m lot.

## Parcel drawing, building envelope and building edits, 19 Dec 2026

- Site tab: **Draw parcel** adds corners where the terrain is clicked (remove the last one, clear); the street side is
  chosen by number. The parcel is drawn in blue, the building envelope in green with a translucent prism up to the
  height allowed, and the panel adds the envelope volume. Concave parcels are refused by the envelope code with a
  message. Checked on Port Waikato with four clicked corners: 27,764 m² parcel, 24,881 m² buildable, 298,570 m³.
- Selected scanned building (3D model): **Edit building** moves it east and north, turns it and changes its height,
  in every tile and level of detail that holds it, about the centre of its footprint at its base. Tile positions are
  quantized to 16 bits within the tile's box, so an edited mesh is decoded to floats once. Undo puts the vertices back
  exactly (difference 0 checked in the browser); edits can be saved as JSON with their pivots.
  Checked on Vienna building 5730404: 160 % height, 20° turn, 4 m east.
- Since then (same day): edits are kept per tileset in the browser (localStorage) and restored after a reload; they
  reach the building exports (IFC, CityGML, CityJSON, DXF, GLB, OBJ, STL), where Rust moves the solids, their openings
  and measured walls and adds an `edited` attribute; they move LoD2 meshes as well; parcel corners can be moved
  (click near a corner, then where it goes).
- Checked in the browser: Vienna 5730404 still edited after a reload; IFC export of the area reports
  "1 building(s) moved, turned or raised as edited in the viewer"; a Port Waikato LoD2 building moved and came back
  exactly on undo. Moving parcel corners is covered by a unit test, not tried by clicking.
- Limits: an edited building's GLB has no photo textures (the solid is written instead); concave parcels still get
  no envelope; edits live in one browser, not in the project file.

## Drawing on the scan and push/pull of roofs and walls, 19 Dec 2026

- **Draw** tool: polylines and polygons on the point cloud and the models. A click on the cloud takes the scanned point
  nearest the ray among those near the first hit; on a mesh it snaps to the triangle's corner within 0.25 m, and to
  corners already drawn. Level and plumb constraints; 3D length, area by Newell's method (right for walls and sloped
  roofs) with plan area, and rise. Enter, Backspace, Esc, double-click. Layers; kept per tileset in the browser;
  export DXF R12 3D polylines in the tileset's projected CRS, and GeoJSON in WGS84 with length and areas.
- **Push/pull** tool: a click on a roof or wall picks the plane through that triangle and every triangle of the same
  building on it (within 5 cm, same facing); +/- moves it along its normal. Walls sharing its corners stretch with it.
  Applied in all tiles and levels of detail, undone exactly, saved with the building edits and written by the building
  exports (Rust applies the same plane test).
- Checked in the browser on Vienna: roof of 5730404 picked (153.2 m²) and raised 3.00 m, walls stretched with it; a
  4-corner polygon drawn on the model and the cloud: corner on the cloud 3 µm from a scanned point, 53.93 m, 48.0 m²
  (44.9 m² on plan), rise 4.09 m; DXF vertices in EPSG:31256 (E 4145.80, N 347633.06). Unit tests for snapping,
  constraints, Newell area on a wall and a sloped roof, DXF/GeoJSON and push; Rust tests for a raised roof and a
  pushed wall in the export.
- Since then: object snaps as in CAD — scanned point, then corner, midpoint, edge (of model triangles and of drawings),
  shown as "last snap". Finished drawings can be edited: pick a corner, click where it goes (snapped), delete it or add
  one after it, rename the layer. Checked in the browser on Vienna (edge, scanned point, corner moved) and by unit tests.
- Limits: the push highlight stays where the face was when the building is also moved or turned; a pushed face is
  found by its plane (since then also by its bounds, see below).
- Then: intersection snap (where two edges cross, or pass within 5 cm in 3D) and perpendicular snap (foot of the
  perpendicular from the previous corner), in the order point, corner, intersection, midpoint, perpendicular, edge.
  Corners of a drawing being edited are dragged: a press within 12 px of a corner on the screen grabs it before the
  camera controls (so it works over the sky too), the pointer moves it with the same snaps; a press without moving
  picks it. Checked in the browser on Vienna (corner picked by a click, dragged onto a roof, camera unmoved) and by
  unit tests (intersection, 3D skew miss, perpendicular, drag with snap).

## Traverse adjustment by Crandall and least squares; push/pull bounds, 19 Dec 2026

- `engineering-survey` traverse: the four methods now all work (compass, transit, Crandall, least squares) in the web
  app (Survey tab, "Adjustment"), WASM (`method`) and `mpt traverse --method`.
  - Crandall: the balanced angles are held and only lengths change, in proportion to each leg's length.
  - Least squares: Gauss-Newton on every measured angle (σ 5") and horizontal distance (σ 3 mm + 3 ppm), the start, its
    backsight and the closing point held; the angular misclosure is handled by the fit itself, not balanced first.
  - Tests: Crandall on a rectangle with a 0.30 m error in one leg matches the hand result (100.3 − 0.3·100.3/200.3) and
    keeps the north-south legs' direction; least squares returns the exact rectangle for perfect data and stays within
    3 cm for 20" angle and 2 cm length errors; all four close the same loop in the WASM test. On a 4-leg loop with a
    0.041 m misclosure the CLI gives corrections up to 0.034 m (compass), 0.040 m (Crandall), 0.038 m (least squares).
  - Not done: networks with redundant observations, error ellipses, residual reports.
- Push/pull: each push keeps the picked face's bounds, so another face of the building on the same plane stays put
  (viewer and Rust export, tested in both); the face highlight follows the building when it is also moved, turned or
  raised. Fixed: a push used to save the face's triangles with it in the browser and the export request.
- Fixed: the debug build of `mpt` overflowed the 1 MB main-thread stack on Windows even for `--help`; `main` now runs
  the program on a thread with a 64 MB stack. Checked: debug `mpt --help` and `mpt traverse --method least_squares`
  run, with the same output and exit codes as the release build.

