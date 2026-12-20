import * as THREE from 'three'

/**
 * Procedural facade textures for the detailed (Realistic) buildings.
 * Each texture is one tile of BAYS window bays x FLOORS storeys; geometry UVs are in world
 * units so windows line up floor by floor on every face. Generated in a canvas: offline, no assets.
 */
export const BAY = 0.3 // 3 m per window bay (1 unit = one 10 m cell)
export const FLOOR = 0.35 // 3.5 m storey
export const BAYS = 4
export const FLOORS = 4

export type FacadeStyle = 'glass' | 'glassGreen' | 'stone' | 'brick' | 'white' | 'sand' | 'retail' | 'villa'
export type PlainStyle = 'roof' | 'trim' | 'metal' | 'dark' | 'pool' | 'grass' | 'deck' | 'helipad' | 'tank' | 'terracotta' | 'dome' | 'gold' | 'court' | 'yellow' | 'concrete'
export type Style = FacadeStyle | PlainStyle

const SIZE = 512
const CELL_W = SIZE / BAYS
const CELL_H = SIZE / FLOORS

function rng(seed: number) {
  let s = seed
  return () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646
}

/** Glass mask of the facade being painted: white where a pane is, so the shader knows where to look into a room. */
let MASK: CanvasRenderingContext2D | null = null
const glassAt = (x: number, y: number, w: number, h: number, on = true) => {
  if (!MASK) return
  MASK.fillStyle = on ? '#fff' : '#000'
  MASK.fillRect(x, y, w, h)
}

function make(paint: (g: CanvasRenderingContext2D, e: CanvasRenderingContext2D, r: () => number) => void, seed: number) {
  const c = document.createElement('canvas')
  const ce = document.createElement('canvas')
  c.width = c.height = ce.width = ce.height = SIZE
  const g = c.getContext('2d')!
  const e = ce.getContext('2d')!
  e.fillStyle = '#000'
  e.fillRect(0, 0, SIZE, SIZE)
  const cm = document.createElement('canvas')
  cm.width = cm.height = SIZE
  MASK = cm.getContext('2d')!
  MASK.fillStyle = '#000'
  MASK.fillRect(0, 0, SIZE, SIZE)
  paint(g, e, rng(seed))
  MASK = null
  const tex = (cv: HTMLCanvasElement, srgb: boolean) => {
    const t = new THREE.CanvasTexture(cv)
    t.wrapS = t.wrapT = THREE.RepeatWrapping
    t.anisotropy = 8
    if (srgb) t.colorSpace = THREE.SRGBColorSpace
    return t
  }
  return { map: tex(c, true), emissive: tex(ce, true), mask: cm }
}

const noise = (g: CanvasRenderingContext2D, r: () => number, n: number, alpha = 0.06) => {
  for (let i = 0; i < n; i++) {
    g.fillStyle = r() > 0.5 ? `rgba(255,255,255,${alpha})` : `rgba(0,0,0,${alpha})`
    g.fillRect(r() * SIZE, r() * SIZE, 1 + r() * 2, 1 + r() * 2)
  }
}

/** A window pane with a sky reflection gradient; lit panes also go to the emissive map. */
function pane(g: CanvasRenderingContext2D, e: CanvasRenderingContext2D, r: () => number, x: number, y: number, w: number, h: number, base: [number, number, number], litChance = 0.18) {
  const grad = g.createLinearGradient(x, y, x + w * 0.4, y + h)
  const [R, G, B] = base
  const k = 0.75 + r() * 0.5
  grad.addColorStop(0, `rgb(${Math.min(255, R * k + 50)},${Math.min(255, G * k + 55)},${Math.min(255, B * k + 60)})`)
  grad.addColorStop(0.55, `rgb(${R * k},${G * k},${B * k})`)
  grad.addColorStop(1, `rgb(${R * k * 0.7},${G * k * 0.7},${B * k * 0.75})`)
  g.fillStyle = grad
  g.fillRect(x, y, w, h)
  glassAt(x + 1, y + 1, w - 2, h - 2)
  // blinds / curtains in some windows
  if (r() < 0.3) {
    g.fillStyle = `rgba(235,225,205,${0.25 + r() * 0.35})`
    g.fillRect(x, y, w, h * (0.2 + r() * 0.5))
  }
  if (r() < litChance) {
    e.fillStyle = `rgb(${230 + r() * 25},${170 + r() * 50},${90 + r() * 50})`
    e.fillRect(x + 1, y + 1, w - 2, h - 2)
  }
}

