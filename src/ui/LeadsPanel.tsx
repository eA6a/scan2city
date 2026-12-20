import { AnimatePresence, motion } from 'framer-motion'
import { FileDown, Users, X } from 'lucide-react'
import { useState } from 'react'
import { branding } from '../config/branding'
import { PACKAGES } from '../config/offer'
import { clearLeads, leadsToCsv } from '../lib/leads'
import { clearOffers, offersToCsv } from '../lib/offers'
import { downloadFile, slug } from '../lib/project'
import { useStore } from '../store/useStore'
import { useT } from '../i18n'

const fmt = (iso: string) =>
  new Date(iso).toLocaleString(undefined, { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })

const packageName = (id: string) => PACKAGES.find((p) => p.id === id)?.name ?? id

export function LeadsPanel({ open, onClose }: { open: boolean; onClose: () => void }) {
  const t = useT()
  const leads = useStore((s) => s.leads)
  const offers = useStore((s) => s.offers)
  const [tab, setTab] = useState<'leads' | 'offers'>('leads')
  const date = new Date().toISOString().slice(0, 10)

  // BOM so Excel opens UTF-8 names (Arabic included) correctly.
  const BOM = '\uFEFF'
  const exportCsv = () =>
    tab === 'leads'
      ? downloadFile(`${slug(branding.projectName)}-leads-${date}.csv`, BOM + leadsToCsv(leads), 'text/csv;charset=utf-8')
      : downloadFile(`exhibitor-offers-${date}.csv`, BOM + offersToCsv(offers, packageName), 'text/csv;charset=utf-8')
  const count = tab === 'leads' ? leads.length : offers.length
  const clear = () => {
    const what = t(tab === 'leads' ? 'visitor leads' : 'exhibitor offers')
    if (!window.confirm(t('Delete all {n} {what} from this device? Export them first if you need them.', { n: count, what }))) return
    if (tab === 'leads') {
      clearLeads()
      useStore.setState({ leads: [] })
    } else {
      clearOffers()
      useStore.setState({ offers: [] })
    }
  }

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="absolute inset-0 z-40 grid place-items-center bg-stone-900/30 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onPointerDown={(e) => e.target === e.currentTarget && onClose()}
        >
          <motion.div
            initial={{ y: 30, scale: 0.97 }}
            animate={{ y: 0, scale: 1 }}
            exit={{ y: 30, scale: 0.97 }}
            transition={{ type: 'spring', stiffness: 420, damping: 34 }}
            className="card flex max-h-[80vh] w-full max-w-2xl flex-col rounded-3xl bg-white"
          >
            <div className="flex items-center gap-3 border-b border-stone-900/5 px-6 py-5">
              <div className="grid h-11 w-11 place-items-center rounded-xl bg-brand/12 text-brand">
                <Users size={22} />
              </div>
              <div className="flex-1">
                <h2 className="text-xl font-extrabold text-stone-900">{t('Leads captured')}</h2>
                <div className="mt-1.5 flex gap-1 rounded-lg bg-stone-900/5 p-0.5 text-sm font-semibold">
                  {(
                    [
                      ['leads', t('Visitors · {n}', { n: leads.length })],
                      ['offers', t('Exhibitor offers · {n}', { n: offers.length })],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      onClick={() => setTab(id)}
                      className={`flex-1 rounded-md px-3 py-1.5 transition ${tab === id ? 'bg-white text-stone-900 shadow-sm' : 'text-stone-500 hover:text-stone-800'}`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>
              <button onClick={onClose} className="btn-ghost h-10 w-10 rounded-full" aria-label="Close">
                <X size={20} />
              </button>
            </div>
            <div className="min-h-[160px] flex-1 overflow-auto px-3 py-2">
              {tab === 'offers' ? (
                <OffersTable />
              ) : leads.length === 0 ? (
                <div className="grid h-40 place-items-center text-center text-stone-400">
                  <p>
                    {t('No leads yet.')}
                    <br />
                    {t('They appear here as visitors register in Showcase.')}
                  </p>
                </div>
              ) : (
                <table className="w-full text-start text-sm">
                  <thead className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">
                    <tr>
                      <th className="px-3 py-2">{t('Name')}</th>
                      <th className="px-3 py-2">{t('Email')}</th>
                      <th className="px-3 py-2">{t('Interested in')}</th>
                      <th className="px-3 py-2 text-end">{t('Time')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {leads.map((l) => (
                      <tr key={l.id} className="border-t border-stone-900/5">
                        <td className="px-3 py-2.5 font-semibold text-stone-800">{l.name || '—'}</td>
                        <td className="px-3 py-2.5 text-stone-600">{l.email}</td>
                        <td className="px-3 py-2.5 text-stone-600">
                          {l.buildingName}
                          {l.unit && <span className="block text-xs font-semibold text-brand tabular-nums" dir="ltr">{l.unit}</span>}
                        </td>
                        <td className="px-3 py-2.5 text-end text-stone-400 tabular-nums">{fmt(l.createdAt)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
            <div className="flex items-center gap-2 border-t border-stone-900/5 px-6 py-4">
              {count > 0 && (
                <button onClick={clear} className="btn-ghost px-3 py-2.5 text-sm text-stone-400 hover:text-red-500">
                  {t('Clear')}
                </button>
              )}
              <button onClick={exportCsv} disabled={!count} className="btn-brand ms-auto px-5 py-3 text-base">
                <FileDown size={18} /> {t('Export CSV')}
              </button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}

function OffersTable() {
  const t = useT()
  const offers = useStore((s) => s.offers)
  if (!offers.length)
    return (
      <div className="grid h-40 place-items-center text-center text-stone-400">
        <p>
          {t('No exhibitor offers yet.')}
          <br />
          {t('Use “Get proposal” in the editor while you pitch.')}
        </p>
      </div>
    )
  return (
    <table className="w-full text-start text-sm">
      <thead className="text-[11px] font-bold tracking-[0.12em] text-stone-400 uppercase">
        <tr>
          <th className="px-3 py-2">{t('Company')}</th>
          <th className="px-3 py-2">{t('Contact')}</th>
          <th className="px-3 py-2">{t('Package')}</th>
          <th className="px-3 py-2">{t('Needed')}</th>
          <th className="px-3 py-2 text-end">{t('Ref')}</th>
        </tr>
      </thead>
      <tbody>
        {offers.map((o) => (
          <tr key={o.id} className="border-t border-stone-900/5">
            <td className="px-3 py-2.5">
              <div className="flex items-center gap-2.5">
                {o.thumb ? <img src={o.thumb} alt="" className="h-9 w-14 rounded-md object-cover" /> : <div className="h-9 w-14 rounded-md bg-stone-900/5" />}
                <div>
                  <p className="font-semibold text-stone-800">{o.company}</p>
                  <p className="text-xs text-stone-400">{o.location}</p>
                </div>
              </div>
            </td>
            <td className="px-3 py-2.5 text-stone-600">
              {o.contact}
              <br />
              <span className="text-xs text-stone-400">{o.email}</span>
            </td>
            <td className="px-3 py-2.5 text-stone-600">{t(packageName(o.packageId))}</td>
            <td className="px-3 py-2.5 text-stone-600">{t(o.timeline)}</td>
            <td className="px-3 py-2.5 text-end text-xs text-stone-400 tabular-nums">{o.ref}</td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}
