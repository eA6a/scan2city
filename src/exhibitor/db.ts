import type { ExhibitorPack } from './pack'

/**
 * Packs and their files (logos, plan images, 3D models) live in the browser's IndexedDB:
 * big enough for models, and it works offline. The active pack id is a localStorage flag.
 */

const DB_NAME = 'mpb-exhibitor'
const DB_VERSION = 1
const ACTIVE_KEY = 'mpb.activePack'

let opening: Promise<IDBDatabase> | null = null

function db(): Promise<IDBDatabase> {
  if (opening) return opening
  opening = new Promise((resolve, reject) => {
    if (typeof indexedDB === 'undefined') return reject(new Error('IndexedDB is not available'))
    const req = indexedDB.open(DB_NAME, DB_VERSION)
    req.onupgradeneeded = () => {
      const d = req.result
      if (!d.objectStoreNames.contains('packs')) d.createObjectStore('packs', { keyPath: 'id' })
      if (!d.objectStoreNames.contains('assets')) d.createObjectStore('assets')
    }
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  })
  opening.catch(() => (opening = null))
  return opening
}

function run<T>(store: 'packs' | 'assets', mode: IDBTransactionMode, fn: (s: IDBObjectStore) => IDBRequest<T> | void): Promise<T> {
  return db().then(
    (d) =>
      new Promise<T>((resolve, reject) => {
        const tx = d.transaction(store, mode)
        const req = fn(tx.objectStore(store))
        tx.oncomplete = () => resolve(req ? (req.result as T) : (undefined as T))
        tx.onerror = () => reject(tx.error)
        tx.onabort = () => reject(tx.error ?? new Error('Storage transaction aborted'))
      }),
  )
}

export const putAsset = (id: string, blob: Blob) => run('assets', 'readwrite', (s) => void s.put(blob, id))
export const getAsset = (id: string) => run<Blob | undefined>('assets', 'readonly', (s) => s.get(id))
export const deleteAsset = (id: string) => run('assets', 'readwrite', (s) => void s.delete(id))

export const putPack = (p: ExhibitorPack) => run('packs', 'readwrite', (s) => void s.put(p))
export const getPack = (id: string) => run<ExhibitorPack | undefined>('packs', 'readonly', (s) => s.get(id))
export const listPacks = () => run<ExhibitorPack[]>('packs', 'readonly', (s) => s.getAll())

export async function deletePack(p: ExhibitorPack) {
  for (const id of Object.keys(p.assets)) await deleteAsset(id)
  await run('packs', 'readwrite', (s) => void s.delete(p.id))
  if (activePackId() === p.id) setActivePackId(null)
}

export function activePackId(): string | null {
  try {
    return localStorage.getItem(ACTIVE_KEY)
  } catch {
    return null
  }
}

export function setActivePackId(id: string | null) {
  try {
    if (id) localStorage.setItem(ACTIVE_KEY, id)
    else localStorage.removeItem(ACTIVE_KEY)
  } catch {
    // storage blocked: the pack simply won't come back after a reload
  }
}