const painters: Record<FacadeStyle, (g: CanvasRenderingContext2D, e: CanvasRenderingContext2D, r: () => number) => void> = {
  glass: (g, e, r) => glassWall(g, e, r, [70, 120, 150], '#c9d3d8'),
  glassGreen: (g, e, r) => glassWall(g, e, r, [60, 130, 120], '#d4ddd8'),
  stone: (g, e, r) => {
    g.fillStyle = '#d8c7a4'
    g.fillRect(0, 0, SIZE, SIZE)
    noise(g, r, 9000, 0.05)
    for (let f = 0; f < FLOORS; f++) {
      g.fillStyle = 'rgba(120,100,70,0.25)'
      g.fillRect(0, f * CELL_H + CELL_H - 6, SIZE, 3) // floor line
      for (let b = 0; b < BAYS; b++) {
        const x = b * CELL_W + CELL_W * 0.24
        const y = f * CELL_H + CELL_H * 0.18
        const w = CELL_W * 0.52
        const h = CELL_H * 0.62
        g.fillStyle = '#efe4cc'
        g.fillRect(x - 6, y - 6, w + 12, h + 16) // stone surround
        pane(g, e, r, x, y, w, h, [55, 75, 90])
        g.fillStyle = '#e9dcc0'
        g.fillRect(x - 8, y + h + 4, w + 16, 7) // sill
        g.fillStyle = 'rgba(40,40,40,0.5)'
        g.fillRect(x + w / 2 - 1, y, 2, h) // mullion
      }
    }
  },
  brick: (g, e, r) => {
    g.fillStyle = '#9a4f37'
    g.fillRect(0, 0, SIZE, SIZE)
    for (let y = 0; y < SIZE; y += 8)
      for (let x = (y / 8) % 2 ? -8 : 0; x < SIZE; x += 16) {
        const v = 130 + Math.floor((r() - 0.5) * 40)
        g.fillStyle = `rgb(${v + 20},${v * 0.55},${v * 0.42})`
        g.fillRect(x + 1, y + 1, 14, 6)
      }
    for (let f = 0; f < FLOORS; f++)
      for (let b = 0; b < BAYS; b++) {
        const x = b * CELL_W + CELL_W * 0.26
        const y = f * CELL_H + CELL_H * 0.2
        const w = CELL_W * 0.48
        const h = CELL_H * 0.6
        g.fillStyle = '#f1ece2'
        g.fillRect(x - 5, y - 5, w + 10, h + 10)
        pane(g, e, r, x, y, w, h, [50, 60, 70])
        g.fillStyle = '#f1ece2'
        g.fillRect(x, y + h * 0.45, w, 4)
        g.fillRect(x + w / 2 - 2, y, 4, h)
      }
  },
  white: (g, e, r) => {
    g.fillStyle = '#f2efe8'
    g.fillRect(0, 0, SIZE, SIZE)
    noise(g, r, 4000, 0.035)
    for (let f = 0; f < FLOORS; f++) {
      const y = f * CELL_H
      // ribbon window
      for (let b = 0; b < BAYS; b++) pane(g, e, r, b * CELL_W + 4, y + CELL_H * 0.22, CELL_W - 8, CELL_H * 0.5, [80, 115, 135])
      // balcony slab + glass rail
      g.fillStyle = '#ffffff'
      g.fillRect(0, y + CELL_H * 0.76, SIZE, 10)
      g.fillStyle = 'rgba(170,200,210,0.55)'
      g.fillRect(0, y + CELL_H * 0.62, SIZE, CELL_H * 0.14)
      g.fillStyle = 'rgba(0,0,0,0.12)'
      g.fillRect(0, y + CELL_H * 0.76 + 10, SIZE, 4)
      for (let b = 0; b <= BAYS; b++) {
        g.fillStyle = '#e3ded4'
        g.fillRect(b * CELL_W - 3, y, 6, CELL_H)
      }
    }
  },
  sand: (g, e, r) => {
    g.fillStyle = '#d9b98a'
    g.fillRect(0, 0, SIZE, SIZE)
    noise(g, r, 9000, 0.05)
    for (let f = 0; f < FLOORS; f++)
      for (let b = 0; b < BAYS; b++) {
        const x = b * CELL_W + CELL_W * 0.32
        const y = f * CELL_H + CELL_H * 0.12
        const w = CELL_W * 0.36
        const h = CELL_H * 0.76
        g.fillStyle = 'rgba(120,85,50,0.35)'
        g.fillRect(x - 4, y - 4, w + 8, h + 8)
        if ((b + f) % 3 === 0) {
          // mashrabiya-style screen
          g.fillStyle = '#7a5434'
          g.fillRect(x, y, w, h)
          g.fillStyle = 'rgba(230,200,150,0.55)'
          for (let yy = 0; yy < h; yy += 7) for (let xx = (yy / 7) % 2 ? 3 : 0; xx < w; xx += 7) g.fillRect(x + xx, y + yy, 3, 3)
        } else pane(g, e, r, x, y, w, h, [60, 70, 80], 0.22)
      }
  },
  retail: (g, e, r) => {
    g.fillStyle = '#2e3236'
    g.fillRect(0, 0, SIZE, SIZE)
    // one storey repeated vertically: shopfronts with a sign band
    for (let f = 0; f < FLOORS; f++) {
      const y = f * CELL_H
      g.fillStyle = '#e8e2d6'
      g.fillRect(0, y, SIZE, CELL_H * 0.2)
      for (let b = 0; b < BAYS; b++) {
        const hue = ['#c0563f', '#2f5f8a', '#d2a33a', '#3d6b4f', '#7a4a8a'][Math.floor(r() * 5)]
        g.fillStyle = hue
        g.fillRect(b * CELL_W + 10, y + CELL_H * 0.05, CELL_W * 0.55, CELL_H * 0.1)
        const grad = g.createLinearGradient(0, y + CELL_H * 0.22, 0, y + CELL_H)
        grad.addColorStop(0, '#9fb9c4')
        grad.addColorStop(1, '#3d5560')
        g.fillStyle = grad
        g.fillRect(b * CELL_W + 6, y + CELL_H * 0.24, CELL_W - 12, CELL_H * 0.74)
        e.fillStyle = `rgb(${200 + r() * 40},${160 + r() * 50},${110 + r() * 40})`
        e.fillRect(b * CELL_W + 8, y + CELL_H * 0.3, CELL_W - 16, CELL_H * 0.66)
        e.fillStyle = hue
        e.fillRect(b * CELL_W + 10, y + CELL_H * 0.05, CELL_W * 0.55, CELL_H * 0.1)
      }
    }
  },
  villa: (g, e, r) => {
    g.fillStyle = '#efe6d4'
    g.fillRect(0, 0, SIZE, SIZE)
    noise(g, r, 5000, 0.04)
    for (let f = 0; f < FLOORS; f++)
      for (let b = 0; b < BAYS; b++) {
        if ((b * 3 + f) % 4 === 1) continue // blank wall
        const x = b * CELL_W + CELL_W * 0.18
        const y = f * CELL_H + CELL_H * 0.14
        pane(g, e, r, x, y, CELL_W * 0.64, CELL_H * 0.72, [70, 95, 110], 0.25)
        g.fillStyle = '#c9a77a'
        g.fillRect(x - 4, y - 8, CELL_W * 0.64 + 8, 6)
      }
  },
}

