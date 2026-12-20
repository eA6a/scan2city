import { readFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'

/** A level 40 m platform, 12 m above the CRS's zero, in the middle of the Port Waikato tileset. */
const corners = [[-20, -20], [20, -20], [20, 20], [-20, 20]].map(([e, n], i) => `<P id="${i + 1}">${5860319 + n} ${1752639 + e} 12</P>`)
const PLATFORM = `<LandXML xmlns="http://www.landxml.org/schema/LandXML-1.2"><Units><Metric linearUnit="meter"/></Units><CoordinateSystem epsgCode="2193"/><Surfaces><Surface name="Platform"><Definition surfType="TIN"><Pnts>${corners.join('')}</Pnts><Faces><F>1 2 3</F><F>1 3 4</F></Faces></Definition></Surface></Surfaces></LandXML>`

test('a design file is placed, compared with the ground and exported', async ({ page }) => {
  test.setTimeout(600_000)
  await page.goto('/')
  const panel = page.locator('[data-engineering-panel]')
  // clicks go through the DOM: software rendering keeps Playwright's stability check waiting
  const click = async (selector: string) => {
    await page.locator(selector).first().waitFor({ timeout: 120_000 })
    await page.locator(selector).first().evaluate((e: HTMLElement) => e.click())
  }
  await click('[data-engineering-open]')
  await click('[data-tab="import"]')
  await page.setInputFiles('[data-import-file]', { name: 'platform.xml', mimeType: 'application/xml', buffer: Buffer.from(PLATFORM) })
  await click('[data-run="import"]')
  await expect(panel.locator('[data-import-result="crs"]')).toBeVisible({ timeout: 120_000 })

  await click('[data-run="earthwork"]')
  const result = panel.locator('[data-earthwork-result]')
  await expect(result).toContainText('100.0 %', { timeout: 120_000 })
  const numbers = (await result.innerText()).match(/[\d,.]+ m³/g)!.map((s) => parseFloat(s.replace(/,/g, '')))
  expect(numbers[0] + numbers[1]).toBeGreaterThan(0)

  const save = async (source: string, format: string) => {
    await click('[data-tab="export"]')
    await page.locator('[data-export-source]').evaluate((e: HTMLSelectElement, v) => {
      e.value = v
      e.dispatchEvent(new Event('change', { bubbles: true }))
    }, source)
    const download = page.waitForEvent('download', { timeout: 120_000 })
    await click(`[data-export="${format}"]`)
    const file = await download
    return { name: file.suggestedFilename(), bytes: readFileSync(await file.path()) }
  }
  const dxf = await save('file', 'dxf')
  expect(dxf.name).toBe('platform.dxf')
  expect(dxf.bytes.toString()).toContain('1752619.0000')
  const map = await save('map', 'geotiff')
  expect(map.name).toBe('cut-fill.tif')
  expect(map.bytes.subarray(0, 4).toString('latin1')).toBe('II*\0')
  const ground = await save('ground', 'asc')
  expect(ground.bytes.toString()).toMatch(/^ncols \d+\nnrows \d+\n/)

  // scan to BIM
  await click('[data-tab="bim"]')
  await click('[data-run="buildings"]')
  await expect(panel.locator('[data-buildings-table] tbody tr').first()).toBeVisible({ timeout: 120_000 })
  const model = async (format: string) => {
    const download = page.waitForEvent('download', { timeout: 120_000 })
    await click(`[data-export="${format}"]`)
    const file = await download
    return { name: file.suggestedFilename(), bytes: readFileSync(await file.path()) }
  }
  const ifc = await model('ifc')
  expect(ifc.name).toMatch(/-buildings\.ifc$/)
  const text = ifc.bytes.toString()
  for (const part of ['=IFCBUILDING(', '=IFCWALL(', '=IFCROOF(', '=IFCMAPCONVERSION(']) expect(text).toContain(part)
  const city = await model('cityjson')
  expect(city.name).toMatch(/-buildings\.city\.json$/)
  const rows = await panel.locator('[data-buildings-table] tbody tr').count()
  expect(Object.keys(JSON.parse(city.bytes.toString()).CityObjects).length).toBeGreaterThanOrEqual(rows)
})
