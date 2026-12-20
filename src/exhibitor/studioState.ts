import { create } from 'zustand'
import { branding } from '../config/branding'
import { activePackId, getPack, putAsset, putPack } from './db'
import { emptyPack, type ExhibitorPack } from './pack'
import { runtime } from './runtime'

/** The pack being edited in the studio. Changes are saved to this device as you go. */
interface StudioState {
  pack: ExhibitorPack | null
  saving: boolean
  load: () => Promise<void>
  replace: (pack: ExhibitorPack) => void
  update: (fn: (p: ExhibitorPack) => ExhibitorPack) => void
  addAsset: (file: Blob, name: string) => Promise<string>
}

let timer = 0

export const useStudio = create<StudioState>((set, get) => ({
  pack: null,
  saving: false,
  load: async () => {
    const id = activePackId()
    const stored = id ? await getPack(id).catch(() => undefined) : undefined
    if (stored) return set({ pack: stored })
    // a new pack starts from what's on screen now
    const p = emptyPack(branding.projectName)
    const { logo: _logo, ...brand } = branding
    p.brand = { ...brand }
    set({ pack: p })
  },
  replace: (pack) => set({ pack }),
  update: (fn) => {
    const cur = get().pack
    if (!cur) return
    const next = { ...fn(structuredClone(cur)), updatedAt: new Date().toISOString() }
    set({ pack: next, saving: true })
    window.clearTimeout(timer)
    timer = window.setTimeout(() => {
      void putPack(get().pack!).finally(() => set({ saving: false }))
    }, 300)
  },
  addAsset: async (file, name) => {
    const id = crypto.randomUUID()
    await putAsset(id, file)
    runtime.assetUrls.set(id, URL.createObjectURL(file))
    get().update((p) => ({ ...p, assets: { ...p.assets, [id]: { name, type: file.type || guessType(name), size: file.size } } }))
    return id
  },
}))

function guessType(name: string) {
  const ext = name.toLowerCase().split('.').pop()
  return ext === 'glb' ? 'model/gltf-binary' : ext === 'gltf' ? 'model/gltf+json' : ext === 'svg' ? 'image/svg+xml' : ext === 'png' ? 'image/png' : ext === 'webp' ? 'image/webp' : ext === 'jpg' || ext === 'jpeg' ? 'image/jpeg' : 'application/octet-stream'
}

/** Save now (before switching packs or reloading). */
export async function flushStudio() {
  window.clearTimeout(timer)
  const p = useStudio.getState().pack
  if (p) await putPack(p)
}