function glassWall(g: CanvasRenderingContext2D, e: CanvasRenderingContext2D, r: () => number, tint: [number, number, number], frame: string) {
  // whole-wall sky reflection so the facade reads as one glass skin
  const sky = g.createLinearGradient(0, 0, SIZE, SIZE)
  sky.addColorStop(0, `rgb(${tint[0] + 70},${tint[1] + 70},${tint[2] + 60})`)
  sky.addColorStop(0.5, `rgb(${tint[0]},${tint[1]},${tint[2]})`)
  sky.addColorStop(1, `rgb(${tint[0] * 0.6},${tint[1] * 0.65},${tint[2] * 0.7})`)
  g.fillStyle = sky
  g.fillRect(0, 0, SIZE, SIZE)
  for (let f = 0; f < FLOORS; f++)
    for (let b = 0; b < BAYS * 2; b++) {
      const w = CELL_W / 2
      const x = b * w
      const y = f * CELL_H
      g.fillStyle = `rgba(255,255,255,${r() * 0.12})`
      g.fillRect(x, y, w, CELL_H)
      if (r() < 0.12) {
        e.fillStyle = `rgb(${220 + r() * 30},${180 + r() * 40},${110 + r() * 40})`
        e.fillRect(x + 2, y + CELL_H * 0.2, w - 4, CELL_H * 0.7)
      }
    }
  g.fillStyle = frame
  for (let f = 0; f < FLOORS; f++) {
    g.fillRect(0, f * CELL_H, SIZE, 5)
    g.fillStyle = 'rgba(30,45,55,0.55)'
    g.fillRect(0, f * CELL_H + 5, SIZE, CELL_H * 0.14) // spandrel
    g.fillStyle = frame
  }
  for (let b = 0; b <= BAYS * 2; b++) g.fillRect(b * (CELL_W / 2) - 2, 0, 4, SIZE)
  glassAt(0, 0, SIZE, SIZE)
  for (let f = 0; f < FLOORS; f++) glassAt(0, f * CELL_H, SIZE, 5 + CELL_H * 0.14, false)
  for (let b = 0; b <= BAYS * 2; b++) glassAt(b * (CELL_W / 2) - 2, 0, 4, SIZE, false)
}

