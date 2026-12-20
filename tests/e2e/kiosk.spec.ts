import { expect, test } from '@playwright/test'
import { act, openApp, state } from './helpers'

test('recovers by itself when the GPU drops the WebGL context', async ({ page }) => {
  await openApp(page, 'en')
  await page.evaluate(() => {
    const gl = (document.querySelector('canvas') as HTMLCanvasElement).getContext('webgl2')
    gl?.getExtension('WEBGL_lose_context')?.loseContext()
  })
  await expect(page.getByText('Resuming…')).toBeVisible()
  // reloads on its own and comes back to the showcase
  await page.waitForEvent('load', { timeout: 30_000 })
  await page.waitForFunction(() => !!(window as any).__store, null, { timeout: 60_000 })
  expect(await state(page, (s) => s.mode)).toBe('showcase')
})

test('the next visitor gets a clean slate when the attract screen starts', async ({ page }) => {
  await openApp(page, 'en')
  // a load of over 60 s counts as idle: the attract screen may be on already, and only its start resets
  await act(page, "s.setAttract(false); s.select('demo-05'); s.setAttract(true)")
  expect(await state(page, (s) => [s.attract, s.selectedId, s.lang])).toEqual([true, null, 'ar'])
  // long-press / right-click menu is suppressed outside form fields
  const prevented = await page.evaluate(() => {
    const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true })
    document.body.dispatchEvent(e)
    return e.defaultPrevented
  })
  expect(prevented).toBe(true)
})
