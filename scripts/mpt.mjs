// Runs the Rust MPT3D converter (build it first: npm run mpt:build).
//   npm run mpt -- model public/models/souq.glb -o public/tiles/souq
//   npm run mpt -- lidar scan.laz -o public/tiles/narjis-lidar --epsg 32638
//   npm run mpt -- site public/sites/narjis.json -o public/tiles/narjis
//   npm run mpt -- buildings scan.laz -o out/buildings --epsg 32638   (LiDAR -> 3D building models:
//                 a directory gets tileset.json + buildings.glb + buildings.json; or -o x.glb / x.mpt)
//   npm run mpt -- reverse-test public/models/souq.glb -o out/rt/souq (model -> simulated survey ->
//                 reconstruction -> report.json + diff.png)
//   npm run lidar:reverse-test   (every public/models/*.glb -> rust/target/reverse-test/<name>)
//   npm run models:mpt            (every public/models/*.glb -> public/models/mpt/*.mpt)
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const bin = join('rust', 'target', 'release', process.platform === 'win32' ? 'mpt.exe' : 'mpt')
if (!existsSync(bin)) {
  console.error(`${bin} not found. Build it with: npm run mpt:build`)
  process.exit(1)
}
const run = (args) => {
  const r = spawnSync(bin, args, { stdio: 'inherit' })
  if (r.status !== 0) process.exit(r.status ?? 1)
}
const args = process.argv.slice(2)
if (args[0] === 'models') {
  for (const f of readdirSync('public/models').filter((f) => f.endsWith('.glb'))) {
    run(['model', join('public/models', f), '-o', join('public/models/mpt', f.replace(/\.glb$/, '.mpt'))])
  }
} else if (args[0] === 'reverse-all') {
  for (const f of readdirSync('public/models').filter((f) => f.endsWith('.glb'))) {
    run(['reverse-test', join('public/models', f), '-o', join('rust/target/reverse-test', f.replace(/\.glb$/, ''))])
  }
} else {
  run(args)
}