function plain(style: PlainStyle, r: () => number) {
  const c = document.createElement('canvas')
  c.width = c.height = 256
  const g = c.getContext('2d')!
  const fill = (col: string) => {
    g.fillStyle = col
    g.fillRect(0, 0, 256, 256)
  }
  const dots = (n: number, a: number) => {
    for (let i = 0; i < n; i++) {
      g.fillStyle = r() > 0.5 ? `rgba(255,255,255,${a})` : `rgba(0,0,0,${a})`
      g.fillRect(r() * 256, r() * 256, 1.5, 1.5)
    }
  }
  if (style === 'roof') {
    fill('#a9a59d')
    dots(9000, 0.12)
    g.strokeStyle = 'rgba(70,70,70,0.25)'
    for (let i = 0; i < 256; i += 64) g.strokeRect(i, 0, 64, 256)
  } else if (style === 'helipad') {
    fill('#6d7073')
    dots(4000, 0.1)
    g.strokeStyle = '#f1e9d8'
    g.lineWidth = 10
    g.beginPath()
    g.arc(128, 128, 100, 0, Math.PI * 2)
    g.stroke()
    g.fillStyle = '#f1e9d8'
    g.font = 'bold 130px sans-serif'
    g.textAlign = 'center'
    g.textBaseline = 'middle'
    g.fillText('H', 128, 136)
  } else if (style === 'grass') {
    fill('#6f9c45')
    for (let i = 0; i < 6000; i++) {
      g.fillStyle = ['#5d8a39', '#86b257', '#4f7a31', '#9cc46a'][Math.floor(r() * 4)]
      g.fillRect(r() * 256, r() * 256, 1, 3)
    }
  } else if (style === 'deck') {
    fill('#b78e62')
    for (let y = 0; y < 256; y += 16) {
      g.fillStyle = `rgba(0,0,0,${0.08 + r() * 0.1})`
      g.fillRect(0, y, 256, 2)
    }
  } else if (style === 'dome') {
    // glazed tiles
    fill('#3a8d80')
    for (let y = 0; y < 256; y += 16)
      for (let x = (y / 16) % 2 ? 8 : 0; x < 256; x += 16) {
        g.fillStyle = `rgba(${r() > 0.5 ? '255,255,255' : '0,40,40'},${0.06 + r() * 0.1})`
        g.fillRect(x + 1, y + 1, 14, 14)
      }
  } else if (style === 'court') {
    fill('#4f9a6c')
    g.strokeStyle = '#f2efe6'
    g.lineWidth = 4
    g.strokeRect(16, 30, 224, 196)
    g.beginPath()
    g.moveTo(128, 30)
    g.lineTo(128, 226)
    g.stroke()
    g.beginPath()
    g.arc(128, 128, 30, 0, Math.PI * 2)
    g.stroke()
  } else if (style === 'concrete') {
    fill('#b9b4ab')
    dots(8000, 0.1)
  } else {
    const col: Record<string, string> = { trim: '#eeeae2', metal: '#a7abae', dark: '#30363b', pool: '#4fc3d0', tank: '#e4e1da', terracotta: '#c8714b', gold: '#d6a63a', yellow: '#e8b52f' }
    fill(col[style])
    dots(2500, 0.05)
  }
  const t = new THREE.CanvasTexture(c)
  t.wrapS = t.wrapT = THREE.RepeatWrapping
  t.colorSpace = THREE.SRGBColorSpace
  return t
}

