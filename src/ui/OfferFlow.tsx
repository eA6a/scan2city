import { AnimatePresence, motion } from 'framer-motion'
import { ArrowRight, Check, FileText, Handshake, MapPin, Printer, X } from 'lucide-react'
import { useState, type FormEvent, type ReactNode } from 'react'
import { PACKAGES, seller, TIMELINES } from '../config/offer'
import { isEmail } from '../lib/leads'
import { BUILDINGS } from '../lib/buildings'
import { GRID_CELLS } from '../lib/osm'
import { totalUnits } from '../lib/grid'
import type { Offer } from '../lib/types'
import { captureScene } from '../scene/capture'
import { useStore } from '../store/useStore'
import { useT } from '../i18n'

const makeRef = () => `OFR-${new Date().toISOString().slice(2, 10).replace(/-/g, '')}-${Math.random().toString(36).slice(2, 6).toUpperCase()}`
const sar = (n: number) => `SAR ${n.toLocaleString('en-US')}`

/** Exhibitor-facing: "Get this for your project" -> generated one-page proposal they can save as PDF. */
export function OfferFlow({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [result, setResult] = useState<{ offer: Offer; image: string } | null>(null)
  const close = () => {
    setResult(null)
    onClose()
  }
  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="absolute inset-0 z-50 overflow-auto bg-stone-900/35 backdrop-blur-sm print:static print:bg-white print:backdrop-blur-none"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onPointerDown={(e) => e.target === e.currentTarget && !result && close()}
        >
          <div className="flex min-h-full items-start justify-center p-4 sm:p-8 print:block print:p-0">
            {result ? <Proposal offer={result.offer} image={result.image} onClose={close} /> : <OfferForm onDone={setResult} onClose={close} />}
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

function OfferForm({ onDone, onClose }: { onDone: (r: { offer: Offer; image: string }) => void; onClose: () => void }) {
  const t = useT()
  const site = useStore((s) => s.site)
  const [f, setF] = useState({
    company: '',
    contact: '',
    email: '',
    phone: '',
    project: '',
    packageId: 'real-site',
    timeline: TIMELINES[1],
    notes: '',
  })
  const [consent, setConsent] = useState(false)
  const [tried, setTried] = useState(false)
  const set = (k: keyof typeof f) => (v: string) => setF((s) => ({ ...s, [k]: v }))
  const valid = f.company.trim() && f.contact.trim() && isEmail(f.email) && consent

  const submit = (e: FormEvent) => {
    e.preventDefault()
    setTried(true)
    if (!valid) return
    const s = useStore.getState()
    const image = captureScene(1600, 0.9)
    const offer: Offer = {
      id: crypto.randomUUID(),
      ref: makeRef(),
      company: f.company.trim(),
      contact: f.contact.trim(),
      email: f.email.trim(),
      phone: f.phone.trim(),
      project: f.project.trim() || t('{name} master plan', { name: f.company.trim() }),
      location: s.site ? s.site.area : t('Concept site'),
      packageId: f.packageId,
      timeline: f.timeline,
      notes: f.notes.trim(),
      residences: totalUnits(s.layout.buildings),
      buildings: s.layout.buildings.filter((b) => BUILDINGS[b.type].kind === 'home').length,
      createdAt: new Date().toISOString(),
      thumb: captureScene(360, 0.7),
    }
    s.addOffer(offer)
    onDone({ offer, image })
  }

  const err = (bad: boolean) => (tried && bad ? 'ring-red-400' : 'ring-transparent focus:ring-brand')
  const input = 'h-12 w-full rounded-xl bg-stone-900/[0.04] px-3.5 font-semibold text-stone-900 ring-2 outline-none placeholder:font-medium placeholder:text-stone-400 focus:bg-white'

  return (
    <motion.form
      onSubmit={submit}
      noValidate
      initial={{ y: 30, scale: 0.97 }}
      animate={{ y: 0, scale: 1 }}
      transition={{ type: 'spring', stiffness: 420, damping: 34 }}
      className="card w-full max-w-2xl rounded-3xl bg-white"
    >
      <div className="flex items-center gap-3 border-b border-stone-900/5 px-6 py-5">
        <div className="grid h-11 w-11 place-items-center rounded-xl bg-brand/12 text-brand">
          <Handshake size={22} />
        </div>
        <div className="flex-1">
          <h2 className="text-xl font-extrabold text-stone-900">{t('Get this for your project')}</h2>
          <p className="text-sm text-stone-500">
            {site ? <>{t('Plan on')} <b className="text-stone-700">{site.area}</b> · </> : null}{t('we’ll generate a proposal right now.')}
          </p>
        </div>
        <button type="button" onClick={onClose} className="btn-ghost h-10 w-10 rounded-full" aria-label={t('Close')}>
          <X size={20} />
        </button>
      </div>

      <div className="grid gap-3 px-6 py-5 sm:grid-cols-2">
        <Field label={t('Company *')}>
          <input className={`${input} ${err(!f.company.trim())}`} value={f.company} onChange={(e) => set('company')(e.target.value)} placeholder={t('Developer or brokerage')} autoComplete="organization" />
        </Field>
        <Field label={t('Your name *')}>
          <input className={`${input} ${err(!f.contact.trim())}`} value={f.contact} onChange={(e) => set('contact')(e.target.value)} placeholder={t('Full name')} autoComplete="name" />
        </Field>
        <Field label={t('Work email *')}>
          <input className={`${input} ${err(!isEmail(f.email))}`} type="email" dir="ltr" inputMode="email" value={f.email} onChange={(e) => set('email')(e.target.value)} placeholder="name@company.com" autoComplete="email" />
        </Field>
        <Field label={t('Mobile')}>
          <input className={`${input} ring-transparent focus:ring-brand`} type="tel" dir="ltr" inputMode="tel" value={f.phone} onChange={(e) => set('phone')(e.target.value)} placeholder="+966 5x xxx xxxx" autoComplete="tel" />
        </Field>
        <div className="sm:col-span-2">
          <Field label={t('Project')}>
            <input className={`${input} ring-transparent focus:ring-brand`} value={f.project} onChange={(e) => set('project')(e.target.value)} placeholder={t('Project name (optional)')} />
          </Field>
        </div>
      </div>

      <div className="px-6">
        <p className="text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase">{t('Package')}</p>
        <div className="mt-2 grid gap-2 sm:grid-cols-3">
          {PACKAGES.map((p) => {
            const active = f.packageId === p.id
            return (
              <button
                type="button"
                key={p.id}
                onClick={() => set('packageId')(p.id)}
                className={`relative rounded-2xl p-3.5 text-start ring-2 transition ${active ? 'bg-brand/8 ring-brand' : 'ring-stone-900/5 hover:bg-stone-900/[0.03]'}`}
              >
                {active && <Check size={16} className="absolute top-3 end-3 text-brand" />}
                <p className="font-extrabold text-stone-900">{t(p.name)}</p>
                <p className="mt-0.5 text-xs leading-snug text-stone-500">{t(p.tagline)}</p>
                <p className="mt-2 text-xs font-bold text-stone-400">{t(p.timeline)}</p>
              </button>
            )
          })}
        </div>

        <p className="mt-4 text-[11px] font-bold tracking-[0.14em] text-stone-400 uppercase">{t('When do you need it?')}</p>
        <div className="mt-2 flex flex-wrap gap-2">
          {TIMELINES.map((tl) => (
            <button
              type="button"
              key={tl}
              onClick={() => set('timeline')(tl)}
              className={`rounded-full px-3.5 py-1.5 text-sm font-semibold ring-1 transition ${f.timeline === tl ? 'bg-stone-900 text-white ring-stone-900' : 'text-stone-600 ring-stone-900/10 hover:bg-stone-900/[0.03]'}`}
            >
              {t(tl)}
            </button>
          ))}
        </div>

        <textarea
          value={f.notes}
          onChange={(e) => set('notes')(e.target.value)}
          placeholder={t('Anything we should know? Plot size, number of units, launch date… (optional)')}
          rows={2}
          className="mt-4 w-full resize-none rounded-xl bg-stone-900/[0.04] px-3.5 py-3 font-medium text-stone-900 ring-2 ring-transparent outline-none placeholder:text-stone-400 focus:bg-white focus:ring-brand"
        />

        <label className={`mt-2 flex cursor-pointer items-start gap-2.5 rounded-xl p-2 text-sm ${tried && !consent ? 'bg-red-50 text-red-600' : 'text-stone-600'}`}>
          <input type="checkbox" checked={consent} onChange={(e) => setConsent(e.target.checked)} className="mt-0.5 h-4 w-4 accent-[var(--brand)]" />
          <span>{t('I agree that {seller} may store these details and contact me about this proposal. I can withdraw this at any time.', { seller: seller.name })}</span>
        </label>
      </div>

      <div className="flex items-center gap-3 border-t border-stone-900/5 px-6 py-4">
        {tried && !valid && <p className="text-sm font-medium text-red-500">{t('Company, name, a valid email and consent are needed.')}</p>}
        <button type="submit" className="btn-brand ms-auto h-12 px-5 text-base">
          {t('Generate proposal')} <ArrowRight size={18} className="rtl:rotate-180" />
        </button>
      </div>
    </motion.form>
  )
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-xs font-bold text-stone-500">{label}</span>
      {children}
    </label>
  )
}

function Proposal({ offer, image, onClose }: { offer: Offer; image: string; onClose: () => void }) {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const site = useStore((s) => s.site)
  const pkg = PACKAGES.find((p) => p.id === offer.packageId) ?? PACKAGES[0]
  const cell = site?.cellMeters ?? 10
  const plotM2 = (GRID_CELLS * cell) ** 2
  const date = new Date(offer.createdAt).toLocaleDateString(lang === 'ar' ? 'ar-SA-u-nu-latn-ca-gregory' : 'en-GB', { day: 'numeric', month: 'long', year: 'numeric' })
  const contactBits = [seller.contactName, seller.email, seller.phone, seller.website].filter(Boolean)

  return (
    <motion.div initial={{ y: 30, opacity: 0 }} animate={{ y: 0, opacity: 1 }} className="w-full max-w-[52rem] print:max-w-none">
      <div className="no-print mb-3 flex items-center gap-2">
        <p className="flex items-center gap-2 rounded-full bg-emerald-500 px-3.5 py-1.5 text-sm font-bold text-white shadow-lg">
          <Check size={16} strokeWidth={3} /> {t('Proposal {ref} saved', { ref: offer.ref })}
        </p>
        <button onClick={() => window.print()} className="btn-brand ms-auto h-11 px-4 text-sm">
          <Printer size={17} /> {t('Download PDF')}
        </button>
        <button onClick={onClose} className="btn h-11 bg-white px-4 text-sm text-stone-800 shadow-sm ring-1 ring-black/5">
          {t('Done')}
        </button>
      </div>

      <article id="proposal" className="overflow-hidden rounded-3xl bg-white text-stone-900 shadow-2xl print:rounded-none print:shadow-none">
        <header className="flex items-start justify-between gap-6 px-10 pt-9">
          <div>
            <p className="flex items-center gap-2 text-sm font-extrabold tracking-tight text-brand">
              <FileText size={16} /> {seller.name}
            </p>
            <p className="mt-0.5 text-xs text-stone-400">{t(seller.tagline)}</p>
          </div>
          <div className="text-end text-xs text-stone-400">
            <p className="font-bold text-stone-600">{t('Proposal {ref}', { ref: offer.ref })}</p>
            <p>{date}</p>
          </div>
        </header>

        <div className="px-10 pt-7">
          <p className="text-sm font-semibold text-stone-500">
            {t('Prepared for')} <span className="text-stone-800">{offer.company}</span> · {offer.contact}
          </p>
          <h1 className="mt-1 text-4xl font-extrabold tracking-tight">{offer.project}</h1>
          <p className="mt-1.5 flex items-center gap-1.5 text-stone-500">
            <MapPin size={16} className="text-brand" /> {offer.location}
          </p>
        </div>

        {image && (
          <div className="px-10 pt-6">
            <img src={image} alt={t('Master plan preview')} className="aspect-[16/8] w-full rounded-2xl object-cover" />
          </div>
        )}

        <div className="grid grid-cols-4 gap-3 px-10 pt-5">
          <Fact value={offer.residences.toLocaleString('en-US')} label={t('Residences')} />
          <Fact value={String(offer.buildings)} label={t('Buildings')} />
          <Fact value={plotM2 >= 10000 ? `${(plotM2 / 10000).toFixed(1)} ${t('ha')}` : `${plotM2.toLocaleString('en-US')} ${t('m²')}`} label={t('Plot shown')} />
          <Fact value={site ? t('{n} nearby', { n: site.pois.length }) : t('Concept')} label={t(site ? 'Landmarks' : 'Site')} />
        </div>

        <div className="mx-10 mt-6 rounded-2xl bg-stone-900/[0.035] p-6">
          <div className="flex items-start justify-between gap-6">
            <div>
              <p className="text-xs font-extrabold tracking-[0.14em] text-brand uppercase">{t('Recommended package')}</p>
              <h2 className="mt-1 text-2xl font-extrabold">{t(pkg.name)}</h2>
              <p className="text-stone-500">{t(pkg.tagline)}</p>
            </div>
            <div className="text-end">
              <p className="text-xs font-bold tracking-[0.12em] text-stone-400 uppercase">{t('Investment')}</p>
              <p className="text-2xl font-extrabold">{pkg.priceSar ? sar(pkg.priceSar) : t('Custom quote')}</p>
              <p className="text-sm text-stone-500">{t(pkg.timeline)}</p>
            </div>
          </div>
          <ul className="mt-4 grid gap-1.5 sm:grid-cols-2">
            {pkg.includes.map((item) => (
              <li key={item} className="flex items-start gap-2 text-sm text-stone-700">
                <Check size={16} className="mt-0.5 shrink-0 text-emerald-600" strokeWidth={3} /> {t(item)}
              </li>
            ))}
          </ul>
        </div>

        <div className="grid grid-cols-3 gap-4 px-10 pt-6 pb-2 text-sm">
          {[
            [t('Share your plot'), t('Location pin, architect files and unit list.')],
            [t('We build it'), t('{t} to a branded, touch-ready master plan.', { t: t(pkg.timeline) })],
            [t('Go live'), offer.timeline === 'Next event' ? t('Ready for your next event.') : t('Target: {t}.', { t: lang === 'ar' ? t(offer.timeline) : offer.timeline.toLowerCase() })],
          ].map(([title, d], i) => (
            <div key={title}>
              <p className="font-extrabold">
                <span className="me-1.5 inline-grid h-6 w-6 place-items-center rounded-full bg-brand text-xs text-brand-ink">{i + 1}</span>
                {title}
              </p>
              <p className="mt-1 text-stone-500">{d}</p>
            </div>
          ))}
        </div>

        {offer.notes && (
          <p className="mx-10 mt-4 rounded-xl border border-stone-900/10 px-4 py-3 text-sm text-stone-600">
            <b className="text-stone-800">{t('Your notes:')}</b> {offer.notes}
          </p>
        )}

        <footer className="mt-6 flex items-center justify-between gap-4 border-t border-stone-900/5 px-10 py-5 text-xs text-stone-400">
          <p>{contactBits.length ? contactBits.join(' · ') : t('{seller} · prepared live at {where}', { seller: seller.name, where: seller.preparedAt })}</p>
          {site && <p>{t('Map data © OpenStreetMap contributors')}</p>}
        </footer>
      </article>
    </motion.div>
  )
}

function Fact({ value, label }: { value: string; label: string }) {
  return (
    <div className="rounded-2xl bg-stone-900/[0.035] px-4 py-3">
      <p className="text-xl font-extrabold tabular-nums">{value}</p>
      <p className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">{label}</p>
    </div>
  )
}
