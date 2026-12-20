/** Parses #rgb / #rrggbb into [r,g,b] 0..255. Falls back to terracotta for bad input. */
export function hexToRgb(hex: string): [number, number, number] {
  let h = hex.trim().replace('#', '')
  if (h.length === 3) h = h.split('').map((c) => c + c).join('')
  const n = parseInt(h, 16)
  if (h.length !== 6 || Number.isNaN(n)) return [200, 115, 74]
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

/** Black or white, whichever reads better on the given background. */
export function inkFor(hex: string): string {
  const [r, g, b] = hexToRgb(hex).map((v) => {
    const c = v / 255
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4)
  })
  const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b
  return lum > 0.36 ? '#1c1917' : '#ffffff'
}

export function applyBrand(hex: string) {
  const root = document.documentElement
  root.style.setProperty('--brand', hex)
  root.style.setProperty('--brand-ink', inkFor(hex))
}
