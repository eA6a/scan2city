/** Tiny test files made on the fly: a stepped-tower GLB (metres) and a 1x1 PNG. */

function box(x0: number, y0: number, z0: number, x1: number, y1: number, z1: number) {
  const p = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]
  const faces = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [2, 3, 7, 6], [1, 2, 6, 5], [0, 4, 7, 3]]
  const pos: number[] = []
  const idx: number[] = []
  for (const q of faces) {
    const b = pos.length / 3
    for (const k of q) pos.push(...p[k])
    idx.push(b, b + 1, b + 2, b, b + 2, b + 3)
  }
  return { pos, idx }
}

const pad4 = (b: Buffer, fill = 0) => Buffer.concat([b, Buffer.alloc((4 - (b.length % 4)) % 4, fill)])

export function towerGlb(): Buffer {
  const parts = [box(-15, 0, -12, 15, 8, 12), box(-10, 8, -8, 10, 70, 8), box(-6, 70, -5, 6, 82, 5)]
  const pos: number[] = []
  const idx: number[] = []
  for (const p of parts) {
    const b = pos.length / 3
    pos.push(...p.pos)
    idx.push(...p.idx.map((i) => i + b))
  }
  const posBuf = Buffer.from(new Float32Array(pos).buffer)
  const idxBuf = Buffer.from(new Uint16Array(idx).buffer)
  const bin = Buffer.concat([pad4(idxBuf), pad4(posBuf)])
  const axis = (k: number) => pos.filter((_, i) => i % 3 === k)
  const json = {
    asset: { version: '2.0', generator: 'mpb-test' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 1 }, indices: 0, material: 0 }] }],
    materials: [{ pbrMetallicRoughness: { baseColorFactor: [0.2, 0.45, 0.75, 1], metallicFactor: 0.2, roughnessFactor: 0.4 } }],
    buffers: [{ byteLength: bin.length }],
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: idxBuf.length, target: 34963 },
      { buffer: 0, byteOffset: pad4(idxBuf).length, byteLength: posBuf.length, target: 34962 },
    ],
    accessors: [
      { bufferView: 0, componentType: 5123, count: idx.length, type: 'SCALAR' },
      { bufferView: 1, componentType: 5126, count: pos.length / 3, type: 'VEC3', min: [0, 1, 2].map((k) => Math.min(...axis(k))), max: [0, 1, 2].map((k) => Math.max(...axis(k))) },
    ],
  }
  const jsonBuf = pad4(Buffer.from(JSON.stringify(json)), 0x20)
  const header = Buffer.alloc(12)
  header.writeUInt32LE(0x46546c67, 0)
  header.writeUInt32LE(2, 4)
  header.writeUInt32LE(12 + 8 + jsonBuf.length + 8 + bin.length, 8)
  const c0 = Buffer.alloc(8)
  c0.writeUInt32LE(jsonBuf.length, 0)
  c0.writeUInt32LE(0x4e4f534a, 4)
  const c1 = Buffer.alloc(8)
  c1.writeUInt32LE(bin.length, 0)
  c1.writeUInt32LE(0x004e4942, 4)
  return Buffer.concat([header, c0, jsonBuf, c1, bin])
}

export const pngPixel = () => Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64')
