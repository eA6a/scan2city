import { ImagePlus, Trash2 } from 'lucide-react'
import { useT } from '../../i18n'
import { inkFor } from '../../lib/color'
import { runtime } from '../runtime'
import { useStudio } from '../studioState'
import { Field, FilePick, inputCls, Section } from '../ui'

/** Project names, colour, logo and booth settings. */
export function BrandTab() {
  const t = useT()
  const pack = useStudio((s) => s.pack)!
  const update = useStudio((s) => s.update)
  const b = pack.brand
  const set = (patch: Partial<typeof b>) => update((p) => ({ ...p, brand: { ...p.brand, ...patch } }))
  const color = b.brandColor ?? '#C8734A'
  const logoUrl = pack.logoAsset ? runtime.assetUrls.get(pack.logoAsset) : null

  const text = (key: keyof typeof b, label: string, dir?: 'rtl' | 'ltr') => (
    <Field label={label}>
      <input className={inputCls} dir={dir} value={(b[key] as string | undefined) ?? ''} onChange={(e) => set({ [key]: e.target.value })} />
    </Field>
  )

  return (
    <div className="grid gap-3">
      {/* live preview of the header card */}
      <div className="flex items-center gap-3 rounded-2xl bg-[#f7e7d6] p-4">
        {logoUrl ? (
          <img src={logoUrl} alt="" className="h-12 w-auto rounded-xl object-contain" />
        ) : (
          <div className="grid h-12 w-12 place-items-center rounded-xl text-xl font-extrabold" style={{ background: color, color: inkFor(color) }}>
            {(b.projectName ?? 'P').slice(0, 1)}
          </div>
        )}
        <div className="min-w-0 leading-tight">
          <p className="truncate text-lg font-extrabold text-stone-900">{b.projectName || t('Project name')}</p>
          <p className="truncate text-sm text-stone-500">{b.tagline || t('Tagline')}</p>
        </div>
        <span className="ms-auto rounded-xl px-4 py-2 text-sm font-bold" style={{ background: color, color: inkFor(color) }}>
          {t('Register Interest')}
        </span>
      </div>

      <Section title={t('Project')} hint={t('Shown in the header, the attract screen, the lead form and the CSV.')}>
        <div className="grid grid-cols-2 gap-3">
          {text('projectName', t('Project name (English)'), 'ltr')}
          {text('projectNameAr', t('Project name (Arabic)'), 'rtl')}
          {text('tagline', t('Tagline (English)'), 'ltr')}
          {text('taglineAr', t('Tagline (Arabic)'), 'rtl')}
          {text('developer', t('Developer (English)'), 'ltr')}
          {text('developerAr', t('Developer (Arabic)'), 'rtl')}
        </div>
      </Section>

      <Section title={t('Logo and colour')} hint={t('A transparent PNG or SVG logo works best. The colour is used for buttons, the selection ring and confetti.')}>
        <div className="flex flex-wrap items-center gap-3">
          <FilePick
            accept="image/png,image/svg+xml,image/jpeg,image/webp"
            testId="logo-input"
            className="btn-ghost h-11 px-4 ring-1 ring-black/10"
            onFile={async (f) => {
              const id = await useStudio.getState().addAsset(f, f.name)
              update((p) => ({ ...p, logoAsset: id }))
            }}
          >
            <ImagePlus size={18} /> {pack.logoAsset ? t('Replace logo') : t('Upload logo')}
          </FilePick>
          {pack.logoAsset && (
            <button className="btn-ghost h-11 px-3 text-stone-400 hover:text-red-500" onClick={() => update((p) => ({ ...p, logoAsset: undefined }))} aria-label={t('Remove logo')}>
              <Trash2 size={18} />
            </button>
          )}
          <label className="ms-auto flex items-center gap-2">
            <input type="color" value={color} onChange={(e) => set({ brandColor: e.target.value })} className="h-11 w-14 cursor-pointer rounded-lg border-0 bg-transparent" aria-label={t('Brand colour')} />
            <input className={`${inputCls} w-28 font-mono`} dir="ltr" value={color} onChange={(e) => /^#[0-9a-fA-F]{6}$/.test(e.target.value) && set({ brandColor: e.target.value })} />
          </label>
        </div>
      </Section>

      <Section title={t('Booth')}>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t('Opens in')}>
            <select className={inputCls} value={b.defaultLanguage ?? 'ar'} onChange={(e) => set({ defaultLanguage: e.target.value as 'ar' | 'en' })}>
              <option value="ar">العربية</option>
              <option value="en">English</option>
            </select>
          </Field>
          <Field label={t('Attract screen after (seconds)')}>
            <input className={inputCls} type="number" min={15} max={600} value={b.idleSeconds ?? 60} onChange={(e) => set({ idleSeconds: Number(e.target.value) || 60 })} />
          </Field>
          <Field label={t('Brochure link for the QR code')} wide>
            <input className={inputCls} dir="ltr" placeholder="https://" value={b.brochureUrl ?? ''} onChange={(e) => set({ brochureUrl: e.target.value.trim() })} />
          </Field>
          <Field label={t('Staff PIN for this studio (optional)')}>
            <input className={`${inputCls} font-mono`} dir="ltr" inputMode="numeric" maxLength={8} value={b.staffPin ?? ''} onChange={(e) => set({ staffPin: e.target.value.replace(/\D/g, '') })} />
          </Field>
        </div>
      </Section>
    </div>
  )
}
