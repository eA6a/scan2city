import { expect, test } from '@playwright/test'
import { openApp } from './helpers'

/**
 * Performance budget for the demo compound in the Realistic look. Draw calls and mesh counts are
 * exact even in software rendering, so regressions (e.g. un-merged buildings) fail here.
 */
test('demo compound stays inside the draw-call budget', async ({ page }) => {
  test.slow() // 120 frames at over a second each in software WebGL on a busy machine
  await openApp(page, 'en', '&quality=fixed')
  await page.waitForTimeout(4000) // let static shadows settle
  const r = await page.evaluate(async () => {
    const w = window as any
    const gl = w.__gl
    gl.info.autoReset = false
    gl.info.reset()
    let frames = 0
    let previous = 0
    const times: number[] = []
    await new Promise<void>((ok) => {
      const tick = (now: number) => {
        frames++
        if (previous) times.push(now - previous)
        previous = now
        if (times.length < 120) requestAnimationFrame(tick)
        else ok()
      }
      requestAnimationFrame(tick)
    })
    const calls = gl.info.render.calls / frames
    const ordered = [...times].sort((a, b) => a - b)
    gl.info.autoReset = true
    let meshes = 0
    w.__scene.traverse((o: any) => o.isMesh && meshes++)
    return {
      calls,
      meshes,
      frameMsP50: ordered[Math.floor(ordered.length * 0.5)],
      frameMsP95: ordered[Math.floor(ordered.length * 0.95)],
      frameMsMax: ordered.at(-1),
      sampleCount: times.length,
      renderedFrames: frames,
    }
  })
  console.log('performance sample', JSON.stringify({
    drawCallsPerFrame: Number(r.calls.toFixed(1)),
    meshes: r.meshes,
    frameMsP50: Number(r.frameMsP50?.toFixed(2)),
    frameMsP95: Number(r.frameMsP95?.toFixed(2)),
    frameMsMax: Number(r.frameMsMax?.toFixed(2)),
    sampleCount: r.sampleCount,
    renderedFrames: r.renderedFrames,
  }))
  // 311 measured; about 250 are the 11 built-in models, one call per material (15-26 each)
  expect(r.calls).toBeLessThan(340)
  expect(r.meshes).toBeLessThan(100)
})

test('scene rendering pauses while the document is hidden and resumes when visible', async ({ page }) => {
  await openApp(page, 'en', '&quality=fixed')
  await page.waitForTimeout(1500)
  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'hidden' })
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await page.waitForTimeout(500)
  const frameWhenHidden = await page.evaluate(() => (window as any).__gl.info.render.frame)
  await page.waitForTimeout(400)
  const frameStillHidden = await page.evaluate(() => (window as any).__gl.info.render.frame)
  expect(frameStillHidden).toBe(frameWhenHidden)

  await page.evaluate(() => {
    Object.defineProperty(document, 'visibilityState', { configurable: true, value: 'visible' })
    document.dispatchEvent(new Event('visibilitychange'))
  })
  await expect.poll(() => page.evaluate(() => (window as any).__gl.info.render.frame)).toBeGreaterThan(frameStillHidden)
})
