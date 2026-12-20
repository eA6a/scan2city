# Contributing

## Setup

- Node.js 20+, npm
- Rust (stable, 1.80+) with `wasm32-unknown-unknown` and [`wasm-pack`](https://rustwasm.github.io/wasm-pack/), only if you change Rust code

```bash
npm install
npm run dev            # http://localhost:5173
```

`src/wasm/pkg` (the compiled WASM) is committed, so the web app runs without Rust.
After changing anything under `rust/crates/`, rebuild it with `npm run wasm:build`, and commit the result.

## Checks (CI runs these on every push and pull request)

```bash
npx tsc -b                                         # types
npm test                                           # vitest unit tests
cargo test --manifest-path rust/Cargo.toml --release -p mpt-lod2 -p mpt-format -p mpt-runtime
npm run test:e2e                                   # Playwright (local, needs a browser)
```

## Layout

See the "Repository layout" section of `README.md`.

## Rules

- Keep the data attributions visible in the UI (`ATTRIBUTION.md`).
- Do not commit raw LiDAR, imagery or other files over a few MB: see `docs/DATA.md`.
- User-facing text has both an English and an Arabic version.
