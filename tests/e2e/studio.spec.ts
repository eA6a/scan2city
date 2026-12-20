import { expect, test, type Page } from '@playwright/test'
import fs from 'node:fs'
import { act, openApp, state } from './helpers'
import { pngPixel, towerGlb } from './fixtures'

async function openStudio(page: Page) {
  await act(page, `s.setMode('editor')`)
  await page.getByTestId('open-studio').click()
  await expect(page.getByTestId('studio')).toBeVisible()
}

/** Apply restarts the app; wait for the new page to be up. */
async function applyAndReload(page: Page) {
  await Promise.all([page.waitForEvent('load'), page.getByTestId('studio-apply').click()])
  await page.waitForFunction(() => !!(window as unknown as { __store?: unknown; __screenOf?: unknown }).__store && !!(window as unknown as { __screenOf?: unknown }).__screenOf, undefined, { timeout: 60_000 })
  await page.waitForTimeout(2500)
}

test('the booth team brands the app, imports a price list and an architect’s model, then applies the pack', async ({ page }) => {
  test.setTimeout(540_000) // took 5.9 min with software rendering
  await openApp(page, 'en')
  await openStudio(page)

  // brand
  await page.getByLabel('Project name (English)').fill('Al Noor Towers')
  await page.getByLabel('Project name (Arabic)').fill('أبراج النور')
  await page.setInputFiles('[data-testid=logo-input]', { name: 'logo.png', mimeType: 'image/png', buffer: pngPixel() })

  // price list (Arabic status words, spaces in the price, one bad row, one unknown building)
  await page.getByTestId('studio-tab-prices').click()
  await page.setInputFiles('[data-testid=price-input]', {
    name: 'prices.csv',
    mimeType: 'text/csv',
    buffer: Buffer.from('﻿building;unit;floor;layout;indoor_m2;outdoor_m2;price_sar;status;view\nPearl Tower;1203;12;2br;110;8;1 999 000;متاح;Sea view\nPearl Tower;1204;12;2br;119;6;abc;sold;\nNope Tower;101;1;1br;84;6;1;sold;\n'),
  })
  await expect(page.getByTestId('price-result')).toContainText('1 homes updated')
  await expect(page.getByTestId('studio')).toContainText('Line 3')

  // architect's model for Pearl Tower: shows up in the plan right away
  await page.getByTestId('studio-tab-models').click()
  await page.setInputFiles('[data-testid=model-input-demo-01]', { name: 'pearl.glb', mimeType: 'model/gltf-binary', buffer: towerGlb() })
  await expect(page.getByTestId('model-file-demo-01')).toContainText('pearl.glb')
  expect(await state(page, (s) => s.exhibitorModels.length)).toBe(1)

  // floor plan image + trace for the tower 2-bedroom
  await page.getByTestId('studio-tab-plans').click()
  await page.setInputFiles('[data-testid="plan-input-tower:2br"]', { name: 'plan.png', mimeType: 'image/png', buffer: pngPixel() })
  await page.getByTestId('trace-tower:2br').click()
  await expect(page.getByTestId('plan-tracer')).toBeVisible({ timeout: 60_000 }) // lazy chunk
  await page.getByTestId('trace-start-standard').click()
  await page.getByTestId('trace-save').click()
  await expect(page.getByTestId('plan-tracer')).toBeHidden()
  await expect(page.getByTestId('studio')).toContainText('3D from your plan')

  // export the pack, then apply it on this screen
  await page.getByTestId('studio-tab-packs').click()
  await page.getByTestId('pack-save-plan').click()
  const [dl] = await Promise.all([page.waitForEvent('download'), page.getByTestId('pack-export').click()])
  const mpb = fs.readFileSync((await dl.path())!)
  expect(mpb.subarray(0, 2).toString()).toBe('PK')
  await applyAndReload(page)

  // after the restart: the exhibitor's name, prices, view, plan image and model are in force
  expect(await page.title()).toContain('أبراج النور')
  await act(page, `s.setLang('en')`)
  await expect(page.getByText('Al Noor Towers').first()).toBeVisible()
  expect(await state(page, (s) => s.exhibitorModels.length)).toBe(1)
  await act(page, `s.select('demo-01'); s.openExplore('demo-01')`)
  await expect(page.getByTestId('explore-view-model')).toBeVisible()
  await expect.poll(() => state(page, (s) => s.explore.view)).toBe('model')
  const modelAsset = await state(page, (s) => s.exhibitorModels[0].asset)
  await act(page, 's.exploreFloor(12)')
  await expect.poll(
    () =>
      page.evaluate((asset) => {
        let planes = 0
        const scene = (window as any).__scene
        scene.traverse((root: any) => {
          if (root.name !== `exhibitor-model:${asset}`) return
          root.traverse((o: any) => {
            const materials = Array.isArray(o.material) ? o.material : [o.material]
            for (const material of materials) planes = Math.max(planes, material?.clippingPlanes?.length ?? 0)
          })
        })
        return planes
      }, modelAsset),
  ).toBe(2)
  await page.getByTestId('explore-view-layout').click()
  await expect.poll(() => state(page, (s) => s.explore.view)).toBe('layout')
  await page.getByTestId('explore-view-model').click()
  await act(page, "s.exploreUnit('demo-01:1203')")
  const panel = page.getByTestId('explore-panel')
  await expect(panel).toContainText('SAR 1,999,000')
  await expect(panel).toContainText('Sea view')
  await expect(panel).toContainText('110')
  await expect(panel).toContainText('8')
  await expect(page.getByTestId('architect-plan')).toBeVisible()
})

test('a pack exported on one computer imports on another', async ({ page, browser }) => {
  await openApp(page, 'en')
  await openStudio(page)
  await page.getByLabel('Project name (English)').fill('Sedra Gardens')
  await page.getByTestId('studio-tab-packs').click()
  const [dl] = await Promise.all([page.waitForEvent('download'), page.getByTestId('pack-export').click()])
  const file = test.info().outputPath('exhibitor.mpb')
  await dl.saveAs(file)
  // the office laptop is done; only one screen renders at a time in the test browser
  await page.close()

  // a fresh browser profile = the booth kiosk
  const kiosk = await (await browser.newContext({ viewport: { width: 1280, height: 800 } })).newPage()
  await kiosk.bringToFront()
  await openApp(kiosk, 'en')
  await openStudio(kiosk)
  await kiosk.getByTestId('studio-tab-packs').click()
  await kiosk.setInputFiles('[data-testid=pack-import]', file)
  await expect(kiosk.getByTestId('studio')).toContainText('Imported “')
  await applyAndReload(kiosk)
  await act(kiosk, `s.setLang('en')`)
  await expect(kiosk.getByText('Sedra Gardens').first()).toBeVisible()
})
