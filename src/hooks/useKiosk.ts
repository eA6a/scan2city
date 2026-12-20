import { useEffect } from 'react'
import { branding } from '../config/branding'
import { useStore } from '../store/useStore'

/**
 * Booth hygiene for an unattended touchscreen:
 * - keeps the screen awake while the showcase runs (Screen Wake Lock),
 * - no long-press/right-click menus or image dragging outside form fields,
 * - when the attract screen starts, the next visitor gets a clean slate (default language, panels closed),
 * - the tab title follows the language.
 */
export function useKiosk() {
  const mode = useStore((s) => s.mode)
  const lang = useStore((s) => s.lang)

  useEffect(() => {
    const ar = lang === 'ar'
    const app = import.meta.env.PUBLIC_APP_TITLE
    document.title = app || `${ar ? branding.projectNameAr : branding.projectName} · ${ar ? 'المخطط العام' : 'Master Plan'}`
  }, [lang])

  useEffect(() => {
    const isField = (t: EventTarget | null) => t instanceof HTMLElement && !!t.closest('input, textarea, [contenteditable]')
    const noMenu = (e: Event) => {
      if (!isField(e.target)) e.preventDefault()
    }
    const noDrag = (e: DragEvent) => {
      if (e.target instanceof HTMLImageElement) e.preventDefault()
    }
    window.addEventListener('contextmenu', noMenu)
    window.addEventListener('dragstart', noDrag)
    return () => {
      window.removeEventListener('contextmenu', noMenu)
      window.removeEventListener('dragstart', noDrag)
    }
  }, [])

  useEffect(() => {
    if (mode !== 'showcase' || !('wakeLock' in navigator)) return
    let lock: WakeLockSentinel | null = null
    let alive = true
    const acquire = async () => {
      try {
        lock = await navigator.wakeLock.request('screen')
      } catch {
        // denied (battery saver, not visible): the attract loop still runs
      }
    }
    const onVisible = () => {
      if (alive && document.visibilityState === 'visible') void acquire()
    }
    void acquire()
    document.addEventListener('visibilitychange', onVisible)
    return () => {
      alive = false
      document.removeEventListener('visibilitychange', onVisible)
      void lock?.release().catch(() => {})
    }
  }, [mode])

  // fresh start for the next visitor
  useEffect(
    () =>
      useStore.subscribe((s, prev) => {
        if (s.attract && !prev.attract && s.lang !== branding.defaultLanguage) useStore.setState({ lang: branding.defaultLanguage })
      }),
    [],
  )
}

/** Fullscreen toggle for staff (button in the editor bar, or the F key). */
export function toggleFullscreen() {
  if (document.fullscreenElement) void document.exitFullscreen().catch(() => {})
  else void document.documentElement.requestFullscreen?.().catch(() => {})
}
