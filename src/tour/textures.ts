import * as THREE from 'three'

/**
 * Interior surface textures, painted in a canvas (offline, no image files).
 * UVs on floors are in metres, so `repeat` sets the real size of a plank or tile.
 */

function rng(seed: number) {
  let s = seed
  return () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646
}

function canvasTexture(size: number, paint: (g: CanvasRenderingContext2D, r: () => number) => void, seed: number, metres: number) {
  const c = document.createElement('canvas')
  c.width = c.height = size
  const g = c.getContext('2d')!
  paint(g, rng(seed))
  const t = new THREE.CanvasTexture(c)
  t.wrapS = t.wrapT = THREE.RepeatWrapping
  t.colorSpace = THREE.SRGBColorSpace
  t.anisotropy = 8
  t.repeat.set(1 / metres, 1 / metres)
  return t
}

const cache = new Map<string, THREE.Texture>()
const once = (key: string, make: () => THREE.Texture) => {
  let t = cache.get(key)
  if (!t) cache.set(key, (t = make()))
  return t
}

/** Oak planks, 20 cm wide, staggered. One tile = 2.4 m. */
export const woodTexture = () =>
  once('wood', () =>
    canvasTexture(
      1024,
      (g, r) => {
        const S = 1024
        const plank = S / 12
        for (let row = 0; row < 12; row++) {
          let x = -r() * S * 0.5
          while (x < S) {
            const len = S * (0.35 + r() * 0.3)
            const tone = 0.86 + r() * 0.2
            g.fillStyle = `rgb(${Math.round(196 * tone)},${Math.round(158 * tone)},${Math.round(112 * tone)})`
            g.fillRect(x, row * plank, len, plank)
            // grain
            for (let i = 0; i < 14; i++) {
              g.strokeStyle = `rgba(90,60,30,${0.05 + r() * 0.08})`
              g.lineWidth = 1 + r() * 1.5
              const y = row * plank + r() * plank
              g.beginPath()
              g.moveTo(x, y)
              g.bezierCurveTo(x + len * 0.3, y + (r() - 0.5) * 6, x + len * 0.6, y + (r() - 0.5) * 6, x + len, y + (r() - 0.5) * 4)
              g.stroke()
            }
            g.fillStyle = 'rgba(60,40,20,0.35)'
            g.fillRect(x, row * plank, 2, plank)
            x += len
          }
          g.fillStyle = 'rgba(60,40,20,0.3)'
          g.fillRect(0, row * plank, S, 2)
        }
      },
      7,
      2.4,
    ),
  )

/** Large-format porcelain (60 cm) with soft marble veins. One tile = 2.4 m. */
export const porcelainTexture = () =>
  once('porcelain', () =>
    canvasTexture(
      1024,
      (g, r) => {
        const S = 1024
        g.fillStyle = '#ebe6de'
        g.fillRect(0, 0, S, S)
        for (let i = 0; i < 26; i++) {
          g.strokeStyle = `rgba(150,140,128,${0.08 + r() * 0.12})`
          g.lineWidth = 1 + r() * 2.5
          g.beginPath()
          let x = r() * S
          let y = r() * S
          g.moveTo(x, y)
          for (let k = 0; k < 6; k++) {
            x += (r() - 0.3) * 160
            y += (r() - 0.5) * 120
            g.lineTo(x, y)
          }
          g.stroke()
        }
        const tile = S / 4
        g.fillStyle = 'rgba(170,160,150,0.7)'
        for (let i = 0; i <= 4; i++) {
          g.fillRect(i * tile - 1, 0, 2, S)
          g.fillRect(0, i * tile - 1, S, 2)
        }
      },
      11,
      2.4,
    ),
  )

