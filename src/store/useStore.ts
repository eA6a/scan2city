import { create } from 'zustand'
import { branding } from '../config/branding'
import { BUILDINGS } from '../lib/buildings'
import { avenueFits } from '../lib/avenue'
import { buildingOBB, canPlaceFree, obbCells, obbFor } from '../lib/free'
import { canPlace, footprint, gridSizeOf, inBounds, key, nextName, occupancy } from '../lib/grid'
import { loadLeads, saveLead } from '../lib/leads'
import { demoLayout, expandLayout } from '../lib/project'
import { DEFAULT_SITE, SITE_PRESETS } from '../config/sites'
import { loadOffers, saveOffer } from '../lib/offers'
import type { SiteData, SiteMeta } from '../lib/osm'
import { DEMO_SUN_DIR } from '../lib/sunDemo'
import { findUnit, KIND_SHORT } from '../lib/inventory'
import type { BuildingType, Lead, Layout, Mode, Offer, Tool } from '../lib/types'
import type { ModelRef } from '../exhibitor/pack'

/** Building explorer: floors, units and filters of one residential building. */
/** `?lang=en|ar` wins; then the build's PUBLIC_DEFAULT_LANG (the public demo is English); then the branding default. */
function startLang(): 'en' | 'ar' {
  const q = typeof location === 'undefined' ? null : new URLSearchParams(location.search).get('lang')
  const v = q ?? import.meta.env.PUBLIC_DEFAULT_LANG
  return v === 'en' || v === 'ar' ? v : branding.defaultLanguage
}

export interface ExploreState {
  buildingId: string
  view: 'model' | 'layout'
  /** Selected floor (apartments) or level (villa: 0 ground, 1 first, 2 roof). */
  floor: number | null
  unitId: string | null
  /** Filter: bedrooms (null = any) and available homes only. */
  beds: number | null
  availableOnly: boolean
  colorBy: 'status' | 'kind'
}

const HISTORY_LIMIT = 40

interface AppState {
  mode: Mode
  tool: Tool
  layout: Layout
  past: Layout[]
  /** Bumped on whole-layout loads so buildings re-run their staggered pop-in. */
  layoutVersion: number
  /** Continuous grid coordinate under the pointer in the editor. */
  hover: { gx: number; gz: number } | null
  hoverBuildingId: string | null
  selectedId: string | null
  lead: null | 'form' | 'success'
  lastLead: Lead | null
  leads: Lead[]
  attract: boolean
  /** Hide the ghost right after a placement until the pointer moves to another cell. */
  ghostSuppressed: boolean
  /** Last unit delta, for the HUD "+120" chip. */
  unitPulse: { delta: number; n: number }
  /** Real-world context (null = fictional waterfront demo). */
  site: SiteData | null
  siteStatus: { state: 'idle' | 'loading' | 'error'; message?: string }
  sunDir: [number, number, number]
  offers: Offer[]
  lang: 'en' | 'ar'
  setLang: (lang: 'en' | 'ar') => void
  look: 'golden' | 'daylight' | 'realistic'
  setLook: (look: 'golden' | 'daylight' | 'realistic') => void
  /** Post-processing on/off (auto-off when the GPU struggles). */
  postFx: boolean
  explore: ExploreState | null
  openExplore: (buildingId: string) => void
  closeExplore: () => void
  exploreFloor: (floor: number | null) => void
  /** Villa level shown in the plan cut, keeping the chosen villa. */
  exploreLevel: (level: number) => void
  exploreUnit: (unitId: string | null) => void
  setExploreFilter: (f: Partial<Pick<ExploreState, 'beds' | 'availableOnly' | 'colorBy'>>) => void
  setExploreView: (view: ExploreState['view']) => void
  /** Walk-through of one unit; `tourRequest` waits one frame for the window view to be captured. */
  tour: { unitId: string } | null
  tourRequest: string | null
  /** Auto tour playing: keeps the kiosk from dropping to the attract screen. */
  tourAuto: boolean
  requestTour: (unitId: string) => void
  startTour: (unitId: string) => void
  closeTour: () => void
  setTourAuto: (on: boolean) => void
  /** Architect 3D models from the exhibitor pack (placed live from the studio). */
  exhibitorModels: ModelRef[]
  setExhibitorModels: (models: ModelRef[]) => void

