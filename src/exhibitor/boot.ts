import { branding } from '../config/branding'
import { activePackId, getAsset, getPack } from './db'
import type { ExhibitorPack } from './pack'
import { runtime, setRuntimeTraced, setRuntimeUnits } from './runtime'

/** Object URL for a stored asset (cached for the session). */
export async function assetUrl(id: string): Promise<string | null> {
  const hit = runtime.assetUrls.get(id)
  if (hit) return hit
  const blob = await getAsset(id)
  if (!blob) return null
  const url = URL.createObjectURL(blob)
  runtime.assetUrls.set(id, url)
  return url
}

/** Put a pack in force: branding, price list, plans and model files. */
export async function applyPack(pack: ExhibitorPack) {
  Object.assign(branding, pack.brand)
  branding.logo = pack.logoAsset ? await assetUrl(pack.logoAsset) : branding.logo
  setRuntimeUnits(pack.units)
  setRuntimeTraced(pack.tracedPlans)
  runtime.planImages = new Map()
  for (const [key, id] of Object.entries(pack.planImages)) {
    const url = await assetUrl(id)
    if (url) runtime.planImages.set(key, url)
  }
  for (const m of pack.models) await assetUrl(m.asset)
  runtime.pack = pack
  runtime.version++
}

/** Before the first render: load the pack the booth was left on (if any). */
export async function bootPack(): Promise<ExhibitorPack | null> {
  const id = activePackId()
  if (!id) return null
  const pack = await getPack(id)
  if (!pack) return null
  await applyPack(pack)
  return pack
}