/** Small 30 cm bathroom tiles in a cool stone colour. One tile = 1.2 m. */
export const bathTexture = () =>
  once('bath', () =>
    canvasTexture(
      512,
      (g, r) => {
        const S = 512
        const n = 4
        const t = S / n
        for (let i = 0; i < n; i++)
          for (let j = 0; j < n; j++) {
            const k = 0.94 + r() * 0.08
            g.fillStyle = `rgb(${Math.round(176 * k)},${Math.round(186 * k)},${Math.round(190 * k)})`
            g.fillRect(i * t, j * t, t, t)
          }
        g.fillStyle = 'rgba(240,240,240,0.9)'
        for (let i = 0; i <= n; i++) {
          g.fillRect(i * t - 1.5, 0, 3, S)
          g.fillRect(0, i * t - 1.5, S, 3)
        }
      },
      13,
      1.2,
    ),
  )

/** Outdoor stone pavers (balconies, terraces, front yards). One tile = 2.4 m. */
export const paverTexture = () =>
  once('paver', () =>
    canvasTexture(
      512,
      (g, r) => {
        const S = 512
        const t = S / 4
        for (let i = 0; i < 4; i++)
          for (let j = 0; j < 4; j++) {
            const k = 0.9 + r() * 0.14
            g.fillStyle = `rgb(${Math.round(214 * k)},${Math.round(200 * k)},${Math.round(178 * k)})`
            g.fillRect(i * t, j * t, t, t)
          }
        g.fillStyle = 'rgba(120,105,85,0.6)'
        for (let i = 0; i <= 4; i++) {
          g.fillRect(i * t - 2, 0, 4, S)
          g.fillRect(0, i * t - 2, S, 4)
        }
      },
      17,
      2.4,
    ),
  )

export const grassTexture = () =>
  once('grass', () =>
    canvasTexture(
      512,
      (g, r) => {
        const S = 512
        g.fillStyle = '#7fa65a'
        g.fillRect(0, 0, S, S)
        for (let i = 0; i < 9000; i++) {
          const k = r()
          g.fillStyle = k > 0.5 ? 'rgba(160,200,110,0.25)' : 'rgba(60,100,40,0.25)'
          g.fillRect(r() * S, r() * S, 1 + r() * 2, 2 + r() * 4)
        }
      },
      19,
      3,
    ),
  )

/**
 * Sadu weave: the Bedouin textile of Arabia, in bands of red, black, white and ochre with
 * triangles and diamonds. Used for majlis rugs and cushions.
 */
export const saduTexture = () =>
  once('sadu', () => {
    const t = canvasTexture(
      512,
      (g) => {
        const S = 512
        const bands = ['#7a1f1b', '#1d1a18', '#efe6d6', '#b5302a', '#c9902f', '#1d1a18', '#efe6d6', '#7a1f1b']
        const h = S / bands.length
        bands.forEach((c, i) => {
          g.fillStyle = c
          g.fillRect(0, i * h, S, h)
        })
        // triangle borders and a diamond field in the middle bands
        const tri = (y: number, c: string, up: boolean) => {
          g.fillStyle = c
          const w = 32
          for (let x = 0; x < S; x += w) {
            g.beginPath()
            g.moveTo(x, up ? y + 18 : y)
            g.lineTo(x + w / 2, up ? y : y + 18)
            g.lineTo(x + w, up ? y + 18 : y)
            g.fill()
          }
        }
        tri(h * 1 - 18, '#efe6d6', true)
        tri(h * 7, '#efe6d6', false)
        for (let x = 0; x < S; x += 48) {
          g.fillStyle = '#efe6d6'
          g.beginPath()
          g.moveTo(x + 24, h * 3 + 6)
          g.lineTo(x + 40, h * 3.5 + 12)
          g.lineTo(x + 24, h * 4 + 18)
          g.lineTo(x + 8, h * 3.5 + 12)
          g.fill()
          g.fillStyle = '#b5302a'
          g.fillRect(x + 21, h * 3.5 + 8, 6, 8)
        }
        for (let i = 0; i < 4000; i++) {
          g.fillStyle = `rgba(0,0,0,${Math.random() * 0.08})`
          g.fillRect(Math.random() * S, Math.random() * S, 2, 1)
        }
      },
      23,
      1,
    )
    t.repeat.set(1, 1)
    return t
  })

