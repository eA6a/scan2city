import { useStore } from '../store/useStore'
import { PREVIEW_CREDIT } from '../scene/preview'
import { STREET_CREDIT } from '../scene/streetKit'
import { FACADE_CREDIT } from '../mpt/facade'

const KEYS = {
  ar: [
    ['سحب يسار', 'تحريك'],
    ['سحب يمين', 'تدوير وإمالة'],
    ['العجلة', 'تقريب'],
    ['W A S D', 'تنقّل'],
    ['Q / E', 'استدارة 45°'],
    ['R / F', 'إمالة'],
    ['Home', 'البداية'],
  ],
  en: [
    ['Left drag', 'Pan'],
    ['Right drag', 'Rotate & tilt'],
    ['Wheel', 'Zoom'],
    ['W A S D', 'Move'],
    ['Q / E', 'Turn 45°'],
    ['R / F', 'Tilt'],
    ['Home', 'Reset'],
  ],
}

/** Controls card and data credit over a streamed tileset (city-builder camera). */
export function CityHud() {
  const lang = useStore((s) => s.lang)
  const keys = lang === 'ar' ? KEYS.ar : KEYS.en
  return (
    <div className="pointer-events-none absolute inset-0 flex flex-col justify-end p-4 text-xs" data-hud>
      <div className="flex items-end justify-between gap-3">
        <div className="grid grid-cols-[auto_auto] gap-x-3 gap-y-1 rounded-xl bg-stone-900/70 px-3.5 py-3 text-white shadow-lg backdrop-blur">
          {keys.map(([k, v]) => (
            <div key={k} className="contents">
              <kbd className="rounded bg-white/15 px-1.5 py-0.5 font-mono text-[11px]">{k}</kbd>
              <span className="self-center opacity-90">{v}</span>
            </div>
          ))}
        </div>
        <div className="rounded-md bg-white/75 px-2 py-1 text-[11px] text-stone-700 backdrop-blur" dir="ltr">
          {PREVIEW_CREDIT} · {FACADE_CREDIT} · {STREET_CREDIT}
        </div>
      </div>
    </div>
  )
}
