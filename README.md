<div align="center">

# scan2city

**Turn LiDAR and mobile-mapping scans into measurable 3D cities, BIM and engineering deliverables, in the browser.**

Rust core · WebAssembly · Three.js · CLI · desktop viewer

[![CI](https://github.com/eA6a/scan2city/actions/workflows/ci.yml/badge.svg)](https://github.com/eA6a/scan2city/actions/workflows/ci.yml)
[![Live demo](https://img.shields.io/badge/demo-live-brightgreen)](https://ea6a.github.io/scan2city/)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/core-Rust-orange)
![WASM](https://img.shields.io/badge/runs%20in-the%20browser-green)
![Status](https://img.shields.io/badge/status-alpha-yellow)

### [▶ Try the live demo](https://ea6a.github.io/scan2city/) · no install, runs in your browser

![scan2city tour: LiDAR city, LoD2 map, drawing on the point cloud, push/pull, terrain analysis](docs/images/demo.gif)

</div>

scan2city takes raw point clouds (airborne LiDAR or a street-level mobile-mapping car) and turns them into a
streaming 3D city: buildings with LoD2 roofs, trees, roads and terrain, coloured from the scan's own photos. Then it
lets you **work** on it like an engineering tool: measure, draw on the point cloud, edit buildings, run QA/QC, survey
computations and site analysis, and export to IFC, CityGML, LandXML, DXF and more.

Everything heavy is written once in Rust and runs in three places: the web app (WASM), the `mpt` command line and a
native desktop viewer.

![scan2city: LiDAR city, push/pull editing, street-level scan and site analysis](docs/images/hero.jpg)

## What it does

| Area | Highlights |
|---|---|
| **Scan → 3D** | LAS/LAZ/COPC in; buildings, LoD2 roofs (graded straight skeleton), trees, roads, terrain out; facades from street scans closed against city outlines; photo colours from the car's oriented images |
| **Streaming** | Own tile format (MPT3D) with levels of detail, GPU memory budget, 100 M+ points in the browser |
| **Draw & edit** | 3D polylines/polygons snapped to scanned points, corners, midpoints, edges, intersections and perpendiculars; drag corners; push/pull roofs and walls; move, turn and raise buildings; everything undoable and saved |
| **Engineering** | TIN, contours, cut/fill volumes, checkpoint accuracy (RMSE, NSSDA), traverse adjustment (compass, transit, Crandall, least squares), grid convergence and scale factor, parcel and building-envelope analysis, rational-method runoff |
| **Export** | IFC, CityGML, CityJSON, LandXML, DXF (in the project CRS), GeoJSON, glTF/GLB, OBJ, STL, GeoTIFF, ASC, CSV |
| **Bilingual UI** | English and Arabic (RTL) |

## Mobile mapping (MMS)

A street scan from a mapping car (Stadt Wien open data) becomes facades and buildings, coloured pixel by pixel from
the car's oriented photos and closed against the city's building outlines:

| Street overview | Close-up |
|---|---|
| ![Vienna mobile-mapping scan, whole street](docs/images/mms-street.jpg) | ![Facades and cars coloured from the car's photos](docs/images/mms-closeup.jpg) |
| ![Street-level view of the reconstructed scene](docs/images/lidar-realistic-street.jpg) | ![Drawing and push/pull on the street scan](docs/images/sketch-edit.jpg) |

## Quick start

```bash
git clone https://github.com/eA6a/scan2city && cd scan2city
npm install
npm run dev     # http://localhost:5173/?site=port-waikato  (demo site included)
```

Requirements: Node 20+, and for the Rust parts a stable Rust toolchain (`npm run wasm:build` needs `wasm-pack`).

### Command line

```bash
npm run mpt:build
rust/target/release/mpt lidar street.laz -o out --city outlines.geojson --photos photos/
rust/target/release/mpt bim out/tileset.json -o buildings.ifc        # also .gml .city.json .glb .dxf
rust/target/release/mpt qa out/tileset.json --area=0,0,200 --checkpoints points.csv
rust/target/release/mpt traverse stations.csv --start 1000,1000 --azimuth 90 --method least_squares
```

More in the [user guide](docs/USER_GUIDE.md) and the [architecture overview](ARCHITECTURE.md).

## How it is built

```
LAS/LAZ ─▶ mpt-convert (Rust) ─▶ MPT3D tiles ─▶ web app (Three.js + WASM) / mpt-viewer (native)
                 │                                  │
                 └─ engineering-* crates ◀──────────┘  terrain · survey · QA/QC · features · export
```

| Path | Contents |
|---|---|
| `rust/crates/mpt-convert` | `mpt` CLI: LiDAR extraction, reconstruction, LoD2 fit, tiles, validation |
| `rust/crates/engineering-*` | terrain, survey, spatial (CRS, grid factors), QA/QC, features, interop |
| `rust/crates/wasm-bindings` | the WASM API the web app calls |
| `rust/crates/mpt-viewer` | native desktop viewer for very large clouds |
| `src/` | React + Three.js web app: viewer, drawing and editing tools, engineering panel |
| `docs/` | guides, tile format spec, data notes |

## Quality

Every result is checked against a known answer where one exists (FHWA HEC-22 examples, hand calculations, exact
geometry); the methods, test counts and known gaps are written down in [QA_QC_REPORT.md](QA_QC_REPORT.md).
No licensed engineer has reviewed the outputs yet: treat them as engineering aids, not signed deliverables.

```bash
npx tsc -b && npm test                                   # web
cargo test --manifest-path rust/Cargo.toml --workspace   # Rust
```

## Roadmap

See [engineering_roadmap.md](engineering_roadmap.md). Next up: geoid grids and PROJ in the default build, least
squares for whole networks, a hosted demo, and testing exports in commercial readers.

## Contributing

Issues and pull requests are welcome; start with [CONTRIBUTING.md](CONTRIBUTING.md). Good first issues are labelled
`good first issue`.

## Credits and license

Code: [Apache License 2.0](LICENSE). Demo and test data keep their own licences (LINZ, Stadt Wien, Poly Haven and
others), listed in [ATTRIBUTION.md](ATTRIBUTION.md). The earlier booth demo for real-estate exhibitions lives on in
[docs/BOOTH_DEMO.md](docs/BOOTH_DEMO.md).