  showDemoSite: () => void
  showPresetSite: (id: string) => Promise<void>
  showLiveSite: (meta: Omit<SiteMeta, 'rotation' | 'cellMeters'> & Partial<SiteMeta>) => Promise<void>
  addOffer: (offer: Offer) => void

  setMode: (m: Mode) => void
  setTool: (t: Tool) => void
  setHover: (h: { gx: number; gz: number } | null) => void
  setHoverBuilding: (id: string | null) => void
  select: (id: string | null) => void
  openLead: () => void
  closeLead: () => void
  submitLead: (email: string, name: string) => void
  setAttract: (a: boolean) => void

  place: (type: BuildingType, x: number, z: number) => boolean
  /** 'grid' snaps to cells; 'free' places anywhere at any angle, hugging roads. */
  placement: 'grid' | 'free'
  /** Manual rotation in free mode (radians), added on top of road alignment. */
  freeRot: number
  setPlacement: (p: 'grid' | 'free') => void
  rotateFree: (delta: number) => void
  placeFree: (type: BuildingType, fx: number, fz: number, rot: number) => boolean
  /** Building picked up with the Move tool. */
  moving: string | null
  startMove: (id: string) => void
  dropMove: (fx: number, fz: number, rot: number) => boolean
  cancelMove: () => void
  /** Avenue being drawn (grid points). */
  draft: [number, number][]
  hoverCurveId: string | null
  addDraftPoint: (p: [number, number]) => void
  finishDraft: () => boolean
  cancelDraft: () => void
  removeCurve: (id: string) => void
  setHoverCurve: (id: string | null) => void
  remove: (id: string) => void
  beginStroke: () => void
  endStroke: () => void
  paintCells: (cells: [number, number][]) => void
  expandCity: () => void
  undo: () => void
  loadLayout: (layout: Layout) => void
  newProject: () => void
  clearAll: () => void
}

let strokeSnapshot: Layout | null = null
let strokeCommitted = false

