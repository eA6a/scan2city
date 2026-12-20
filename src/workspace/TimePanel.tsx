/** Time of day and weather controls, shared by the 3D and map views. */
import { Cloud, CloudFog, CloudRain, Pause, Play, Snowflake, Sun, SunMoon, X } from 'lucide-react'
import { useEffect, type ReactNode } from 'react'

import { useSkyDerived } from '../scene/skyDerived'
import { useStore } from '../store/useStore'
import { useSky, WEATHERS, type Weather } from './sky'

const STR = {
  en: { title: 'Time & weather', live: 'Simulate', hour: 'Time', date: 'Date', tz: 'UTC offset', sun: 'Sun', below: 'below horizon', play: 'Play day', weather: { clear: 'Clear', cloudy: 'Cloudy', fog: 'Fog', rain: 'Rain', snow: 'Snow' } as Record<Weather, string>, now: 'Now', toggle: 'Time & weather', close: 'Close', az: 'az', el: 'el' },
  ar: { title: 'الوقت والطقس', live: 'محاكاة', hour: 'الساعة', date: 'التاريخ', tz: 'فرق التوقيت', sun: 'الشمس', below: 'تحت الأفق', play: 'تشغيل اليوم', weather: { clear: 'صافٍ', cloudy: 'غائم', fog: 'ضباب', rain: 'مطر', snow: 'ثلج' } as Record<Weather, string>, now: 'الآن', toggle: 'الوقت والطقس', close: 'إغلاق', az: 'السمت', el: 'الارتفاع' },
}

const ICON: Record<Weather, ReactNode> = { clear: <Sun size={14} />, cloudy: <Cloud size={14} />, fog: <CloudFog size={14} />, rain: <CloudRain size={14} />, snow: <Snowflake size={14} /> }

const glass = 'pointer-events-auto rounded-2xl bg-white/85 text-stone-800 shadow-lg ring-1 ring-black/5 backdrop-blur'
const hhmm = (h: number) => `${String(Math.floor(h) % 24).padStart(2, '0')}:${String(Math.floor((h % 1) * 60)).padStart(2, '0')}`

/** The top-bar button that opens the panel (and switches the simulation on). */
export function TimeToggle() {
  const t = STR[useStore((s) => s.lang)]
  const { open, enabled, set } = useSky()
  return (
    <button
      onClick={() => set(open ? { open: false } : { open: true, enabled: true })}
      className={`flex items-center gap-1.5 rounded-lg px-2.5 py-1.5 text-xs ${enabled ? 'bg-amber-100 text-amber-800' : 'text-stone-700 hover:bg-stone-900/5'}`}
      aria-label={t.toggle}
      title={t.toggle}
      data-time-toggle
    >
      <SunMoon size={15} />
    </button>
  )
}

export function TimePanel() {
  const t = STR[useStore((s) => s.lang)]
  const k = useSky()
  const sky = useSkyDerived()

  useEffect(() => {
    if (!k.playing) return
    const id = setInterval(() => {
      const s = useSky.getState()
      s.set({ hour: (s.hour + 0.1) % 24 })
    }, 100)
    return () => clearInterval(id)
  }, [k.playing])

  if (!k.open) return null
  return (
    <div className={`${glass} flex w-72 flex-col gap-2.5 p-3 text-xs`} data-time-panel>
      <div className="flex items-center gap-2">
        <SunMoon size={15} className="text-amber-500" />
        <span className="text-sm font-bold">{t.title}</span>
        <label className="ms-auto flex items-center gap-1 text-[11px]">
          <input type="checkbox" checked={k.enabled} onChange={(e) => k.set({ enabled: e.target.checked, playing: e.target.checked && k.playing })} data-time-enabled />
          {t.live}
        </label>
        <button onClick={() => k.set({ open: false })} className="rounded-full p-1 hover:bg-stone-100" aria-label={t.close} title={t.close}>
          <X size={14} />
        </button>
      </div>
      <fieldset disabled={!k.enabled} className="flex flex-col gap-2.5 disabled:opacity-50">
        <label className="flex flex-col gap-1">
          <span className="flex justify-between">
            {t.hour}
            <span className="font-mono" dir="ltr" data-time-value>
              {hhmm(k.hour)}
            </span>
          </span>
          <div className="flex items-center gap-2" dir="ltr">
            <button className="rounded-lg bg-stone-100 p-1.5 hover:bg-stone-200" onClick={() => k.set({ playing: !k.playing })} aria-label={t.play} title={t.play}>
              {k.playing ? <Pause size={13} /> : <Play size={13} />}
            </button>
            <input className="flex-1 accent-amber-500" type="range" min={0} max={24} step={0.25} value={k.hour} onChange={(e) => k.set({ hour: Number(e.target.value), playing: false })} data-time-hour />
          </div>
        </label>
        <div className="flex items-center gap-2">
          <span>{t.date}</span>
          <input type="date" className="ms-auto rounded border px-1 py-0.5" value={k.date} onChange={(e) => e.target.value && k.set({ date: e.target.value })} />
          <button
            className="rounded bg-stone-100 px-1.5 py-0.5 hover:bg-stone-200"
            onClick={() => {
              const n = new Date()
              const local = new Date(n.getTime() + k.tz * 3600000)
              k.set({ date: local.toISOString().slice(0, 10), hour: local.getUTCHours() + local.getUTCMinutes() / 60, playing: false })
            }}
          >
            {t.now}
          </button>
        </div>
        <label className="flex items-center justify-between">
          {t.tz}
          <input type="number" className="w-16 rounded border px-1 py-0.5 text-end" dir="ltr" min={-12} max={14} step={1} value={k.tz} onChange={(e) => k.set({ tz: Number(e.target.value) })} />
        </label>
        <div className="grid grid-cols-5 gap-1" data-weather>
          {WEATHERS.map((w) => (
            <button
              key={w}
              onClick={() => k.set({ weather: w })}
              className={`flex flex-col items-center gap-0.5 rounded-lg py-1.5 text-[10px] ${k.weather === w ? 'bg-stone-800 text-white' : 'bg-stone-100 hover:bg-stone-200'}`}
              data-weather-option={w}
            >
              {ICON[w]}
              {t.weather[w]}
            </button>
          ))}
        </div>
        {sky && (
          <div className="font-mono text-[10px] text-stone-500" dir="ltr" data-sun>
            {t.sun}: {t.az} {sky.azimuth.toFixed(0)}° · {t.el} {sky.elevation.toFixed(1)}°{sky.elevation < 0 ? ` (${t.below})` : ''}
          </div>
        )}
      </fieldset>
    </div>
  )
}
