import { AnimatePresence, motion } from 'framer-motion'
import { Hand } from 'lucide-react'
import { lazy, Suspense, useEffect, useState } from 'react'

import { applyLang, useT } from './i18n'
import { useHotkeys } from './hooks/useHotkeys'
import { useIdle } from './hooks/useIdle'
import { useKiosk } from './hooks/useKiosk'
import { Scene } from './scene/Scene'
import { useStore } from './store/useStore'
import { AttractOverlay } from './ui/AttractOverlay'
import { SiteBadge } from './ui/SiteBadge'
import { ShowcaseHeader } from './ui/ShowcaseHeader'
import { ShowcaseSheet } from './ui/ShowcaseSheet'
import { WebGpuStatus } from './renderer/WebGpuStatus'
import { SHOW_DEMO } from './scene/preview'
import { Workspace } from './workspace/Workspace'
import { STREET_CREDIT } from './scene/streetKit'
import { LidarUploadButton } from './ui/LidarUpload'

// Editor and staff panels load on demand: the visitor screen starts with less code.
const EditorUI = lazy(() => import('./ui/EditorUI'))
const LeadsPanel = lazy(() => import('./ui/LeadsPanel').then((m) => ({ default: m.LeadsPanel })))
const SitePanel = lazy(() => import('./ui/SitePanel').then((m) => ({ default: m.SitePanel })))
const OfferFlow = lazy(() => import('./ui/OfferFlow').then((m) => ({ default: m.OfferFlow })))
// Building explorer panel and the walk-through load the first time a visitor opens a building.
const ExplorePanel = lazy(() => import('./ui/explore/ExplorePanel'))
const StudioPanel = lazy(() => import('./exhibitor/StudioPanel'))
const TourOverlay = lazy(() => import('./tour/TourOverlay'))

function ShowcaseHint() {
  const t = useT()
  const visible = useStore((s) => !s.selectedId && !s.attract)
  return (
    <AnimatePresence>
      {visible && (
        <motion.div
          initial={{ opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: 12 }}
          transition={{ delay: 0.4 }}
          className="flex items-center gap-2.5 rounded-full bg-white/90 px-5 py-3 text-base font-bold text-stone-800 shadow-xl ring-1 ring-black/5 backdrop-blur"
        >
          <motion.span animate={{ y: [0, -3, 0] }} transition={{ duration: 1.6, repeat: Infinity }} className="text-brand">
            <Hand size={20} />
          </motion.span>
          {t('Tap any building to explore')}
        </motion.div>
      )}
    </AnimatePresence>
  )
}

export default function App() {
  useIdle()
  useKiosk()
  useHotkeys()
  const mode = useStore((s) => s.mode)
  const attract = useStore((s) => s.attract)
  const lang = useStore((s) => s.lang)
  const exploring = useStore((s) => s.explore !== null)
  const touring = useStore((s) => s.tour !== null)
  useEffect(() => applyLang(lang), [lang])
  const [leadsOpen, setLeadsOpen] = useState(false)
  const [siteOpen, setSiteOpen] = useState(false)
  const [offerOpen, setOfferOpen] = useState(false)
  const [studioOpen, setStudioOpen] = useState(false)
  const [opened] = useState({ leads: false, site: false, offer: false, studio: false })
  if (leadsOpen) opened.leads = true
  if (siteOpen) opened.site = true
  if (offerOpen) opened.offer = true
  if (studioOpen) opened.studio = true

  return (
    <div className="relative h-full w-full overflow-hidden">
      <WebGpuStatus />
      <div className="absolute inset-0">
        <Scene />
      </div>
      {/* soft cinematic vignette */}
      <div className="pointer-events-none absolute inset-0 bg-[radial-gradient(ellipse_at_center,transparent_55%,rgba(70,40,20,0.22)_100%)]" />

      {/* streamed sites: the workspace shell (layers, 3D / map views, inspector, tools) */}
      {!SHOW_DEMO && <Workspace />}
      {SHOW_DEMO && (
        <div className="pointer-events-none absolute bottom-1 left-2 text-[10px] text-stone-700/60" dir="ltr">
          {STREET_CREDIT}
        </div>
      )}
      <AnimatePresence mode="wait">
        {!SHOW_DEMO ? null : mode === 'editor' ? (
          <motion.div key="editor" className="pointer-events-none absolute inset-0 flex flex-col gap-3 p-4" exit={{ opacity: 0 }}>
            <Suspense fallback={null}>
              <EditorUI onOpenLeads={() => setLeadsOpen(true)} onOpenSite={() => setSiteOpen(true)} onOpenOffer={() => setOfferOpen(true)} onOpenStudio={() => setStudioOpen(true)} />
            </Suspense>
          </motion.div>
        ) : (
          <motion.div
            key="showcase"
            className="pointer-events-none absolute inset-0 flex flex-col p-4 sm:p-5"
            animate={{ opacity: attract ? 0 : 1 }}
            exit={{ opacity: 0 }}
          >
            <div className="flex flex-wrap items-start gap-3">
              <ShowcaseHeader />
            </div>
            <div className="flex-1" />
            <div className="flex justify-center pb-2">
              <ShowcaseHint />
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {SHOW_DEMO && <SiteBadge />}
      {SHOW_DEMO && <ShowcaseSheet />}
      <Suspense fallback={null}>
        {exploring && <ExplorePanel />}
        {touring && <TourOverlay />}
      </Suspense>
      {SHOW_DEMO && <AttractOverlay />}
      {SHOW_DEMO && mode === 'editor' && <LidarUploadButton below />}
      {/* panels load the first time they're opened, then stay mounted for their exit animations */}
      <Suspense fallback={null}>
        {(leadsOpen || opened.leads) && <LeadsPanel open={leadsOpen} onClose={() => setLeadsOpen(false)} />}
        {(siteOpen || opened.site) && <SitePanel open={siteOpen} onClose={() => setSiteOpen(false)} />}
        {(offerOpen || opened.offer) && <OfferFlow open={offerOpen} onClose={() => setOfferOpen(false)} />}
        {(studioOpen || opened.studio) && <StudioPanel open={studioOpen && mode === 'editor'} onClose={() => setStudioOpen(false)} />}
      </Suspense>
    </div>
  )
}
