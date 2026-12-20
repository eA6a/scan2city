import * as THREE from 'three'

/**
 * Surface textures for the Realistic look. Each starts as a procedural canvas, so something shows at once, and is then
 * overdrawn in place by a real CC0 photo-scan from public/textures (Poly Haven, see CREDITS.md) when that file loads.
 * Clones made by `tiled` share the canvas, so they all pick the photo up; if a file is missing the canvas stays.
 */

function canvas(size: number, paint: (g: CanvasRenderingContext2D, s: number, r: () => number) => void) {
  const c = document.createElement('canvas')
  c.width = c.height = size
  const g = c.getContext('2d')!
  let seed = 1337
  const r = () => ((seed = (seed * 16807) % 2147483647) - 1) / 2147483646
  paint(g, size, r)
  const t = new THREE.CanvasTexture(c)
  t.userData.canvas = c
  t.wrapS = t.wrapT = THREE.RepeatWrapping
  t.colorSpace = THREE.SRGBColorSpace
  t.anisotropy = 8
  return t
}

const speckle = (g: CanvasRenderingContext2D, s: number, r: () => number, n: number, colors: string[], size = 1.4) => {
  for (let i = 0; i < n; i++) {
    g.fillStyle = colors[Math.floor(r() * colors.length)]
    g.fillRect(r() * s, r() * s, size * (0.5 + r()), size * (0.5 + r()))
  }
}

let cache: Record<string, THREE.Texture> | null = null

/** Overdraw a canvas texture with /textures/<name>.jpg once it loads; `filter` is a CSS canvas filter for grading. */
function photo(t: THREE.Texture, name: string, filter = 'none') {
  if (typeof Image === 'undefined') return
  const img = new Image()
  img.onload = () => {
    const c = t.userData.canvas as HTMLCanvasElement
    const g = c.getContext('2d')!
    g.filter = filter
    g.drawImage(img, 0, 0, c.width, c.height)
    g.filter = 'none'
    t.needsUpdate = true
  }
  img.src = `${import.meta.env.BASE_URL}textures/${name}.jpg`
}

export function surfaceTextures() {
  if (cache) return cache
  const asphalt = canvas(512, (g, s, r) => {
    g.fillStyle = '#5c5d60'
    g.fillRect(0, 0, s, s)
    for (let i = 0; i < 40; i++) {
      g.fillStyle = `rgba(${r() > 0.5 ? '255,255,255' : '0,0,0'},${0.03 + r() * 0.04})`
      g.beginPath()
      g.arc(r() * s, r() * s, 10 + r() * 40, 0, Math.PI * 2)
      g.fill()
    }
    speckle(g, s, r, 5000, ['#6e6f72', '#4c4d50', '#77787b', '#545558', '#828384'])
    g.strokeStyle = 'rgba(30,30,32,0.35)'
    g.lineWidth = 0.8
    for (let i = 0; i < 4; i++) {
      let x = r() * s
      let y = r() * s
      g.beginPath()
      g.moveTo(x, y)
      for (let k = 0; k < 8; k++) g.lineTo((x += (r() - 0.5) * 18), (y += (r() - 0.5) * 18))
      g.stroke()
    }
  })
  const grass = canvas(512, (g, s, r) => {
    g.fillStyle = '#76a04c'
    g.fillRect(0, 0, s, s)
    for (let i = 0; i < 60; i++) {
      g.fillStyle = ['rgba(90,130,50,0.12)', 'rgba(140,170,80,0.1)', 'rgba(70,105,40,0.12)', 'rgba(160,160,90,0.08)'][Math.floor(r() * 4)]
      g.beginPath()
      g.arc(r() * s, r() * s, 8 + r() * 30, 0, Math.PI * 2)
      g.fill()
    }
    for (let i = 0; i < 9000; i++) {
      const x = r() * s
      const y = r() * s
      g.strokeStyle = ['#5d8a39', '#86b257', '#4f7a31', '#9cc46a', '#6a9440'][Math.floor(r() * 5)]
      g.lineWidth = 0.8
      g.beginPath()
      g.moveTo(x, y)
      g.lineTo(x + (r() - 0.5) * 2, y - 2 - r() * 3)
      g.stroke()
    }
  })
  const pavers = canvas(512, (g, s, r) => {
    g.fillStyle = '#b9b3a8'
    g.fillRect(0, 0, s, s)
    const n = 8
    const t = s / n
    for (let y = 0; y < n; y++)
      for (let x = 0; x < n * 2; x++) {
        const off = (y % 2) * t * 0.5
        const v = 196 + Math.floor((r() - 0.5) * 24)
        g.fillStyle = `rgb(${v},${v - 6},${v - 16})`
        g.fillRect(x * t * 0.5 * 2 - off + 1, y * t + 1, t - 2, t - 2)
      }
    speckle(g, s, r, 1500, ['rgba(0,0,0,0.06)', 'rgba(255,255,255,0.08)'])
  })
  const concrete = canvas(256, (g, s, r) => {
    g.fillStyle = '#cdc7bb'
    g.fillRect(0, 0, s, s)
    for (let i = 0; i < 50; i++) {
      g.fillStyle = `rgba(${r() > 0.5 ? '255,255,255' : '80,70,60'},${0.04 + r() * 0.05})`
      g.beginPath()
      g.arc(r() * s, r() * s, 12 + r() * 50, 0, Math.PI * 2)
      g.fill()
    }
    speckle(g, s, r, 3000, ['rgba(0,0,0,0.07)', 'rgba(255,255,255,0.1)'])
    g.strokeStyle = 'rgba(90,80,70,0.35)'
    g.lineWidth = 1
    g.strokeRect(0.5, 0.5, s - 1, s - 1)
  })
  photo(asphalt, 'asphalt')
  photo(pavers, 'pavers', 'brightness(1.25) sepia(0.15)')
  // greens multiply this by their instance colour, so lift it towards neutral first
  photo(grass, 'grass', 'contrast(1.9) brightness(1.3) saturate(0.6)')
  cache = { asphalt, grass, pavers, concrete }
  return cache
}

/** Repeat-wrapped clone so each surface can tile at its own scale. */
export function tiled(t: THREE.Texture, repeat: number) {
  const c = t.clone()
  c.repeat.set(repeat, repeat)
  c.needsUpdate = true
  return c
}

/** Apply or remove a map on a material, recompiling only when it actually changes. */
export function setMap(m: THREE.MeshStandardMaterial, map: THREE.Texture | null, tint: string) {
  if (m.map !== map) {
    m.map = map
    m.needsUpdate = true
  }
  m.color.set(map ? '#ffffff' : tint)
}
