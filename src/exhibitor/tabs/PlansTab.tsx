import { Box, ImagePlus, PenTool, Trash2 } from 'lucide-react'
import { lazy, Suspense, useMemo, useState } from 'react'
import { createPortal } from 'react-dom'
import { useT } from '../../i18n'
import { inventoryFor, KIND_LABEL, type Unit } from '../../lib/inventory'
import type { UnitKind } from '../../lib/plans'
import { useStore } from '../../store/useStore'
import { layoutKey } from '../pack'
import { runtime } from '../runtime'
import { useStudio } from '../studioState'
import { FilePick, Section } from '../ui'

const PlanTracer = lazy(() => import('../PlanTracer'))

const STYLE_LABEL = { tower: 'Tower', midrise: 'Mid-Rise', villa: 'Villa Block' } as const
const LEVELS = ['Ground floor', 'First floor', 'Roof']

interface LayoutInfo {
  style: 'tower' | 'midrise' | 'villa'
  kind: UnitKind
  sample: Unit
}

/** Architect's floor plans per home layout, and tracing them into walkable 3D. */
export function PlansTab() {
  const t = useT()
  const pack = useStudio((s) => s.pack)!
  const update = useStudio((s) => s.update)
  const buildings = useStore((s) => s.layout.buildings)
  const [tracing, setTracing] = useState<LayoutInfo | null>(null)

  const layouts = useMemo(() => {
    const seen = new Map<string, LayoutInfo>()
    for (const b of buildings) {
      const inv = inventoryFor(b)
      if (!inv) continue
      for (const u of inv.units) if (!seen.has(layoutKey(inv.style, u.kind))) seen.set(layoutKey(inv.style, u.kind), { style: inv.style, kind: u.kind, sample: u })
    }
    return [...seen.values()].sort((a, b) => a.style.localeCompare(b.style) || a.kind.localeCompare(b.kind))
  }, [buildings])

  const setImage = async (key: string, f: File) => {
    const id = await useStudio.getState().addAsset(f, f.name)
    runtime.planImages.set(key, runtime.assetUrls.get(id)!)
    update((p) => ({ ...p, planImages: { ...p.planImages, [key]: id } }))
  }
  const removeImage = (key: string) => update((p) => {
    const planImages = { ...p.planImages }
    delete planImages[key]
    return { ...p, planImages }
  })

  const slot = (key: string, label?: string) => {
    const id = pack.planImages[key]
    const url = id ? runtime.assetUrls.get(id) : undefined
    return (
      <div key={key} className="min-w-0">
        {label && <p className="mb-1 text-xs font-bold text-stone-500">{label}</p>}
        <div className="relative grid aspect-[4/3] place-items-center overflow-hidden rounded-xl bg-stone-900/[0.04] ring-1 ring-black/5">
          {url ? <img src={url} alt="" className="h-full w-full object-contain" /> : <ImagePlus className="text-stone-300" size={28} />}
        </div>
        <div className="mt-1.5 flex gap-1">
          <FilePick accept="image/png,image/jpeg,image/webp,image/svg+xml" onFile={(f) => setImage(key, f)} className="btn-ghost h-9 flex-1 text-xs ring-1 ring-black/10" testId={`plan-input-${key}`}>
            {url ? t('Replace') : t('Upload plan')}
          </FilePick>
          {url && (
            <button onClick={() => removeImage(key)} className="btn-ghost h-9 w-9 text-stone-400 hover:text-red-500" aria-label={t('Remove')}>
              <Trash2 size={15} />
            </button>
          )}
        </div>
      </div>
    )
  }

  return (
    <div className="grid gap-3">
      <p className="rounded-2xl bg-brand/8 px-4 py-3 text-sm leading-relaxed text-stone-700">
        {t('Upload one image per home layout (PNG or JPG, exported from the PDF), cropped to the outline of the home with the windows at the top. Visitors see it on the home card. Trace it to turn it into the walkable 3D home.')}
      </p>
      {layouts.map((l) => {
        const key = layoutKey(l.style, l.kind)
        const traced = !!pack.tracedPlans[key]
        return (
          <Section
            key={key}
            title={`${t(STYLE_LABEL[l.style])} · ${t(KIND_LABEL[l.kind])}`}
            hint={l.style === 'villa' ? t('One image per floor.') : t('{w} × {d} m in this building', { w: l.sample.frame.W.toFixed(1), d: l.sample.frame.D.toFixed(1) })}
            right={
              traced ? (
                <span className="flex items-center gap-1 rounded-full bg-emerald-500/12 px-2.5 py-1 text-xs font-bold text-emerald-700">
                  <Box size={13} /> {t('3D from your plan')}
                </span>
              ) : (
                <span className="rounded-full bg-stone-900/5 px-2.5 py-1 text-xs font-bold text-stone-500">{t('3D: standard layout')}</span>
              )
            }
          >
            <div className={`grid gap-3 ${l.style === 'villa' ? 'grid-cols-3' : 'grid-cols-2'}`}>
              {l.style === 'villa' ? LEVELS.map((lv, i) => slot(layoutKey(l.style, l.kind, i), t(lv))) : slot(key)}
              {l.style !== 'villa' && (
                <div className="flex flex-col justify-center gap-2">
                  <button onClick={() => setTracing(l)} className="btn-brand h-11 px-3 text-sm" data-testid={`trace-${key}`}>
                    <PenTool size={16} /> {traced ? t('Edit the 3D trace') : t('Trace for 3D')}
                  </button>
                  {traced && (
                    <button
                      onClick={() =>
                        update((p) => {
                          const tracedPlans = { ...p.tracedPlans }
                          delete tracedPlans[key]
                          return { ...p, tracedPlans }
                        })
                      }
                      className="btn-ghost h-9 text-xs text-stone-500"
                    >
                      {t('Back to the standard layout')}
                    </button>
                  )}
                </div>
              )}
            </div>
          </Section>
        )
      })}
      {tracing &&
        // full screen, outside the studio drawer (its slide-in transform would trap a fixed overlay)
        createPortal(
        <Suspense fallback={null}>
          <PlanTracer
            title={`${t(STYLE_LABEL[tracing.style])} · ${t(KIND_LABEL[tracing.kind])}`}
            kind={tracing.kind}
            sample={tracing.sample}
            image={(() => {
              const id = pack.planImages[layoutKey(tracing.style, tracing.kind)]
              return id ? runtime.assetUrls.get(id) : undefined
            })()}
            initial={pack.tracedPlans[layoutKey(tracing.style, tracing.kind)]}
            onClose={() => setTracing(null)}
            onSave={(trace) => {
              update((p) => ({ ...p, tracedPlans: { ...p.tracedPlans, [layoutKey(tracing.style, tracing.kind)]: trace } }))
              setTracing(null)
            }}
          />
        </Suspense>,
          document.body,
        )}
    </div>
  )
}
