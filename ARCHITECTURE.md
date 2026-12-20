# Architecture

One Rust core, three thin front-ends. Engineering results come from the same Rust functions
everywhere, so the web panel and the CLI agree when they use the same points.

```
LAZ/LAS + imagery ──► mpt lidar ──► tileset.json + .mpt tiles
                                          │
 Rust core: mpt-format · mpt-runtime · mpt-lod2 · engineering-*
   ├─ wasm-bindings ─► web app (src/)     the main platform
   ├─ mpt-convert   ─► `mpt` CLI          conversion, reports, export
   └─ mpt-viewer    ─► desktop viewer     heavy point clouds (no engineering tools)
```

## Engineering

| Feature | Core | Web (Engineering panel) | CLI |
|---|---|---|---|
| TIN, areas, volumes, contours | `engineering-terrain` | Terrain tab, contours in 3D | `mpt qa` |
| Vertical accuracy (RMSEz, NSSDA) | `engineering-qaqc` | Accuracy tab | `mpt qa --checkpoints` |
| Export: LandXML, CityGML, IFC, DXF, GLB, OBJ, STL, GeoTIFF, ASCII grid, GeoJSON, CSV | `engineering-interop::export` | Export tab | `mpt export` |
| Cut and fill to a design surface | `engineering-terrain::earthwork` | Import tab, map in 3D | `mpt earthwork` |
| Scan to BIM: buildings measured against the scan; IFC4, CityGML, CityJSON, GLB, OBJ, STL, DXF | `wasm-bindings::buildings`, `engineering-interop::export::{solid,bim,city}` | BIM tab | `mpt bim` |
| LandXML, CityGML, IFC import | `engineering-interop::import` | Import tab, shown in 3D | `mpt import` |
| Closed-loop traverse adjustment | `engineering-survey` | Traverse tab | `mpt traverse` |

`wasm-bindings/src/engineering.rs` is the shared entry point: JSON in, JSON or file text out.
The CLI calls its Rust functions directly; the web calls the `*_json` versions in
`src/workers/engineering.worker.ts`, off the main thread. `src/engineering/store.ts` holds what the
panel shares with the 3D view (`src/scene/EngineeringOverlay.tsx`).

To add a feature: write it in an `engineering-*` crate with a known-answer test, add a request and
report type in `engineering.rs`, then a request kind in `src/engineering/types.ts` and the worker.

To add an export format: write `fn(&Scene, &mut Notes) -> Result<Vec<u8>>` in `engineering-interop/src/export`
and add a line to `FORMATS`. The CLI and the Export tab list it by what it can hold; no other change.

## Coordinates

Tiles use a local frame in metres: x east, y up, z **south** (grid). `crs.projected` in
`tileset.json` gives the EPSG code and the origin `[E0, N0, H0]`:

    E = E0 + x      N = N0 − z      H = H0 + y

Analysis points are `[x, z, height]`. Work in the local frame and add the origin only on output:
full projected coordinates lose precision.

## Known limits

- LandXML exports one terrain surface only. Scan to BIM has outer faces only: assumed thickness, no storeys, rooms,
  doors or windows. The readers cover
  more (import).
- Traverse supports the compass and transit rules; Crandall and least squares return an error.
- `engineering-features` (corridors, utilities) is not connected to any front-end.
- Methods that are not implemented return an error, never a default value; `QA_QC_REPORT.md` lists them.
- GeoPackage needs SQLite (C code), so it is native only (`geopackage` feature).

## Checks

`.github/workflows/ci.yml` runs type checks, web tests, all Rust tests and the WASM build.
Playwright tests (`npm run test:e2e`) and golden tiles (`MPT_GOLDEN_DIRS`) run locally only.

Planning history, not current design: `IMPLEMENTATION_ROADMAP.md`,
`MASTER_PLAN_BUILDER_INTEGRATION_PLAN.md`, `engineering_*.md`,
`geospatial_reference_architecture.md`.
