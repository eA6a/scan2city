import '@fontsource-variable/manrope'
import '@fontsource-variable/cairo'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import { Recovery } from './ui/Recovery'
import { branding } from './config/branding'
import { applyBrand } from './lib/color'
import { bootPack } from './exhibitor/boot'
import { SITE_PRESETS } from './config/sites'
import { fromProjectFile } from './lib/project'
import { useStore } from './store/useStore'
import './index.css'
import { masterPlanEngine } from './engine/MasterPlanEngine'

// dev only: `?bake=facade` runs the facade atlas baker (src/dev/bakeFacade.ts) instead of the app
if (import.meta.env.DEV && new URLSearchParams(location.search).get('bake') === 'facade') {
  void import('./dev/bakeFacade').then((m) => m.bakeFacade())
  throw new Error('baking facade atlases') // stop the app booting underneath
}

void masterPlanEngine.initialize().catch((error) => {
  console.warn('Rust/WASM engine unavailable; preserving TypeScript fallback.', error)
})

applyBrand(branding.brandColor)

// The exhibitor pack the booth was left on (brand, plan, price list, models) loads before the first frame.
bootPack()
  .catch((e) => {
    console.warn('Exhibitor pack not loaded:', e)
    return null
  })
  .then((pack) => {
    if (pack) {
      applyBrand(branding.brandColor)
      const s = useStore.getState()
      useStore.setState({ lang: branding.defaultLanguage, exhibitorModels: pack.models })
      if (pack.layout) {
        try {
          useStore.setState({ layout: fromProjectFile(pack.layout), layoutVersion: s.layoutVersion + 1 })
          const meta = pack.layout.site
          if (meta && SITE_PRESETS.some((p) => p.id === meta.id)) void s.showPresetSite(meta.id)
          else if (meta) void s.showLiveSite(meta)
        } catch (e) {
          console.warn('Pack plan could not be read:', e)
        }
      }
    }
    createRoot(document.getElementById('root')!).render(
      <StrictMode>
        <Recovery>
          <App />
        </Recovery>
      </StrictMode>,
    )
  })
