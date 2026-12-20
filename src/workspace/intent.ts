/**
 * Click intent by tool: every click handler, in both views, asks whether the active tool lets
 * its kind of target take the click. A handler that may not claim it leaves the event alone, so
 * it falls through to the next target (e.g. a GIS polygon over the 3D model in measure mode).
 */
import { useWorkspace, type Tool } from './useWorkspace'

export type ClickTarget = 'surface' | 'building' | 'gis' | 'validation'

/** which targets each tool lets claim a click, in priority order */
export const CLICK_RULES: Record<Tool, ClickTarget[]> = {
  inspect: ['building', 'gis', 'validation'],
  annotate: ['building'],
  measure: ['surface'],
  draw: ['surface'],
  push: ['building'],
}

export const claimsFor = (tool: Tool, target: ClickTarget) => CLICK_RULES[tool].includes(target)

/** May a `target` take the click under the current tool? */
export const claims = (target: ClickTarget) => claimsFor(useWorkspace.getState().tool, target)
