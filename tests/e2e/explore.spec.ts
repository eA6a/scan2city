import { expect, test } from '@playwright/test'
import fs from 'node:fs'
import { act, openApp, state } from './helpers'

/** Keep the kiosk awake: in the booth any touch does this; tests move the mouse. */
async function nudge(page: import('@playwright/test').Page) {
  await page.mouse.move(640 + Math.random() * 10, 400)
}

test('a visitor opens a tower, picks a floor and a home, tours it and registers interest', async ({ page }) => {
  await openApp(page, 'en')
  await act(page, `s.select('demo-01')`)
  await page.getByTestId('explore-inside').click()
  const panel = page.getByTestId('explore-panel')
  await expect(panel).toBeVisible()
  await expect(panel).toContainText('20 floors · 120 residences')
  await expect(panel).toContainText('Residence mix')
  await expect(page.getByTestId('floor-list').locator('button')).toHaveCount(20)

  // floor 12 -> its six homes -> residence 1203
  await act(page, 's.exploreFloor(12)')
  await expect(page.getByTestId('unit-button')).toHaveCount(6)
  await page.getByTestId('unit-button').filter({ hasText: '1203' }).click()
  await expect(page.getByTestId('unit-title')).toHaveText('Residence 1203')
  await expect(panel).toContainText('Bedrooms')
  await expect(panel.locator('svg[role=img]')).toBeVisible()
  expect(await state(page, (s) => s.explore.floor)).toBe(12)

  // the walk-through opens over a paused city, with the real view captured from the window
  await nudge(page)
  await page.getByTestId('start-tour').click()
  await expect(page.getByTestId('tour')).toBeVisible({ timeout: 60_000 })
  await expect(page.getByTestId('room-chips')).toContainText('Master bedroom')
  await expect(page.getByTestId('room-chips')).toContainText('Balcony')
  // the tour's own renderer comes up a moment after its controls
  await expect.poll(() => page.evaluate(() => !!(window as unknown as { __tourGl?: unknown }).__tourGl), { timeout: 60_000 }).toBe(true)
  await page.getByTestId('tour-walk').click()
  await page.waitForTimeout(2500)
  await page.getByTestId('room-chips').getByRole('button', { name: /Master bedroom/ }).click()
  await page.waitForTimeout(2500)
  await page.getByTestId('tour-dollhouse').click()

  // Esc leaves the tour, then steps back out of the unit
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('tour')).toBeHidden()
  expect(await state(page, (s) => s.explore.unitId)).toContain(':1203')

  // register interest in that home: the lead carries the unit
  await page.getByRole('button', { name: /(Register interest in 1203|Join the waitlist)/ }).click()
  await page.getByPlaceholder('you@email.com').fill('noura@example.com')
  await page.getByRole('button', { name: /Send me the brochure/ }).click()
  await expect(page.getByText('Thank you!')).toBeVisible()
  expect(await state(page, (s) => s.lastLead.unit)).toMatch(/^1203 · 2 BR · \d+ m²$/)
  await act(page, 's.select(null)')
  expect(await state(page, (s) => s.explore)).toBeNull()

  // and it lands in the CSV export
  await page.getByRole('button', { name: 'Open editor' }).click()
  await page.getByRole('button', { name: /Leads/ }).click()
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /Export CSV/ }).click()])
  const csv = fs.readFileSync((await download.path())!, 'utf8')
  expect(csv).toContain('"Unit"')
  expect(csv).toContain('1203 · 2 BR')
})

test('villas: three homes, each with a ground floor, first floor and roof plan', async ({ page }) => {
  await openApp(page, 'ar')
  await act(page, `s.select('demo-15'); s.openExplore('demo-15')`)
  const panel = page.getByTestId('explore-panel')
  await expect(panel).toContainText('اختر الفيلا')
  await expect(page.getByTestId('unit-button')).toHaveCount(3)
  await page.getByTestId('unit-button').first().click()
  await expect(page.getByTestId('unit-title')).toContainText('فيلا')
  for (const level of ['الدور الأول', 'السطح', 'الدور الأرضي']) await panel.getByRole('button', { name: level }).click()
  expect(await state(page, (s) => s.explore.floor)).toBe(0)
  await nudge(page)
  await page.getByTestId('start-tour').click()
  await expect(page.getByTestId('tour')).toBeVisible({ timeout: 60_000 })
  await expect(page.getByTestId('room-chips')).toContainText('المجلس')
  await page.getByTestId('tour-back').click()
  await expect(page.getByTestId('tour')).toBeHidden()
})

test('the attract screen closes the explorer and the tour for the next visitor', async ({ page }) => {
  await openApp(page, 'en')
  await act(page, `s.select('demo-02'); s.openExplore('demo-02'); s.exploreUnit('demo-02:503'); s.requestTour('demo-02:503')`)
  await expect.poll(() => state(page, (s) => s.tour?.unitId)).toBe('demo-02:503')
  // software WebGL compiles the walk-through's shaders slowly on a busy machine
  await expect(page.getByTestId('tour')).toBeVisible({ timeout: 60_000 })
  await act(page, 's.setAttract(true)')
  await expect(page.getByTestId('tour')).toBeHidden()
  await expect(page.getByTestId('explore-panel')).toBeHidden()
  expect(await state(page, (s) => [s.explore, s.tour, s.selectedId])).toEqual([null, null, null])
})

test('opening the explorer never changes a building’s shape: homes stay inside its real outline', async ({ page }) => {
  await openApp(page, 'en')
  const ids: string[] = await state(page, (s) => s.layout.buildings.filter((b: any) => ['tower', 'midrise', 'construction'].includes(b.type)).map((b: any) => b.id))
  for (const id of ids) {
    await nudge(page) // 60 s without input starts the attract screen, which closes the explorer
    await act(page, `s.select('${id}'); s.openExplore('${id}')`)
    await page.waitForFunction((id) => {
      let ok = false
      ;(window as any).__scene.getObjectByName(`building:${id}`)?.traverse((o: any) => (ok ||= o.isInstancedMesh && o.count >= 40))
      return ok
    }, id, { timeout: 60_000 })
    await page.waitForTimeout(2500) // floors finish growing
    const r = await page.evaluate((id) => {
      const w = window as any
      const root = w.__scene.getObjectByName(`building:${id}`)
      const THREE = { Box3: root.children[0].children[0].geometry.boundingBox.constructor }
      const shell = root.children[0].children[0]
      const shellBox = shell.geometry.boundingBox.clone()
      let worst = 0
      let homes = 0
      root.traverse((o: any) => {
        if (!o.isInstancedMesh || o.count < 40) return
        const m = new o.matrix.constructor()
        const p = new (shellBox.min.constructor)()
        for (let i = 0; i < o.count; i++) {
          o.getMatrixAt(i, m)
          p.setFromMatrixPosition(m)
          const sx = Math.hypot(m.elements[0], m.elements[1], m.elements[2]) / 2
          const sz = Math.hypot(m.elements[8], m.elements[9], m.elements[10]) / 2
          if (sx < 1e-3) continue
          homes++
          worst = Math.max(worst, shellBox.min.x - (p.x - sx), p.x + sx - shellBox.max.x, shellBox.min.z - (p.z - sz), p.z + sz - shellBox.max.z, p.y - shellBox.max.y)
        }
      })
      void THREE
      return { worst, homes }
    }, id)
    expect(r.homes, id).toBeGreaterThan(30)
    expect(r.worst, `${id} homes poke out of the building by ${r.worst.toFixed(3)}`).toBeLessThan(0.02)
  }
})
