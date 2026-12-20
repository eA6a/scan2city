import { expect, test } from '@playwright/test'
import fs from 'node:fs'
import { act, groundOnScreen, openApp, state } from './helpers'

test('city expansion adds editable space and is undoable', async ({ page }) => {
  await openApp(page, 'en')
  await act(page, "s.setMode('editor')")
  await page.getByTestId('expand-city').click()
  await expect.poll(() => state(page, (s) => s.layout.gridSize)).toBe(30)
  await page.keyboard.press('Control+z')
  await expect.poll(() => state(page, (s) => s.layout.gridSize)).toBe(20)
})

test('free placement hugs a curved avenue, and projects save and load exactly', async ({ page }) => {
  await openApp(page, 'en')
  await act(page, `
    s.setMode('editor')
    window.__store.setState({ layout: { buildings: [], roads: [], greens: [], curves: [{ id: 'c1', pts: [[1, 13], [6, 7.5], [12, 10], [19, 3]] }] } })
    s.setPlacement('free')
    s.setTool('tower')`)
  await page.waitForTimeout(2500)
  await expect(page.getByTestId('expand-city')).toBeVisible()
  for (const [gx, gz] of [[4.5, 6.8], [14.5, 6.0], [3.5, 12.6]]) {
    const p = await groundOnScreen(page, gx, gz)
    await page.mouse.move(p.x, p.y)
    await page.waitForTimeout(150)
    await page.mouse.click(p.x, p.y)
  }
  const placed = await state(page, (s) => s.layout.buildings.map((b: any) => b.rot))
  expect(placed).toHaveLength(3)
  expect(placed.some((r: number) => Math.abs(r) > 0.2)).toBe(true) // turned to follow the curve

  // overlapping the first one is refused
  const p = await groundOnScreen(page, 4.5, 6.8)
  await page.mouse.click(p.x, p.y)
  expect(await state(page, (s) => s.layout.buildings.length)).toBe(3)

  // save -> clear -> open gives the same buildings
  const [dl] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Save' }).click()])
  const before = await state(page, (s) => s.layout.buildings.map((b: any) => [b.id, b.fx, b.fz, b.rot]))
  await expect(page.locator('input[type=file]')).toHaveCount(1)
  await act(page, 's.clearAll()')
  await expect(page.locator('input[type=file]')).toHaveCount(1)
  await page.locator('input[type=file]').setInputFiles({ name: 'p.json', mimeType: 'application/json', buffer: fs.readFileSync((await dl.path())!) })
  await expect.poll(() => state(page, (s) => s.layout.buildings.map((b: any) => [b.id, b.fx, b.fz, b.rot]))).toEqual(before)
})

test('move tool picks up a building, drops it by a road, and Esc/undo put it back', async ({ page }) => {
  await openApp(page, 'en')
  await act(page, "s.setMode('editor'); s.setTool('move')")
  await page.waitForTimeout(1500)
  const id = 'demo-10'
  // clear the plot by the road: the demo's clubhouse stands where the building is dropped
  await page.evaluate(() => {
    const store = (window as any).__store
    const { layout } = store.getState()
    store.setState({ layout: { ...layout, buildings: layout.buildings.filter((b: any) => b.id !== 'demo-25') } })
  })
  await act(page, `s.startMove('${id}')`)
  const target = await groundOnScreen(page, 11.2, 14)
  await page.mouse.move(target.x, target.y)
  await page.waitForTimeout(400)
  await page.mouse.click(target.x, target.y)
  await expect.poll(() => state(page, (s) => s.moving)).toBeNull()
  const moved = await state(page, (s) => s.layout.buildings.find((b: any) => b.id === 'demo-10'))
  expect(moved.fx).toBeCloseTo(11.02, 1)
  await page.keyboard.press('Control+z')
  expect(await state(page, (s) => s.layout.buildings.find((b: any) => b.id === 'demo-10').fx)).toBeUndefined()
  await act(page, `s.startMove('${id}')`)
  await page.keyboard.press('Escape')
  expect(await state(page, (s) => s.moving)).toBeNull()
})
