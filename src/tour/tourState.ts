import { create } from 'zustand'

/** UI state of the walk-through (the 3D side reads requests and reports where you are). */
export interface TourUi {
  mode: 'dollhouse' | 'walk'
  level: number
  /** Room the visitor is standing in (walk mode). */
  room: string | null
  furnished: boolean
  auto: boolean
  /** Requests for the 3D side; `n` makes repeated requests distinct. */
  go: { room: string; n: number } | null
  overview: number
  setLevel: (level: number) => void
  goTo: (room: string) => void
  showOverview: () => void
  setMode: (mode: 'dollhouse' | 'walk') => void
  setRoom: (room: string | null) => void
  toggleFurnished: () => void
  setAuto: (auto: boolean) => void
  reset: (level?: number) => void
}

export const useTourUi = create<TourUi>((set) => ({
  mode: 'dollhouse',
  level: 0,
  room: null,
  furnished: true,
  auto: false,
  go: null,
  overview: 0,
  setLevel: (level) => set((s) => ({ level, overview: s.mode === 'dollhouse' ? s.overview + 1 : s.overview })),
  goTo: (room) => set((s) => ({ go: { room, n: (s.go?.n ?? 0) + 1 } })),
  showOverview: () => set((s) => ({ overview: s.overview + 1, auto: false })),
  setMode: (mode) => set({ mode }),
  setRoom: (room) => set({ room }),
  toggleFurnished: () => set((s) => ({ furnished: !s.furnished })),
  setAuto: (auto) => set({ auto }),
  reset: (level = 0) => set({ mode: 'dollhouse', level, room: null, auto: false, go: null, overview: 0, furnished: true }),
}))

/** Where the camera is, in plan metres; read every frame by the minimap (no React renders). */
export const pose = { u: 0, v: 0, yaw: 0, level: 0, walking: false }
