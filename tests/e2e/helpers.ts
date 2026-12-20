import type { Page } from '@playwright/test'

/* The dev build exposes the store, camera rig and renderer on window for tests. */
type W = Window & {
  __store: { getState: () => any; setState: (s: object) => void }
  __screenOf: (x: number, y: number, z: number) => { x: number; y: number }
  __gl: any
  __scene: any
  __rig: any
}

export async function openApp(page: Page, lang: 'en' | 'ar' = 'en', extra = '') {
  // demo=1: without it the app opens the Port Waikato LiDAR scene, not the sample compound
  await page.goto(`/?demo=1&fx=off${extra}`)
  await page.waitForFunction(() => !!(window as unknown as W).__store && !!(window as unknown as W).__screenOf)
  await page.evaluate((l) => (window as unknown as W).__store.getState().setLang(l), lang)
  // a visitor is present: slow steps must not let 60 s pass idle and start the attract screen
  await page.evaluate(() => void setInterval(() => window.dispatchEvent(new Event('touchstart')), 10_000))
  await page.waitForTimeout(3500) // intro swoop + pop-in
}

export async function state<T>(page: Page, pick: (s: any) => T): Promise<T> {
  return page.evaluate(`(${pick.toString()})(window.__store.getState())`) as Promise<T>
}

export async function act(page: Page, code: string) {
  await page.evaluate(`(() => { const s = window.__store.getState(); ${code} })()`)
}

/** A screen position once the camera has stopped: at a few frames per second a move takes seconds. */
async function settled(page: Page, at: () => Promise<{ x: number; y: number }>) {
  let a = await at()
  for (let still = 0, i = 0; still < 3 && i < 100; i++) {
    const frame = () => page.evaluate(() => (window as unknown as W).__gl.info.render.frame as number)
    const from = await frame()
    await page.waitForTimeout(250)
    const b = await at()
    const moved = Math.hypot(b.x - a.x, b.y - a.y) > 0.5
    if (moved) still = 0
    else if ((await frame()) > from) still++ // no new frame says nothing
    a = b
  }
  return a
}

/** Screen position of a building's middle (by name). */
export async function buildingOnScreen(page: Page, name: string) {
  return settled(page, () => page.evaluate((name) => {
    const w = window as unknown as W
    const b = w.__store.getState().layout.buildings.find((x: any) => x.name === name)
    const size: Record<string, [number, number, number]> = { tower: [2, 2, 2.2], midrise: [2, 2, 1.2], villa: [3, 2, 0.4], amenity: [3, 3, 0.2] }
    const [sw, sd, h] = size[b.type] ?? [2, 2, 0.5]
    const cx = b.fx !== undefined ? b.fx : b.x + sw / 2
    const cz = b.fz !== undefined ? b.fz : b.z + sd / 2
    return w.__screenOf(cx - 10, h, cz - 10)
  }, name))
}

/** Screen position of a ground point in grid units (0..20). */
export const groundOnScreen = (page: Page, gx: number, gz: number) =>
  settled(page, () => page.evaluate(([x, z]) => (window as unknown as W).__screenOf(x - 10, 0.1, z - 10), [gx, gz]))
