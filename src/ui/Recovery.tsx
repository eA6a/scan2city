import { Component, type ReactNode } from 'react'
import { branding } from '../config/branding'

const RELOAD_MS = 2500

function reloadSoon() {
  window.setTimeout(() => window.location.reload(), RELOAD_MS)
}

/** Shown instead of a blank screen; the app reloads itself a moment later. */
function RecoveringScreen() {
  return (
    <div className="grid h-full place-items-center bg-[#f7d9bd] text-center text-stone-700">
      <div>
        <p className="text-2xl font-extrabold">{branding.projectNameAr} · {branding.projectName}</p>
        <p className="mt-2 text-base font-semibold text-stone-500">جارٍ الاستئناف… · Resuming…</p>
      </div>
    </div>
  )
}

/**
 * Unattended kiosk safety net: any rendering crash, or the GPU dropping the WebGL context
 * (driver reset, sleep), turns into a short "Resuming…" screen and an automatic reload
 * instead of a frozen or black screen. Leads are already in localStorage, so nothing is lost.
 */
export class Recovery extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false }

  static getDerivedStateFromError() {
    return { failed: true }
  }

  componentDidCatch(error: unknown) {
    console.error('Recovering from crash:', error)
    reloadSoon()
  }

  componentDidMount() {
    window.addEventListener('webglcontextlost', this.onContextLost, true)
  }

  componentWillUnmount() {
    window.removeEventListener('webglcontextlost', this.onContextLost, true)
  }

  onContextLost = (e: Event) => {
    // the walk-through canvas releases its context on purpose when it closes
    if ((e.target as HTMLElement | null)?.closest?.('[data-transient-gl]')) return
    this.setState({ failed: true })
    reloadSoon()
  }

  render() {
    return this.state.failed ? <RecoveringScreen /> : this.props.children
  }
}