export const useStore = create<AppState>((set, get) => {
  const pushHistory = (snap: Layout) => set((s) => ({ past: [...s.past, snap].slice(-HISTORY_LIMIT) }))
  const pulse = (delta: number) => {
    if (delta) set((s) => ({ unitPulse: { delta, n: s.unitPulse.n + 1 } }))
  }

  return {
    mode: 'showcase',
    tool: 'tower',
    layout: demoLayout(),
    past: [],
    layoutVersion: 0,
    hover: null,
    hoverBuildingId: null,
    selectedId: null,
    lead: null,
    lastLead: null,
    leads: loadLeads(),
    attract: false,
    ghostSuppressed: false,
    draft: [],
    hoverCurveId: null,
    placement: 'grid',
    freeRot: 0,
    moving: null,
    startMove: (id) => set({ moving: id, freeRot: 0, ghostSuppressed: false, hoverBuildingId: null }),
    cancelMove: () => set({ moving: null }),
    dropMove: (fx, fz, rot) => {
      const { layout, moving } = get()
      const b = layout.buildings.find((x) => x.id === moving)
      if (!b || !canPlaceFree(layout, obbFor(b.type, fx, fz, rot), b.id)) return false
      pushHistory(layout)
      const moved = { ...b, fx, fz, rot, x: Math.floor(fx), z: Math.floor(fz) }
      const cells = new Set(obbCells(buildingOBB(moved), gridSizeOf(layout)).map(([a, c]) => key(a, c)))
      set({
        layout: { ...layout, greens: layout.greens.filter((k) => !cells.has(k)), buildings: layout.buildings.map((x) => (x.id === b.id ? moved : x)) },
        moving: null,
        ghostSuppressed: true,
      })
      return true
    },
    setPlacement: (placement) => set({ placement }),
    rotateFree: (delta) => set((s) => ({ freeRot: (s.freeRot + delta + Math.PI * 2) % (Math.PI * 2), ghostSuppressed: false })),
    placeFree: (type, fx, fz, rot) => {
      const { layout } = get()
      if (!canPlaceFree(layout, obbFor(type, fx, fz, rot))) return false
      pushHistory(layout)
      const b = { id: crypto.randomUUID(), type, x: Math.floor(fx), z: Math.floor(fz), fx, fz, rot, name: nextName(layout.buildings, type), status: 'available' as const }
      const cells = new Set(obbCells(buildingOBB(b), gridSizeOf(layout)).map(([a, c]) => key(a, c)))
      set({
        layout: { ...layout, greens: layout.greens.filter((k) => !cells.has(k)), buildings: [...layout.buildings, b] },
        ghostSuppressed: true,
      })
      pulse(BUILDINGS[type].units)
      return true
    },
    addDraftPoint: (p) => {
      const { draft } = get()
      const last = draft[draft.length - 1]
      // clicking the last point again finishes the road
      if (last && Math.hypot(last[0] - p[0], last[1] - p[1]) < 0.3) {
        get().finishDraft()
        return
      }
      // clicking the first point closes a loop
      const first = draft[0]
      if (first && draft.length > 2 && first[0] === p[0] && first[1] === p[1]) {
        set({ draft: [...draft, p] })
        get().finishDraft()
        return
      }
      set({ draft: [...draft, p] })
    },
    finishDraft: () => {
      const { draft, layout } = get()
      if (draft.length < 2) {
        set({ draft: [] })
        return false
      }
      if (!avenueFits(layout, draft)) return false
      pushHistory(layout)
      set({ layout: { ...layout, curves: [...layout.curves, { id: crypto.randomUUID(), pts: draft }] }, draft: [] })
      return true
    },
    cancelDraft: () => set({ draft: [] }),
    removeCurve: (id) => {
      const { layout } = get()
      if (!layout.curves.some((c) => c.id === id)) return
      pushHistory(layout)
      set({ layout: { ...layout, curves: layout.curves.filter((c) => c.id !== id) }, hoverCurveId: null })
    },
    setHoverCurve: (hoverCurveId) => {
      if (get().hoverCurveId !== hoverCurveId) set({ hoverCurveId })
    },
    unitPulse: { delta: 0, n: 0 },
    site: null,
    siteStatus: { state: 'idle' },
    sunDir: DEMO_SUN_DIR,
    offers: loadOffers(),
    lang: startLang(),
    setLang: (lang) => set({ lang }),
    look: 'realistic',
    setLook: (look) => set({ look }),
    // ?fx=off forces post-processing off (software-rendered test browsers, very weak PCs)
    postFx: typeof location === 'undefined' || new URLSearchParams(location.search).get('fx') !== 'off',
    explore: null,
    openExplore: (buildingId) => {
      const { layout, exhibitorModels } = get()
      const building = layout.buildings.find((b) => b.id === buildingId)
      const hasModel =
        !!building &&
        exhibitorModels.some(
          (m) =>
            (m.target.kind === 'building' && (m.target.id === building.id || m.target.name === building.name)) ||
            (m.target.kind === 'type' && m.target.type === building.type),
        )
      set({ selectedId: buildingId, lead: null, explore: { buildingId, view: hasModel ? 'model' : 'layout', floor: null, unitId: null, beds: null, availableOnly: false, colorBy: 'status' } })
    },
    closeExplore: () => set({ explore: null, tour: null, tourRequest: null, lead: null }),
    exploreFloor: (floor) => {
      const e = get().explore
      if (e) set({ explore: { ...e, floor, unitId: null }, lead: null })
    },
    exploreLevel: (level) => {
      const e = get().explore
      if (e) set({ explore: { ...e, floor: level } })
    },
    exploreUnit: (unitId) => {
      const e = get().explore
      if (!e) return
      const hit = findUnit(get().layout.buildings, unitId)
      set({ explore: { ...e, unitId: hit ? unitId : null, floor: hit ? hit.unit.floor : e.floor }, lead: null })
    },
    setExploreFilter: (f) => {
      const e = get().explore
      if (e) set({ explore: { ...e, ...f } })
    },
    setExploreView: (view) => {
      const e = get().explore
      if (e && e.view !== view) set({ explore: { ...e, view } })
    },
    tour: null,
    tourRequest: null,
    tourAuto: false,
    requestTour: (unitId) => set({ tourRequest: unitId }),
    startTour: (unitId) => set({ tour: { unitId }, tourRequest: null }),
    closeTour: () => set({ tour: null, tourRequest: null, tourAuto: false }),
    setTourAuto: (tourAuto) => set({ tourAuto }),
    exhibitorModels: [],
    setExhibitorModels: (exhibitorModels) => set({ exhibitorModels }),

    showDemoSite: () => set({ site: null, sunDir: DEMO_SUN_DIR, siteStatus: { state: 'idle' } }),
    showPresetSite: async (id) => {
      const preset = SITE_PRESETS.find((p) => p.id === id)
      if (!preset) return
      set({ siteStatus: { state: 'loading', message: `Loading ${preset.area}…` } })
      try {
        // map + sun maths load only when a real site is used
        const [{ loadPresetSite }, { goldenHourSun }] = await Promise.all([import('../lib/siteLoader'), import('../lib/sun')])
        const site = await loadPresetSite(preset)
        set({ site, sunDir: goldenHourSun(site.lat, site.lon, site.rotation), siteStatus: { state: 'idle' } })
      } catch (e) {
        set({ siteStatus: { state: 'error', message: (e as Error).message } })
      }
    },
    showLiveSite: async (meta) => {
      set({ siteStatus: { state: 'loading', message: `Downloading map data for ${meta.area}…` } })
      try {
        const [{ loadLiveSite }, { goldenHourSun }] = await Promise.all([import('../lib/siteLoader'), import('../lib/sun')])
        const site = await loadLiveSite(meta)
        set({ site, sunDir: goldenHourSun(site.lat, site.lon, site.rotation), siteStatus: { state: 'idle' } })
      } catch (e) {
        set({ siteStatus: { state: 'error', message: (e as Error).message } })
      }
    },
    addOffer: (offer) => set({ offers: saveOffer(offer) }),

    setMode: (mode) =>
      set({ mode, selectedId: null, lead: null, hover: null, hoverBuildingId: null, hoverCurveId: null, draft: [], moving: null, attract: false, explore: null, tour: null, tourRequest: null, tourAuto: false }),
    setTool: (tool) => set({ tool, hoverBuildingId: null, hoverCurveId: null, draft: [], moving: null }),
    setHover: (hover) => set({ hover }),
    setHoverBuilding: (hoverBuildingId) => {
      if (get().hoverBuildingId !== hoverBuildingId) set({ hoverBuildingId })
    },
    select: (selectedId) =>
      set((s) => (s.explore && s.explore.buildingId !== selectedId ? { selectedId, lead: null, explore: null, tour: null, tourRequest: null, tourAuto: false } : { selectedId, lead: null })),
    openLead: () => set({ lead: 'form' }),
    closeLead: () => set({ lead: null }),
    submitLead: (email, name) => {
      const b = get().layout.buildings.find((x) => x.id === get().selectedId)
      const hit = findUnit(get().layout.buildings, get().explore?.unitId)
      const lead: Lead = {
        id: crypto.randomUUID(),
        email: email.trim(),
        name: name.trim(),
        buildingName: b?.name ?? 'General enquiry',
        buildingType: b ? BUILDINGS[b.type].label : '',
        unit: hit ? `${hit.unit.code} · ${KIND_SHORT[hit.unit.kind]} · ${hit.unit.area} m²` : undefined,
        project: branding.projectName,
        createdAt: new Date().toISOString(),
      }
      set({ leads: saveLead(lead), lastLead: lead, lead: 'success' })
    },
    setAttract: (attract) =>
      set(attract ? { attract, selectedId: null, lead: null, explore: null, tour: null, tourRequest: null, tourAuto: false } : { attract }),

    place: (type, x, z) => {
      const { layout } = get()
      if (!canPlace(layout, type, x, z)) return false
      pushHistory(layout)
      const cells = new Set(footprint(type, x, z).map(([a, b]) => key(a, b)))
      set({
        layout: {
          ...layout,
          greens: layout.greens.filter((k) => !cells.has(k)),
          buildings: [
            ...layout.buildings,
            { id: crypto.randomUUID(), type, x, z, name: nextName(layout.buildings, type), status: 'available' },
          ],
        },
        ghostSuppressed: true,
      })
      pulse(BUILDINGS[type].units)
      return true
    },

    remove: (id) => {
      const { layout, selectedId } = get()
      const b = layout.buildings.find((x) => x.id === id)
      if (!b) return
      pushHistory(layout)
      set({
        layout: { ...layout, buildings: layout.buildings.filter((x) => x.id !== id) },
        selectedId: selectedId === id ? null : selectedId,
        hoverBuildingId: null,
      })
      pulse(-BUILDINGS[b.type].units)
    },

    beginStroke: () => {
      strokeSnapshot = get().layout
      strokeCommitted = false
    },
    endStroke: () => {
      strokeSnapshot = null
    },

    paintCells: (cells) => {
      const { layout, tool } = get()
      if (tool !== 'road' && tool !== 'green' && tool !== 'delete') return
      const size = gridSizeOf(layout)
      const occ = occupancy(layout.buildings, size)
      const roads = new Set(layout.roads)
      const greens = new Set(layout.greens)
      let changed = false
      for (const [x, z] of cells) {
        if (!inBounds(x, z, size)) continue
        const k = key(x, z)
        if (tool === 'delete') {
          changed = roads.delete(k) || changed
          changed = greens.delete(k) || changed
          continue
        }
        if (occ.has(k)) continue
        const [add, other] = tool === 'road' ? [roads, greens] : [greens, roads]
        if (!add.has(k)) {
          add.add(k)
          other.delete(k)
          changed = true
        }
      }
      if (!changed) return
      if (strokeSnapshot && !strokeCommitted) {
        pushHistory(strokeSnapshot)
        strokeCommitted = true
      }
      set({ layout: { ...layout, roads: [...roads], greens: [...greens] } })
    },

    expandCity: () => {
      const { layout } = get()
      const expanded = expandLayout(layout)
      if (!expanded) return
      pushHistory(layout)
      set({ layout: expanded, hover: null, draft: [], hoverCurveId: null, ghostSuppressed: false })
    },

    undo: () => {
      const { past, layout } = get()
      const prev = past[past.length - 1]
      if (!prev) return
      const before = layout.buildings.reduce((n, b) => n + BUILDINGS[b.type].units, 0)
      const after = prev.buildings.reduce((n, b) => n + BUILDINGS[b.type].units, 0)
      set({ layout: prev, past: past.slice(0, -1), selectedId: null, hoverBuildingId: null, moving: null, explore: null })
      pulse(after - before)
    },

    loadLayout: (next) =>
      set((s) => ({
        layout: next,
        past: [...s.past, s.layout].slice(-HISTORY_LIMIT),
        layoutVersion: s.layoutVersion + 1,
        selectedId: null,
        lead: null,
        hoverBuildingId: null,
        explore: null,
        tour: null,
      })),
    newProject: () => get().loadLayout(demoLayout()),
    clearAll: () => {
      const { layout } = get()
      if (!layout.buildings.length && !layout.roads.length && !layout.greens.length && !layout.curves.length) return
      pushHistory(layout)
      set({ layout: { gridSize: gridSizeOf(layout), buildings: [], roads: [], greens: [], curves: [] }, selectedId: null, hoverBuildingId: null })
    },
  }
})

if (DEFAULT_SITE !== 'demo') void useStore.getState().showPresetSite(DEFAULT_SITE)

if (import.meta.env.DEV && typeof window !== 'undefined') (window as unknown as { __store: typeof useStore }).__store = useStore
