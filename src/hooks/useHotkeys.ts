import { useEffect } from 'react'
import type { Tool } from '../lib/types'
import { useStore } from '../store/useStore'
import { toggleFullscreen } from './useKiosk'

const TOOL_KEYS: Tool[] = ['tower', 'midrise', 'villa', 'amenity', 'avenue', 'road', 'roundabout', 'parking', 'green']

/** Presenter shortcuts: 1–7 tools, Ctrl/Cmd+Z undo, Esc closes the card, Tab flips modes. */
export function useHotkeys() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA')) return
      const s = useStore.getState()
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') {
        if (s.mode === 'editor') {
          e.preventDefault()
          s.undo()
        }
        return
      }
      if (e.key === 'Tab') {
        e.preventDefault()
        s.setMode(s.mode === 'editor' ? 'showcase' : 'editor')
        return
      }
      if (e.key === 'Enter' && s.draft.length) {
        s.finishDraft()
        return
      }
      if (e.key === 'Escape') {
        if (s.moving) s.cancelMove()
        else if (s.draft.length) s.cancelDraft()
        else if (s.tour) s.closeTour()
        else if (s.lead) s.closeLead()
        else if (s.explore?.unitId) s.exploreUnit(null)
        else if (s.explore && s.explore.floor !== null) s.exploreFloor(null)
        else if (s.explore) s.closeExplore()
        else s.select(null)
        return
      }
      const n = Number(e.key)
      if (s.mode === 'editor' && n >= 1 && n <= TOOL_KEYS.length) s.setTool(TOOL_KEYS[n - 1])
      if (s.mode === 'editor' && (e.key === 'Delete' || e.key === 'x')) s.setTool('delete')
      if (s.mode === 'editor' && e.key.toLowerCase() === 'g') s.setPlacement(s.placement === 'grid' ? 'free' : 'grid')
      if (e.key.toLowerCase() === 'f') toggleFullscreen()
      if (s.mode === 'editor' && e.key.toLowerCase() === 'm') s.setTool('move')
      if (s.mode === 'editor' && (s.placement === 'free' || s.moving) && (e.key.toLowerCase() === 'r' || e.key.toLowerCase() === 'e')) {
        const step = (e.shiftKey ? Math.PI / 2 : Math.PI / 12) * (e.key.toLowerCase() === 'r' ? 1 : -1)
        s.rotateFree(step)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
}