const FACADES: FacadeStyle[] = ['glass', 'glassGreen', 'stone', 'brick', 'white', 'sand', 'retail', 'villa']
const PLAINS: PlainStyle[] = ['roof', 'trim', 'metal', 'dark', 'pool', 'grass', 'deck', 'helipad', 'tank', 'terracotta', 'dome', 'gold', 'court', 'yellow', 'concrete']

/** Per-style surface response, baked into vertex attributes of the merged buildings. */
export interface StyleInfo {
  /** Atlas rect: u0, v0, width, height (0..1). */
  rect: [number, number, number, number]
  roughness: number
  metalness: number
  /** Reflection strength multiplier. */
  env: number
  /** Emissive = glow * uGlow + base. */
  glow: number
  base: number
}

let atlas: { map: THREE.Texture; emissive: THREE.Texture; mask: THREE.Texture; info: Record<Style, StyleInfo> } | null = null

/**
 * Real facade photo-scans (ambientCG, CC0; see public/textures/CREDITS.md), cropped on their window grid to one tile of
 * BAYS x FLOORS. `glass` turns a pixel's luminance into the glass mask (1 = pane, 0 = frame or spandrel).
 */
const PHOTOS: Partial<Record<FacadeStyle, { file: string; glass: (lum: number) => number; grade: string; tint: string }>> = {
  glass: { file: 'facade-glass', glass: (l) => Math.min(1, Math.max(0, (l - 0.12) / 0.06)), grade: 'brightness(1.45) contrast(1.1)', tint: 'rgba(80,135,170,0.55)' },
  glassGreen: { file: 'facade-office', glass: (l) => Math.min(1, Math.max(0, (0.62 - l) / 0.08)), grade: 'brightness(1.15)', tint: 'rgba(70,150,135,0.35)' },
}

/**
 * Every facade and roof texture packed into ONE atlas (plus a matching emissive atlas).
 * With per-vertex material data this lets a whole building draw in a single call.
 * Layout: 4 x 3 slots of 512 px; facades take a slot each, plain textures a quarter slot.
 */
