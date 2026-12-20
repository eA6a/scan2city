import { AlertTriangle, Box, RotateCcw, RotateCw, Trash2, Upload } from 'lucide-react'
import { useMemo, useState } from 'react'
import { buildingName, useT } from '../../i18n'
import { BUILDINGS } from '../../lib/buildings'
import type { Building } from '../../lib/types'
import { useStore } from '../../store/useStore'
import { inspectModel, modelWarnings, type ModelStats } from '../models'
import type { ModelRef } from '../pack'
import { useStudio } from '../studioState'
import { FilePick, kb, Section } from '../ui'

const sameTarget = (m: ModelRef, b: Building) => (m.target.kind === 'building' ? m.target.id === b.id || m.target.name === b.name : false)

/** Architect's 3D models in place of the built-in buildings, adjusted live. */
export function ModelsTab() {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const pack = useStudio((s) => s.pack)!
  const update = useStudio((s) => s.update)
  const all = useStore((s) => s.layout.buildings)
  const buildings = useMemo(() => all.filter((b) => BUILDINGS[b.type].kind !== 'infra'), [all])
  const [busy, setBusy] = useState<string | null>(null)
  const [report, setReport] = useState<Record<string, { stats: ModelStats; size: number; warnings: string[] } | { error: string }>>({})

  const commit = (models: ModelRef[]) => {
    update((p) => ({ ...p, models }))
    useStore.getState().setExhibitorModels(models)
  }

  const upload = async (b: Building, f: File) => {
    setBusy(b.id)
    try {
      const stats = await inspectModel(f)
      const id = await useStudio.getState().addAsset(f, f.name)
      setReport((r) => ({ ...r, [b.id]: { stats, size: f.size, warnings: modelWarnings(stats, f.size) } }))
      // start fitted to the plot: the master plan is a scale model, real-size towers would overflow it
      const ref: ModelRef = { asset: id, target: { kind: 'building', id: b.id, name: b.name }, fit: 'plot', scale: 1, rot: 0, y: 0 }
      commit([...useStudio.getState().pack!.models.filter((m) => !sameTarget(m, b)), ref])
    } catch (e) {
      setReport((r) => ({ ...r, [b.id]: { error: e instanceof Error ? e.message : String(e) } }))
    } finally {
      setBusy(null)
    }
  }

  const edit = (b: Building, patch: Partial<ModelRef>) => commit(pack.models.map((m) => (sameTarget(m, b) ? { ...m, ...patch } : m)))
  const remove = (b: Building) => commit(pack.models.filter((m) => !sameTarget(m, b)))
  const forAll = (b: Building, m: ModelRef) =>
    commit([...pack.models.filter((x) => !(x.target.kind === 'type' && x.target.type === b.type) && !sameTarget(x, b)), { ...m, target: { kind: 'type', type: b.type } }])

  return (
    <div className="grid gap-3">
      <p className="rounded-2xl bg-brand/8 px-4 py-3 text-sm leading-relaxed text-stone-700">
        {t('Ask the architect for a GLB file (glTF 2.0) exported in metres. Revit, SketchUp, 3ds Max, Rhino and Blender all export it. Under 250,000 triangles keeps the booth smooth; Draco or Meshopt compression is supported.')}
      </p>
      <p className="rounded-2xl bg-stone-900/[0.04] px-4 py-3 text-sm leading-relaxed text-stone-600">
        {t('One combined GLB can contain the exterior and interior floors. The app reveals model geometry by floor; upload unit IDs and indoor/outdoor areas in the CSV template. Unit boundaries are not inferred from the model.')}
      </p>
      {pack.models
        .filter((m) => m.target.kind === 'type')
        .map((m) => (
          <div key={`type-${m.target.kind === 'type' ? m.target.type : ''}`} className="flex items-center gap-3 rounded-2xl bg-emerald-50 px-4 py-3 text-sm font-semibold text-emerald-800">
            <Box size={16} /> {t('Every {type} uses {file}', { type: t(BUILDINGS[(m.target as { type: Building['type'] }).type].label), file: pack.assets[m.asset]?.name ?? '' })}
            <button onClick={() => commit(pack.models.filter((x) => x !== m))} className="btn-ghost ms-auto h-8 w-8 text-emerald-700" aria-label={t('Remove')}>
              <Trash2 size={15} />
            </button>
          </div>
        ))}
      {buildings.map((b) => {
        const m = pack.models.find((x) => sameTarget(x, b))
        const info = report[b.id]
        return (
          <Section
            key={b.id}
            title={buildingName(b, lang)}
            hint={t(BUILDINGS[b.type].label)}
            right={
              <FilePick accept=".glb,.gltf,model/gltf-binary" onFile={(f) => upload(b, f)} className="btn-ghost h-10 px-3 text-sm ring-1 ring-black/10" testId={`model-input-${b.id}`}>
                <Upload size={16} /> {busy === b.id ? t('Reading…') : m ? t('Replace model') : t('Upload model')}
              </FilePick>
            }
          >
            {info && 'error' in info && <p className="rounded-xl bg-red-50 p-2.5 text-sm font-semibold text-red-700">{t('This file could not be read as a 3D model.')} ({info.error})</p>}
            {m && (
              <div className="grid gap-2.5">
                <p className="text-sm font-semibold text-stone-600" data-testid={`model-file-${b.id}`}>
                  <Box size={14} className="me-1 inline text-brand" /> {pack.assets[m.asset]?.name} · {kb(pack.assets[m.asset]?.size ?? 0)}
                  {info && 'stats' in info && ` · ${info.stats.triangles.toLocaleString('en-US')} ${t('triangles')} · ${info.stats.size.map((v) => v.toFixed(0)).join(' × ')}`}
                </p>
                {info && 'warnings' in info &&
                  info.warnings.map((w) => (
                    <p key={w} className="flex items-start gap-1.5 rounded-lg bg-amber-50 p-2 text-xs font-semibold text-amber-800">
                      <AlertTriangle size={13} className="mt-0.5 shrink-0" /> {t(w, { n: info.stats.triangles.toLocaleString('en-US') })}
                    </p>
                  ))}
                <div className="flex flex-wrap items-center gap-2">
                  <div className="flex rounded-lg bg-stone-900/5 p-0.5 text-xs font-bold">
                    {(['plot', 'metres'] as const).map((fit) => (
                      <button key={fit} onClick={() => edit(b, { fit })} className={`rounded-md px-2.5 py-1.5 ${m.fit === fit ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500'}`}>
                        {t(fit === 'plot' ? 'Fit the plot' : 'Real size (metres)')}
                      </button>
                    ))}
                  </div>
                  <button onClick={() => edit(b, { rot: m.rot - Math.PI / 2 })} className="btn-ghost h-9 w-9 ring-1 ring-black/10" aria-label={t('Rotate left')}>
                    <RotateCcw size={15} />
                  </button>
                  <button onClick={() => edit(b, { rot: m.rot + Math.PI / 2 })} className="btn-ghost h-9 w-9 ring-1 ring-black/10" aria-label={t('Rotate right')}>
                    <RotateCw size={15} />
                  </button>
                  <button onClick={() => remove(b)} className="btn-ghost ms-auto h-9 w-9 text-stone-400 hover:text-red-500" aria-label={t('Remove')}>
                    <Trash2 size={15} />
                  </button>
                </div>
                <label className="grid grid-cols-[6rem_1fr_3rem] items-center gap-2 text-xs font-bold text-stone-500">
                  {t('Rotation')}
                  <input type="range" min={-180} max={180} step={1} value={Math.round(((((m.rot * 180) / Math.PI + 180) % 360) + 360) % 360 - 180)} onChange={(e) => edit(b, { rot: (Number(e.target.value) * Math.PI) / 180 })} className="accent-[var(--brand)]" />
                  <span className="tabular-nums">{Math.round(((((m.rot * 180) / Math.PI + 180) % 360) + 360) % 360 - 180)}°</span>
                </label>
                <label className="grid grid-cols-[6rem_1fr_3rem] items-center gap-2 text-xs font-bold text-stone-500">
                  {t('Size')}
                  <input type="range" min={0.25} max={3} step={0.01} value={m.scale} onChange={(e) => edit(b, { scale: Number(e.target.value) })} className="accent-[var(--brand)]" />
                  <span className="tabular-nums">{Math.round(m.scale * 100)}%</span>
                </label>
                <label className="grid grid-cols-[6rem_1fr_3rem] items-center gap-2 text-xs font-bold text-stone-500">
                  {t('Height')}
                  <input type="range" min={-0.5} max={0.5} step={0.01} value={m.y} onChange={(e) => edit(b, { y: Number(e.target.value) })} className="accent-[var(--brand)]" />
                  <span className="tabular-nums">{(m.y * 10).toFixed(1)} m</span>
                </label>
                <button onClick={() => forAll(b, m)} className="btn-ghost h-9 justify-start px-2 text-xs text-brand">
                  {t('Use this model for every {type}', { type: t(BUILDINGS[b.type].label) })}
                </button>
              </div>
            )}
          </Section>
        )
      })}
    </div>
  )
}
