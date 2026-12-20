import { AnimatePresence, motion } from 'framer-motion'
import { Check, Globe, LoaderCircle, MapPin, Search, Waves, X } from 'lucide-react'
import { useState, type FormEvent, type ReactNode } from 'react'
import { SITE_PRESETS } from '../config/sites'
import { geocode, parseLatLon } from '../lib/osm'
import { useStore } from '../store/useStore'
import { useT } from '../i18n'

type Result = { lat: number; lon: number; name: string }

const shortName = (display: string) => display.split(',').slice(0, 2).join(',').trim()

/** Where the compound sits: fictional demo, a baked real site, or an exhibitor's own plot (live). */
export function SitePanel({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT()
  const site = useStore((s) => s.site)
  const status = useStore((s) => s.siteStatus)
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<Result[]>([])
  const [searching, setSearching] = useState(false)
  const [searchError, setSearchError] = useState<string | null>(null)
  const loading = status.state === 'loading'

  const loadPoint = async (lat: number, lon: number, name: string) => {
    const area = shortName(name)
    await useStore.getState().showLiveSite({ id: `live-${lat.toFixed(4)}-${lon.toFixed(4)}`, label: area, area, lat, lon })
    if (useStore.getState().siteStatus.state !== 'error') onClose()
  }

  const search = async (e: FormEvent) => {
    e.preventDefault()
    setSearchError(null)
    setResults([])
    const point = parseLatLon(query)
    if (point) {
      await loadPoint(point[0], point[1], `${point[0].toFixed(5)}, ${point[1].toFixed(5)}`)
      return
    }
    if (!query.trim()) return
    setSearching(true)
    try {
      const found = await geocode(query)
      if (!found.length) setSearchError(t('No places found. Try a district and city, e.g. “Al Narjis, Riyadh”.'))
      setResults(found)
    } catch (err) {
      setSearchError(t('{msg}. Check the internet connection, or paste coordinates instead.', { msg: (err as Error).message }))
    } finally {
      setSearching(false)
    }
  }

  const choosePreset = async (id: string) => {
    await useStore.getState().showPresetSite(id)
    if (useStore.getState().siteStatus.state !== 'error') onClose()
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="absolute inset-0 z-40 grid place-items-center bg-stone-900/30 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onPointerDown={(e) => e.target === e.currentTarget && !loading && onClose()}
        >
          <motion.div
            initial={{ y: 30, scale: 0.97 }}
            animate={{ y: 0, scale: 1 }}
            exit={{ y: 30, scale: 0.97 }}
            transition={{ type: 'spring', stiffness: 420, damping: 34 }}
            className="card flex max-h-[85vh] w-full max-w-xl flex-col overflow-hidden rounded-3xl bg-white"
          >
            <div className="flex items-center gap-3 border-b border-stone-900/5 px-6 py-5">
              <div className="grid h-11 w-11 place-items-center rounded-xl bg-brand/12 text-brand">
                <Globe size={22} />
              </div>
              <div className="flex-1">
                <h2 className="text-xl font-extrabold text-stone-900">{t('Site location')}</h2>
                <p className="text-sm text-stone-500">{t('Put the compound on real land, with the real neighbourhood around it.')}</p>
              </div>
              <button onClick={onClose} disabled={loading} className="btn-ghost h-10 w-10 rounded-full" aria-label="Close">
                <X size={20} />
              </button>
            </div>

            <div className="flex-1 overflow-auto px-6 py-5">
              <p className="text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase">{t('Exhibitor’s plot · needs internet')}</p>
              <form onSubmit={search} className="mt-2 flex gap-2">
                <label className="relative flex-1">
                  <Search size={18} className="pointer-events-none absolute top-1/2 start-3.5 -translate-y-1/2 text-stone-400" />
                  <input
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder={t('District, address, coordinates or Google Maps link')}
                    className="h-12 w-full rounded-xl bg-stone-900/[0.04] pe-3 ps-10 font-semibold text-stone-900 ring-2 ring-transparent outline-none placeholder:font-medium placeholder:text-stone-400 focus:bg-white focus:ring-brand"
                  />
                </label>
                <button type="submit" disabled={searching || loading || !query.trim()} className="btn-brand px-4">
                  {searching ? <LoaderCircle size={18} className="animate-spin" /> : t('Find')}
                </button>
              </form>
              {searchError && <p className="mt-2 text-sm font-medium text-red-500">{searchError}</p>}
              {results.length > 0 && (
                <ul className="mt-2 divide-y divide-stone-900/5 rounded-xl ring-1 ring-stone-900/5">
                  {results.map((r) => (
                    <li key={`${r.lat},${r.lon}`}>
                      <button
                        disabled={loading}
                        onClick={() => loadPoint(r.lat, r.lon, r.name)}
                        className="flex w-full items-start gap-2.5 px-3.5 py-2.5 text-start hover:bg-stone-900/[0.03]"
                      >
                        <MapPin size={16} className="mt-0.5 shrink-0 text-brand" />
                        <span className="text-sm text-stone-700">{r.name}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )}

              <p className="mt-6 text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase">{t('Ready offline')}</p>
              <div className="mt-2 grid gap-2">
                <SiteOption
                  icon={<Waves size={18} />}
                  title={t('Waterfront demo')}
                  subtitle={t('Fictional site by the sea')}
                  active={!site}
                  disabled={loading}
                  onClick={() => {
                    useStore.getState().showDemoSite()
                    onClose()
                  }}
                />
                {SITE_PRESETS.map((p) => (
                  <SiteOption
                    key={p.id}
                    icon={<MapPin size={18} />}
                    title={p.area}
                    subtitle={p.label}
                    active={site?.id === p.id}
                    disabled={loading}
                    onClick={() => choosePreset(p.id)}
                  />
                ))}
              </div>
            </div>

            {(loading || status.state === 'error') && (
              <div className={`flex items-center gap-2.5 border-t px-6 py-3.5 text-sm font-semibold ${status.state === 'error' ? 'border-red-100 bg-red-50 text-red-600' : 'border-stone-900/5 text-stone-600'}`}>
                {loading && <LoaderCircle size={16} className="animate-spin" />}
                {status.message}
              </div>
            )}
            <p className="border-t border-stone-900/5 px-6 py-2.5 text-[11px] text-stone-400">{t('Map data © OpenStreetMap contributors · search by Nominatim')}</p>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

function SiteOption(props: { icon: ReactNode; title: string; subtitle: string; active: boolean; disabled: boolean; onClick: () => void }) {
  return (
    <button
      onClick={props.onClick}
      disabled={props.disabled}
      className={`flex items-center gap-3 rounded-2xl px-4 py-3 text-start ring-2 transition ${props.active ? 'bg-brand/8 ring-brand' : 'ring-stone-900/5 hover:bg-stone-900/[0.03]'}`}
    >
      <span className={`grid h-9 w-9 place-items-center rounded-xl ${props.active ? 'bg-brand text-brand-ink' : 'bg-stone-900/5 text-stone-500'}`}>{props.icon}</span>
      <span className="flex-1">
        <span className="block font-bold text-stone-900">{props.title}</span>
        <span className="block text-sm text-stone-500">{props.subtitle}</span>
      </span>
      {props.active && <Check size={18} className="text-brand" />}
    </button>
  )
}
