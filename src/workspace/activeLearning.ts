/**
 * Active learning for the annotation tool: instead of labelling buildings in any order, label the
 * ones where a label teaches the most. Each building gets features from what the pipeline already
 * knows (roof fit error, point density, shape/plane disagreement, LINZ footprint IoU). A small
 * logistic model predicts "the extracted model is wrong here". It starts from a hand-set prior and
 * is refit on the labels as they come (a label that changes the shape, ridge or heights counts as
 * "wrong"). The queue is picked greedily: most uncertain first, with a penalty for buildings that
 * look like (same shape) or sit next to ones already queued, so a batch covers different cases.
 */
import type { Feature } from '../map/ValidationPanel'
import { centreOf } from './buildings'

export const FEATURE_NAMES = ['bias', 'fit', 'sparse', 'complex', 'planes', 'footprint', 'small', 'tall'] as const
export type Vec = number[]

/** prior weights: what we believe before any label (logit space) */
export const PRIOR: Vec = [-1.6, 2.2, 1.6, 1.4, 0.9, 1.8, 0.5, 0.3]

const num = (v: unknown, d = NaN) => (typeof v === 'number' && Number.isFinite(v) ? v : d)
const clamp01 = (v: number) => Math.max(0, Math.min(1, v))

/** planes a shape is expected to have */
const PLANES: Record<string, [number, number]> = { flat: [0, 1], skillion: [1, 1], gabled: [2, 2], hipped: [3, 4], 'half-hipped': [4, 6], pyramidal: [3, 4], mansard: [4, 8] }

/** LINZ comparison of a building (by its id): footprint IoU, or 0 for a false positive */
export type Reference = Map<string, { iou: number | null; status: string }>

export function features(p: Record<string, unknown>, ref?: Reference): Vec {
  const area = num(p.footprint_m2, 100)
  const density = num(p.points, 0) / Math.max(1, area)
  const shape = String(p['roof:shape'] ?? '')
  const planes = num(p.roof_planes, NaN)
  const range = PLANES[shape]
  const off = range && Number.isFinite(planes) ? clamp01((planes < range[0] ? range[0] - planes : planes > range[1] ? planes - range[1] : 0) / 3) : 0
  const r = ref?.get(String(p.id))
  const fp = !r ? 0.3 : r.status === 'false_positive' ? 1 : r.iou == null ? 0.3 : clamp01((0.85 - r.iou) / 0.5)
  return [
    1,
    clamp01(num(p['roof:fit_rmse'], 0.3) / 0.6),
    clamp01((18 - density) / 15),
    shape === 'complex' || !shape ? 1 : 0,
    off,
    fp,
    clamp01((40 - area) / 30),
    clamp01((num(p.height, 4) - 9) / 12),
  ]
}

const sigmoid = (z: number) => 1 / (1 + Math.exp(-z))
export const predict = (w: Vec, x: Vec) => sigmoid(w.reduce((s, wi, i) => s + wi * x[i], 0))

/** Did the label correct the extracted model? (the training target) */
export function corrected(model: Record<string, unknown>, label: Record<string, unknown>): boolean {
  if (label.not_building || label.footprint_wrong) return true
  if (label['roof:shape'] != null && label['roof:shape'] !== model['roof:shape']) return true
  const a = num(label['roof:direction'])
  const b = num(model['roof:direction'])
  if (Number.isFinite(a) && Number.isFinite(b) && label['roof:shape'] !== 'flat') {
    const d = Math.abs(((a - b) % 180) + 180) % 180
    if (Math.min(d, 180 - d) > 15) return true
  }
  for (const k of ['height', 'roof:height']) {
    const u = num(label[k])
    const v = num(model[k])
    if (Number.isFinite(u) && Number.isFinite(v) && Math.abs(u - v) > 0.5) return true
  }
  return false
}

/**
 * Refit on the labels: MAP logistic regression with a Gaussian prior centred on PRIOR, so a few
 * labels nudge it and many labels take over. Plain gradient steps: n is tiny.
 */
export function fit(samples: { x: Vec; y: number }[], prior = PRIOR, strength = 1, iters = 300, lr = 0.3): Vec {
  const w = prior.slice()
  if (!samples.length) return w
  for (let it = 0; it < iters; it++) {
    const g = w.map((wi, i) => strength * (wi - prior[i]))
    for (const { x, y } of samples) {
      const e = predict(w, x) - y
      for (let i = 0; i < w.length; i++) g[i] += e * x[i]
    }
    for (let i = 0; i < w.length; i++) w[i] -= (lr * g[i]) / (samples.length + strength)
  }
  return w
}

export interface Candidate {
  id: string
  /** P(model is wrong) */
  p: number
  /** what a label is worth: uncertainty (p near 0.5 = most informative) weighted by p */
  score: number
  shape: string
  /** strongest reasons, as feature names */
  why: string[]
  lonLat: [number, number]
}

/**
 * Rank the unlabelled buildings and pick a diverse batch. Score = expected information
 * (binary entropy of p) tilted towards likely errors; then greedy selection where each pick
 * discounts the same shape and buildings within `near` metres of it.
 */
export function rankQueue(buildings: Map<string, Feature>, labelled: Set<string>, w: Vec, ref?: Reference, n = 10, near = 40): Candidate[] {
  const all: Candidate[] = []
  for (const [id, f] of buildings) {
    if (labelled.has(id)) continue
    const x = features(f.properties, ref)
    const p = predict(w, x)
    const h = p <= 0 || p >= 1 ? 0 : -(p * Math.log2(p) + (1 - p) * Math.log2(1 - p))
    const contrib = x.map((xi, i) => [FEATURE_NAMES[i], xi * w[i]] as const).filter(([k, c]) => k !== 'bias' && c > 0.4)
    contrib.sort((a, b) => b[1] - a[1])
    all.push({ id, p, score: h * (0.5 + p), shape: String(f.properties['roof:shape'] ?? ''), why: contrib.slice(0, 2).map(([k]) => k), lonLat: centreOf(f.geometry) })
  }
  const out: Candidate[] = []
  const shapes = new Map<string, number>()
  const k = Math.cos((all[0]?.lonLat[1] ?? 0) * (Math.PI / 180))
  const dist = (a: [number, number], b: [number, number]) => Math.hypot((a[0] - b[0]) * k, a[1] - b[1]) * 111_320
  const pool = all.sort((a, b) => b.score - a.score).slice(0, n * 20)
  while (out.length < n && pool.length) {
    let best = -1
    let bestV = -Infinity
    for (let i = 0; i < pool.length; i++) {
      const c = pool[i]
      let v = c.score * Math.pow(0.7, shapes.get(c.shape) ?? 0)
      for (const o of out) if (dist(c.lonLat, o.lonLat) < near) v *= 0.5
      if (v > bestV) [best, bestV] = [i, v]
    }
    const [c] = pool.splice(best, 1)
    out.push(c)
    shapes.set(c.shape, (shapes.get(c.shape) ?? 0) + 1)
  }
  return out
}