export function facadeAtlas() {
  if (atlas) return atlas
  const COLS = 4
  const ROWS = 3
  const W = SIZE * COLS
  const H = SIZE * ROWS
  const cm = document.createElement('canvas')
  const ce = document.createElement('canvas')
  const cg = document.createElement('canvas')
  cm.width = ce.width = cg.width = W
  cm.height = ce.height = cg.height = H
  const gg = cg.getContext('2d')!
  gg.fillStyle = '#000'
  gg.fillRect(0, 0, W, H)
  const gm = cm.getContext('2d')!
  const ge = ce.getContext('2d')!
  ge.fillStyle = '#000'
  ge.fillRect(0, 0, W, H)
  const info = {} as Record<Style, StyleInfo>
  // half-texel inset keeps bilinear filtering inside each tile
  const rect = (x: number, y: number, w: number, h: number): [number, number, number, number] => [(x + 1) / W, 1 - (y + h - 1) / H, (w - 2) / W, (h - 2) / H]
  FACADES.forEach((st, i) => {
    const x = (i % COLS) * SIZE
    const y = Math.floor(i / COLS) * SIZE
    const { map, emissive, mask } = make(painters[st], 101 + i * 37)
    gm.drawImage(map.image as HTMLCanvasElement, x, y)
    ge.drawImage(emissive.image as HTMLCanvasElement, x, y)
    gg.drawImage(mask, x, y)
    map.dispose()
    emissive.dispose()
    const glassy = st === 'glass' || st === 'glassGreen'
    info[st] = {
      rect: rect(x, y, SIZE, SIZE),
      roughness: glassy ? 0.12 : st === 'retail' ? 0.3 : 0.85,
      metalness: glassy ? 0.55 : 0.02,
      env: glassy ? 2 : 1,
      glow: st === 'retail' ? 1 : 1.6,
      base: st === 'retail' ? 0.35 : 0,
    }
  })
  const r = rng(999)
  const Q = SIZE / 2
  PLAINS.forEach((st, i) => {
    const slot = FACADES.length + Math.floor(i / 4)
    const x = (slot % COLS) * SIZE + (i % 2) * Q
    const y = Math.floor(slot / COLS) * SIZE + (Math.floor(i / 2) % 2) * Q
    const t = plain(st, r)
    gm.drawImage(t.image as HTMLCanvasElement, x, y, Q, Q)
    t.dispose()
    info[st] = {
      rect: rect(x, y, Q, Q),
      roughness: st === 'pool' ? 0.1 : st === 'metal' || st === 'gold' ? 0.35 : st === 'dome' ? 0.3 : 0.9,
      metalness: st === 'metal' ? 0.5 : st === 'gold' ? 0.8 : 0,
      env: st === 'pool' || st === 'dome' ? 1.5 : 1,
      glow: 0,
      base: 0,
    }
  })
  const tex = (c: HTMLCanvasElement) => {
    const t = new THREE.CanvasTexture(c)
    t.colorSpace = THREE.SRGBColorSpace
    t.anisotropy = 8
    return t
  }
  const maskTex = new THREE.CanvasTexture(cg)
  maskTex.anisotropy = 8
  atlas = { map: tex(cm), emissive: tex(ce), mask: maskTex, info }
  const a = atlas
  // overdraw the procedural glass tiles with the photo-scans once they load; until then (or offline) the canvas stays
  FACADES.forEach((st, i) => {
    const ph = PHOTOS[st]
    if (!ph || typeof Image === 'undefined') return
    const x = (i % COLS) * SIZE
    const y = Math.floor(i / COLS) * SIZE
    const img = new Image()
    img.onload = () => {
      gm.drawImage(img, x, y, SIZE, SIZE)
      const px = gm.getImageData(x, y, SIZE, SIZE) // mask from the ungraded photo
      // grade towards the scene's glass colour: keep the photo's luminance and detail, take the hue of the old tint
      gm.save()
      gm.filter = ph.grade
      gm.drawImage(img, x, y, SIZE, SIZE)
      gm.filter = 'none'
      gm.globalCompositeOperation = 'color'
      gm.fillStyle = ph.tint
      gm.fillRect(x, y, SIZE, SIZE)
      gm.restore()
      const d = px.data
      for (let k = 0; k < d.length; k += 4) {
        const v = Math.round(ph.glass((0.2126 * d[k] + 0.7152 * d[k + 1] + 0.0722 * d[k + 2]) / 255) * 255)
        d[k] = d[k + 1] = d[k + 2] = v
        d[k + 3] = 255
      }
      gg.putImageData(px, x, y)
      // lit windows now come from the rooms behind the glass, so the painted night glow of this tile goes
      ge.fillStyle = '#000'
      ge.fillRect(x, y, SIZE, SIZE)
      a.map.needsUpdate = a.emissive.needsUpdate = a.mask.needsUpdate = true
    }
    img.src = `${import.meta.env.BASE_URL}textures/${ph.file}.jpg`
  })
  return atlas
}