/**
 * Najdi gypsum frieze: the carved band under the ceiling of a traditional majlis, rows of
 * triangles and stepped merlons in white gypsum on a warm ground. One tile = 0.6 m x 0.3 m.
 */
export const friezeTexture = () =>
  once('frieze', () => {
    const t = canvasTexture(
      512,
      (g, r) => {
        const S = 512
        g.fillStyle = '#efe6d4'
        g.fillRect(0, 0, S, S)
        // borders
        g.fillStyle = '#c9b796'
        g.fillRect(0, 0, S, 26)
        g.fillRect(0, S - 26, S, 26)
        g.fillStyle = '#8f7556'
        g.fillRect(0, 26, S, 6)
        g.fillRect(0, S - 32, S, 6)
        // row of triangles (furjat motif) with carved shadows
        const n = 4
        const w = S / n
        for (let i = 0; i < n; i++) {
          const x = i * w
          g.fillStyle = '#7d6247'
          g.beginPath()
          g.moveTo(x + w * 0.2, S * 0.72)
          g.lineTo(x + w * 0.5, S * 0.3)
          g.lineTo(x + w * 0.8, S * 0.72)
          g.fill()
          g.fillStyle = '#fbf6ec'
          g.beginPath()
          g.moveTo(x + w * 0.27, S * 0.68)
          g.lineTo(x + w * 0.5, S * 0.37)
          g.lineTo(x + w * 0.73, S * 0.68)
          g.fill()
          // stepped merlon between the triangles
          g.fillStyle = '#b39c78'
          for (let k = 0; k < 3; k++) {
            const sw = (w * 0.16 * (3 - k)) / 3
            g.fillRect(x + w - sw / 2, S * 0.72 - k * S * 0.12 - S * 0.12, sw, S * 0.12)
          }
        }
        for (let i = 0; i < 5000; i++) {
          g.fillStyle = `rgba(90,70,40,${r() * 0.06})`
          g.fillRect(r() * S, r() * S, 2, 2)
        }
      },
      31,
      1,
    )
    t.repeat.set(1 / 0.6, 1 / 0.3)
    return t
  })

/** Painted Najdi door: timber planks with bands of red, teal, ochre and white triangles. */
export const najdiDoorTexture = () =>
  once('najdiDoor', () => {
    const t = canvasTexture(
      512,
      (g, r) => {
        const S = 512
        g.fillStyle = '#6a452a'
        g.fillRect(0, 0, S, S)
        for (let x = 0; x < S; x += 64) {
          g.fillStyle = `rgba(0,0,0,${0.15 + r() * 0.1})`
          g.fillRect(x, 0, 3, S)
        }
        const cols = ['#2f7f78', '#c0392b', '#e0b34a', '#f2ece0', '#2b4f8a']
        const bands = 7
        const h = S / bands
        for (let b = 0; b < bands; b++) {
          const y = b * h + h * 0.25
          g.fillStyle = cols[b % cols.length]
          const w = 42
          for (let x = 0; x < S; x += w) {
            g.beginPath()
            g.moveTo(x, y + h * 0.5)
            g.lineTo(x + w / 2, y)
            g.lineTo(x + w, y + h * 0.5)
            g.fill()
          }
          g.fillStyle = '#3a2616'
          g.fillRect(0, y + h * 0.5, S, 4)
        }
        // iron studs
        g.fillStyle = '#2a2520'
        for (let y = 20; y < S; y += 72) for (let x = 20; x < S; x += 96) g.fillRect(x, y, 7, 7)
      },
      37,
      1,
    )
    t.repeat.set(1 / 1.2, 1 / 2.2)
    return t
  })
