import { strFromU8, strToU8, unzipSync, zipSync } from 'fflate'
import { getAsset, putAsset, putPack } from './db'
import { isPack, type ExhibitorPack } from './pack'

/** Zip a pack and its files (pure: also used by tests). */
export function encodePack(pack: ExhibitorPack, files: Record<string, Uint8Array>): Uint8Array {
  const entries: Record<string, Uint8Array | [Uint8Array, { level: 0 }]> = { 'pack.json': strToU8(JSON.stringify(pack, null, 2)) }
  for (const [id, data] of Object.entries(files)) {
    const meta = pack.assets[id]
    // images and models are already compressed: store them as they are
    entries[`assets/${id}`] = meta && /^(image\/(png|jpe?g|webp)|model\/gltf-binary)/.test(meta.type) ? [data, { level: 0 }] : data
  }
  return zipSync(entries, { level: 6 })
}

export function decodePack(zip: Uint8Array): { pack: ExhibitorPack; files: Record<string, Uint8Array> } {
  let entries: Record<string, Uint8Array>
  try {
    entries = unzipSync(zip)
  } catch {
    throw new Error('This file is not an exhibitor pack (.mpb)')
  }
  const json = entries['pack.json']
  if (!json) throw new Error('This file is not an exhibitor pack: pack.json is missing')
  const pack = JSON.parse(strFromU8(json))
  if (!isPack(pack)) throw new Error('This exhibitor pack is damaged or from a newer version')
  const files: Record<string, Uint8Array> = {}
  for (const id of Object.keys(pack.assets)) {
    const data = entries[`assets/${id}`]
    if (data) files[id] = data
  }
  return { pack, files }
}

export async function exportPack(pack: ExhibitorPack): Promise<Blob> {
  const files: Record<string, Uint8Array> = {}
  for (const id of Object.keys(pack.assets)) {
    const blob = await getAsset(id)
    if (blob) files[id] = new Uint8Array(await blob.arrayBuffer())
  }
  const zip = encodePack(pack, files)
  return new Blob([new Uint8Array(zip)], { type: 'application/zip' })
}

export async function importPack(file: Blob): Promise<ExhibitorPack> {
  const { pack, files } = decodePack(new Uint8Array(await file.arrayBuffer()))
  for (const [id, data] of Object.entries(files)) await putAsset(id, new Blob([new Uint8Array(data)], { type: pack.assets[id]?.type ?? 'application/octet-stream' }))
  pack.updatedAt = new Date().toISOString()
  await putPack(pack)
  return pack
}