export const atlasUniforms = { uGlow: { value: 0.4 }, uInterior: { value: 1 } }

/** Room depth behind each window for interior mapping (4 m). */
const ROOM_DEPTH = 0.4

/**
 * Interior mapping: every window bay hides a virtual room BAY wide, FLOOR tall and ROOM_DEPTH deep. The view ray is put
 * in the facade's tangent frame (from screen derivatives, so no tangent attribute), hits the room box, and the hit is
 * looked up in a real 360° apartment panorama, turned and lit differently per room, with blinds in some.
 */
const INTERIOR_GLSL = `
uniform sampler2D uGlassMask;
uniform sampler2D uRoom;
uniform float uInterior;
float roomHash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
vec3 roomColor(vec3 V, vec3 N, vec3 T, vec3 B, vec2 uv, vec2 salt, out float lit) {
  vec2 cf = uv * vec2(${BAYS}.0, ${FLOORS}.0);
  vec2 cell = floor(cf) + salt;
  vec3 o = vec3(fract(cf), 0.0);
  vec3 d = vec3(dot(V, T) / ${BAY}, dot(V, B) / ${FLOOR}, max(-dot(V, N), 1e-3) / ${ROOM_DEPTH});
  d.xy = sign(d.xy + 1e-6) * max(abs(d.xy), vec2(1e-5));
  vec3 far = vec3(step(0.0, d.xy), 1.0);
  vec3 t3 = (far - o) / d;
  vec3 hit = o + d * min(min(t3.x, t3.y), t3.z);
  vec3 dir = normalize((hit - vec3(0.5, 0.5, 0.5)) * vec3(${BAY}, ${FLOOR}, ${ROOM_DEPTH}));
  float lon = atan(dir.x, dir.z) / 6.2831853 + roomHash(cell);
  float lat = asin(clamp(dir.y, -1.0, 1.0)) / 3.1415927 + 0.5;
  vec3 c = textureLod(uRoom, vec2(lon, lat), 0.0).rgb * (0.65 + 0.7 * roomHash(cell + 5.1));
  float blind = step(0.7, roomHash(cell + 3.3)) * (0.2 + 0.6 * roomHash(cell + 7.7));
  if (o.y > 1.0 - blind) c = vec3(0.86, 0.82, 0.74) * (0.75 + 0.2 * roomHash(cell + 9.9));
  lit = step(0.5, roomHash(cell + 11.3));
  return c;
}`

let roomTex: THREE.Texture | null = null
function roomTexture() {
  if (roomTex) return roomTex
  // real 360° apartment interior (ambientCG IndoorEnvironmentHDRI001, CC0), tone-mapped to 1024 x 512
  const t = new THREE.TextureLoader().load(`${import.meta.env.BASE_URL}textures/room.jpg`)
  t.colorSpace = THREE.SRGBColorSpace
  t.wrapS = THREE.RepeatWrapping
  t.generateMipmaps = false
  t.minFilter = THREE.LinearFilter
  roomTex = t
  return t
}

let uber: THREE.MeshStandardMaterial | null = null

/**
 * The one material every detailed building shares. Tiles repeat inside their atlas rect
 * (fract + textureGrad so mip selection stays seamless); roughness, metalness, reflection and
 * glow come from vertex attributes written by the building kit.
 */
