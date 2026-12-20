import { AnimatePresence, motion } from 'framer-motion'
import { ArrowLeft, ArrowRight, Check, Layers, Mail, X } from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'

import { branding } from '../config/branding'
import { BUILDINGS } from '../lib/buildings'
import { isResidential } from '../lib/inventory'
import { isEmail } from '../lib/leads'
import type { Building } from '../lib/types'
import { useStore } from '../store/useStore'
import { buildingName, translate, useLocal, useT } from '../i18n'
import { QrCode } from './QrCode'

const spring = { type: 'spring', stiffness: 420, damping: 36 } as const

/** Bottom sheet: unit card -> one-field lead form -> confetti + QR. */
export function ShowcaseSheet() {
  const mode = useStore((s) => s.mode)
  const selectedId = useStore((s) => s.selectedId)
  const building = useStore((s) => s.layout.buildings.find((b) => b.id === s.selectedId))
  const stage = useStore((s) => s.lead)
  const exploring = useStore((s) => s.explore !== null)
  const open = mode === 'showcase' && !!selectedId && !!building && !exploring

  return (
    <AnimatePresence>
      {open && building && (
        <motion.div
          key="sheet"
          initial={{ y: '110%' }}
          animate={{ y: 0 }}
          exit={{ y: '110%' }}
          transition={spring}
          className="pointer-events-none absolute inset-x-0 bottom-0 z-20 flex justify-center px-3 pb-3 sm:px-4 sm:pb-5"
        >
          <motion.div layout transition={spring} className="card pointer-events-auto w-full max-w-[34rem] overflow-hidden rounded-[28px] bg-white/95">
            <div className="mx-auto mt-2.5 h-1.5 w-10 rounded-full bg-stone-900/10" />
            <AnimatePresence mode="popLayout" initial={false}>
              {stage === null && <UnitCard key="card" b={building} />}
              {stage === 'form' && <LeadForm key="form" b={building} />}
              {stage === 'success' && <Success key="ok" />}
            </AnimatePresence>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

const fade = {
  initial: { opacity: 0, x: 24 },
  animate: { opacity: 1, x: 0 },
  exit: { opacity: 0, x: -24 },
  transition: { duration: 0.22 },
}

function UnitCard({ b }: { b: Building }) {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const def = BUILDINGS[b.type]
  const sold = b.status === 'sold'
  const amenity = def.kind === 'amenity'
  const soon = b.type === 'construction'
  const close = () => useStore.getState().select(null)
  const stats: { value: string; label: string }[] = amenity
    ? (def.facts ?? [
        { value: 'All residents', label: 'Access' },
        { value: '24/7', label: 'Open' },
      ])
    : [
        { value: String(def.units), label: 'Residences' },
        { value: t(def.bedrooms), label: 'Layouts' },
      ]

  return (
    <motion.div {...fade} className="px-6 pt-3 pb-6 sm:px-7">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-xs font-extrabold tracking-[0.16em] text-brand uppercase">{amenity ? t('Amenity · {label}', { label: t(def.label) }) : t(def.label)}</p>
          <h2 className="mt-1 text-3xl font-extrabold tracking-tight text-stone-900">{buildingName(b, lang)}</h2>
        </div>
        <button onClick={close} className="btn-ghost -mt-0.5 -me-2 h-11 w-11 rounded-full" aria-label={t('Close')}>
          <X size={22} />
        </button>
      </div>
      <p className="mt-2 text-[15px] leading-relaxed text-stone-500">{t(def.blurb)}</p>
      <div className="mt-5 grid grid-cols-3 gap-2.5">
        {stats.map((s) => (
          <div key={s.label} className="rounded-2xl bg-stone-900/[0.04] px-3.5 py-3">
            <p className="text-lg font-extrabold text-stone-900 tabular-nums">{t(s.value)}</p>
            <p className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">{t(s.label)}</p>
          </div>
        ))}
        <div className={`rounded-2xl px-3.5 py-3 ${sold ? 'bg-stone-900/[0.04]' : soon ? 'bg-amber-500/10' : 'bg-emerald-500/10'}`}>
          <p className={`flex items-center gap-1.5 text-lg font-extrabold ${sold ? 'text-stone-400' : soon ? 'text-amber-600' : 'text-emerald-600'}`}>
            {!sold && !soon && (
              <span className="relative flex h-2.5 w-2.5">
                <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-emerald-400 opacity-75" />
                <span className="relative inline-flex h-2.5 w-2.5 rounded-full bg-emerald-500" />
              </span>
            )}
            {t(amenity ? 'Open' : sold ? 'Sold out' : soon ? 'Coming soon' : 'Available')}
          </p>
          <p className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">{t('Status')}</p>
        </div>
      </div>
      {isResidential(b.type) ? (
        <div className="mt-5 grid grid-cols-[1fr_auto] gap-2.5">
          <button onClick={() => useStore.getState().openExplore(b.id)} className="btn-brand h-14 text-lg" data-testid="explore-inside">
            <Layers size={20} /> {t('Explore floors & homes')}
          </button>
          <button onClick={() => useStore.getState().openLead()} className="btn h-14 bg-stone-900 px-5 text-base text-white">
            {t('Register Interest')}
          </button>
        </div>
      ) : (
        <button onClick={() => useStore.getState().openLead()} className="btn-brand mt-5 h-14 w-full text-lg">
          {t('Register Interest')} <ArrowRight size={20} className="rtl:rotate-180" />
        </button>
      )}
      {sold && !amenity && <p className="mt-2.5 text-center text-sm text-stone-400">{t('Sold out — register to hear about resales and the next phase first.')}</p>}
    </motion.div>
  )
}

export function LeadForm({ b, label }: { b: Building; label?: string }) {
  const t = useT()
  const lang = useStore((s) => s.lang)
  const local = useLocal()
  const [email, setEmail] = useState('')
  const [name, setName] = useState('')
  const [touched, setTouched] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const valid = isEmail(email)

  useEffect(() => {
    const t = window.setTimeout(() => inputRef.current?.focus(), 250)
    return () => window.clearTimeout(t)
  }, [])

  const submit = (e: FormEvent) => {
    e.preventDefault()
    setTouched(true)
    if (valid) useStore.getState().submitLead(email, name)
  }

  return (
    <motion.form {...fade} onSubmit={submit} className="px-6 pt-3 pb-6 sm:px-7" noValidate>
      <div className="flex items-center gap-2">
        <button type="button" onClick={() => useStore.getState().closeLead()} className="btn-ghost -ms-2 h-10 w-10 rounded-full" aria-label={t('Back')}>
          <ArrowLeft size={20} className="rtl:rotate-180" />
        </button>
        <p className="text-xs font-extrabold tracking-[0.16em] text-brand uppercase">{label ?? buildingName(b, lang)}</p>
      </div>
      <h2 className="mt-1 text-2xl font-extrabold tracking-tight text-stone-900">{t('Get the brochure')}</h2>
      <p className="mt-1 text-[15px] text-stone-500">{t('Floor plans, prices and payment plans — straight to your inbox.')}</p>
      <label className="relative mt-5 block">
        <Mail size={20} className="pointer-events-none absolute top-1/2 start-4 -translate-y-1/2 text-stone-400" />
        <input
          ref={inputRef}
          type="email"
          dir="ltr"
          inputMode="email"
          autoComplete="email"
          autoCapitalize="off"
          spellCheck={false}
          placeholder="you@email.com"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          onBlur={() => email && setTouched(true)}
          className={`h-14 w-full rounded-2xl bg-stone-900/[0.04] pe-4 ps-12 text-lg font-semibold text-stone-900 ring-2 outline-none placeholder:font-medium placeholder:text-stone-400 focus:bg-white ${
            touched && !valid ? 'ring-red-400' : 'ring-transparent focus:ring-brand'
          }`}
          aria-invalid={touched && !valid}
        />
      </label>
      {touched && !valid && <p className="mt-1.5 ps-1 text-sm font-medium text-red-500">{t('Please enter a valid email address.')}</p>}
      <input
        type="text"
        autoComplete="name"
        placeholder={t('Your name (optional)')}
        value={name}
        onChange={(e) => setName(e.target.value)}
        className="mt-2.5 h-12 w-full rounded-2xl bg-stone-900/[0.04] px-4 text-base font-semibold text-stone-900 ring-2 ring-transparent outline-none placeholder:font-medium placeholder:text-stone-400 focus:bg-white focus:ring-brand"
      />
      <button type="submit" disabled={!email} className="btn-brand mt-4 h-14 w-full text-lg">
        {t('Send me the brochure')} <ArrowRight size={20} className="rtl:rotate-180" />
      </button>
      <p className="mt-3 text-center text-xs text-stone-400">{t('We’ll only use your email to share {project} updates.', { project: local(branding.projectName, branding.projectNameAr) })}</p>
    </motion.form>
  )
}

async function fireConfetti() {
  const { default: confetti } = await import('canvas-confetti')
  const colors = [branding.brandColor, '#f2c879', '#7fb69a', '#ffffff', '#e07a5f']
  const base = { colors, zIndex: 60, disableForReducedMotion: true, ticks: 260 }
  confetti({ ...base, particleCount: 90, spread: 75, startVelocity: 48, origin: { x: 0.5, y: 0.75 } })
  window.setTimeout(() => {
    confetti({ ...base, particleCount: 55, angle: 60, spread: 60, origin: { x: 0, y: 0.85 } })
    confetti({ ...base, particleCount: 55, angle: 120, spread: 60, origin: { x: 1, y: 0.85 } })
  }, 180)
}

export function Success() {
  const t = useT()
  const local = useLocal()
  const lang = useStore((s) => s.lang)
  const lead = useStore((s) => s.lastLead)
  useEffect(() => {
    void fireConfetti()
    // Kiosk hygiene: hand the screen back to the next visitor.
    const t = window.setTimeout(() => useStore.getState().select(null), 30000)
    return () => window.clearTimeout(t)
  }, [])
  const first = lead?.name.split(' ')[0]
  const qrText =
    branding.brochureUrl ||
    `${local(branding.projectName, branding.projectNameAr)} · ${local(branding.developer, branding.developerAr)} — ${translate(lang, 'brochure request confirmed for')} ${lead?.email ?? ''}`

  return (
    <motion.div {...fade} className="px-6 pt-4 pb-6 sm:px-7">
      <div className="flex items-center gap-4">
        <motion.div
          initial={{ scale: 0, rotate: -40 }}
          animate={{ scale: 1, rotate: 0 }}
          transition={{ type: 'spring', stiffness: 420, damping: 14, delay: 0.05 }}
          className="grid h-14 w-14 shrink-0 place-items-center rounded-full bg-emerald-500 text-white shadow-[0_10px_24px_-8px_rgb(16,185,129)]"
        >
          <Check size={30} strokeWidth={3} />
        </motion.div>
        <div className="min-w-0">
          <h2 className="text-2xl font-extrabold tracking-tight text-stone-900">{first ? t('Thank you, {name}!', { name: first }) : t('Thank you!')}</h2>
          <p className="truncate text-[15px] text-stone-500">
            {t('We’ll send you the brochure at')} <span className="font-semibold text-stone-700">{lead?.email}</span>
          </p>
        </div>
      </div>
      <div className="mt-5 flex items-center gap-5 rounded-3xl bg-stone-900/[0.04] p-4">
        <QrCode text={qrText} size={128} />
        <div className="min-w-0">
          <p className="text-xs font-extrabold tracking-[0.16em] text-brand uppercase">{t('Take it with you')}</p>
          <p className="mt-1 text-lg leading-snug font-extrabold text-stone-900">{t('Scan for the {project} brochure', { project: local(branding.projectName, branding.projectNameAr) })}</p>
          <p className="mt-1 text-sm text-stone-500">{t('Our team will be in touch within 24 hours.')}</p>
        </div>
      </div>
      <button onClick={() => useStore.getState().select(null)} className="btn mt-5 h-13 w-full bg-stone-900 py-3.5 text-lg text-white">
        {t('Done')}
      </button>
    </motion.div>
  )
}
