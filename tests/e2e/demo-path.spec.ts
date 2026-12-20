import { expect, test } from '@playwright/test'
import fs from 'node:fs'
import { act, buildingOnScreen, groundOnScreen, openApp, state } from './helpers'

test('the 90-second judging demo works end to end', async ({ page }) => {
  test.slow() // the longest flow: over four minutes in software WebGL on a busy machine
  await openApp(page, 'en')

  // 1. showcase with the demo compound
  expect(await state(page, (s) => s.mode)).toBe('showcase')
  expect(await state(page, (s) => s.layout.buildings.length)).toBeGreaterThan(15)

  // 2. tap a tower -> card -> register -> success
  const tower = await buildingOnScreen(page, 'Falcon Tower')
  await page.mouse.click(tower.x, tower.y)
  await expect(page.getByRole('heading', { name: 'Falcon Tower' })).toBeVisible()
  await page.getByRole('button', { name: /Register Interest/ }).click()
  await page.getByPlaceholder('you@email.com').fill('layla@example.com')
  await page.getByPlaceholder('Your name (optional)').fill('Layla Hassan')
  await page.getByRole('button', { name: /Send me the brochure/ }).click()
  await expect(page.getByText('Thank you, Layla!')).toBeVisible()
  await expect(page.getByAltText('Brochure QR code')).toBeVisible({ timeout: 60_000 })
  await act(page, 's.select(null)')

  // 3. editor: delete a villa block (3 homes), place a tower (+120)
  await page.getByRole('button', { name: 'Open editor' }).click()
  await page.getByRole('button', { name: 'Delete' }).click()
  const villa = await buildingOnScreen(page, 'Palm Villas')
  await page.mouse.move(villa.x, villa.y)
  await page.mouse.click(villa.x, villa.y)
  await expect.poll(() => state(page, (s) => s.layout.buildings.some((b: any) => b.name === 'Palm Villas'))).toBe(false)
  await page.getByRole('button', { name: /^Tower/ }).click()
  const spot = await groundOnScreen(page, 4.5, 8)
  await page.mouse.move(spot.x, spot.y)
  await page.mouse.click(spot.x, spot.y)
  await expect.poll(() => state(page, (s) => s.layout.buildings.filter((b: any) => b.type === 'tower').length)).toBe(7)
  expect(await state(page, (s) => s.unitPulse.delta)).toBe(120) // HUD's last change: +120 units

  // back to showcase: the new tower is there
  await page.getByRole('tab', { name: /Showcase/ }).click()
  expect(await state(page, (s) => s.mode)).toBe('showcase')

  // 4. export leads CSV
  await page.getByRole('button', { name: 'Open editor' }).click()
  await page.getByRole('button', { name: /Leads/ }).click()
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: /Export CSV/ }).click()])
  const csv = fs.readFileSync((await download.path())!, 'utf8')
  expect(csv).toContain('layla@example.com')
  expect(csv).toContain('Falcon Tower')
})