export function buildingAtlasMaterial() {
  if (uber) return uber
  const { map, emissive, mask } = facadeAtlas()
  const m = new THREE.MeshStandardMaterial({ map, emissiveMap: emissive, emissive: '#ffffff', emissiveIntensity: 1, envMapIntensity: 0.6 })
  m.onBeforeCompile = (shader) => {
    shader.uniforms.uGlow = atlasUniforms.uGlow
    shader.uniforms.uInterior = atlasUniforms.uInterior
    shader.uniforms.uGlassMask = { value: mask }
    shader.uniforms.uRoom = { value: roomTexture() }
    shader.vertexShader = shader.vertexShader
      .replace(
        '#include <common>',
        `#include <common>
        attribute vec4 aTile;
        attribute vec4 aSurf;
        varying vec4 vTile;
        varying vec4 vSurf;`,
      )
      .replace('#include <begin_vertex>', `#include <begin_vertex>\nvTile = aTile;\nvSurf = aSurf;`)
    shader.fragmentShader = shader.fragmentShader
      .replace(
        '#include <common>',
        `#include <common>
        uniform float uGlow;
        varying vec4 vTile;
        varying vec4 vSurf;
        // z packs env (integer) + base glow / 4 (fraction). Decode with a margin so
        // interpolation noise (0.99999 vs 1.0) can't flip the integer or the fraction.
        float surfEnv() { return floor(vSurf.z + 0.02); }
        float surfBase() { return clamp((vSurf.z - surfEnv()) * 4.0, 0.0, 1.0); }
        ${INTERIOR_GLSL}`,
      )
      .replace(
        '#include <map_fragment>',
        `vec2 atlasUv = vTile.xy + fract(vMapUv) * vTile.zw;
        vec2 atlasDx = dFdx(vMapUv) * vTile.zw;
        vec2 atlasDy = dFdy(vMapUv) * vTile.zw;
        diffuseColor *= textureGrad(map, atlasUv, atlasDx, atlasDy);`,
      )
      .replace(
        '#include <emissivemap_fragment>',
        `totalEmissiveRadiance *= textureGrad(emissiveMap, atlasUv, atlasDx, atlasDy).rgb * (vSurf.w * uGlow + surfBase());
        {
          // derivatives outside the branch: they are undefined in non-uniform control flow
          vec3 ip = -vViewPosition;
          vec3 dp1 = dFdx(ip), dp2 = dFdy(ip);
          vec2 du1 = dFdx(vMapUv), du2 = dFdy(vMapUv);
          vec3 p2 = cross(dp2, normal), p1 = cross(normal, dp1);
          vec3 iT = p2 * du1.x + p1 * du2.x;
          vec3 iB = p2 * du1.y + p1 * du2.y;
          float gm = textureGrad(uGlassMask, atlasUv, atlasDx, atlasDy).r;
          // rooms smaller than ~10 px would only shimmer (the panorama has no mips): fade them out with distance
          float roomPx = 1.0 / max(length(du1 * ${BAYS}.0) + length(du2 * ${FLOORS}.0), 1e-5);
          gm *= smoothstep(6.0, 14.0, roomPx);
          if (gm > 0.02 && uInterior > 0.0) {
            vec3 iV = normalize(ip);
            float lit;
            vec3 room = roomColor(iV, normal, normalize(iT), normalize(iB), vMapUv, vTile.xy * 97.0, lit);
            float facing = abs(dot(iV, normal));
            // tinted glass: by day the room is a dim layer under the reflection, it fades at grazing angles
            float k = gm * uInterior * (0.08 + 0.5 * facing * facing);
            diffuseColor.rgb = mix(diffuseColor.rgb, room * 0.5, k);
            totalEmissiveRadiance += room * k * (0.05 + lit * uGlow * 1.6);
          }
        }`,
      )
      .replace('#include <roughnessmap_fragment>', 'float roughnessFactor = vSurf.x;')
      .replace('#include <metalnessmap_fragment>', 'float metalnessFactor = vSurf.y;')
      .replace('#include <envmap_physical_pars_fragment>', THREE.ShaderChunk.envmap_physical_pars_fragment.replace(/envMapIntensity/g, '(envMapIntensity * surfEnv())'))
  }
  uber = m
  return m
}

/** Pack a style's surface into the aSurf attribute: x rough, y metal, z = env (int part) + base/4 (fraction), w glow. */
export function surfaceOf(info: StyleInfo): [number, number, number, number] {
  return [info.roughness, info.metalness, Math.max(1, Math.round(info.env * 1)) + Math.min(info.base / 4, 0.249), info.glow]
}

/** Lit-window glow for the current look (0 = daylight, higher at golden hour). */
export function setWindowGlow(level: number) {
  atlasUniforms.uGlow.value = level
}
