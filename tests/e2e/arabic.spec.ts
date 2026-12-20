import { expect, test } from '@playwright/test'
import { act, openApp } from './helpers'

test('Arabic interface: right-to-left, translated card and lead flow', async ({ page }) => {
  await openApp(page, 'ar')
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  await expect(page.getByText('مساكن الواحة').first()).toBeVisible()
  await act(page, "s.select('demo-05')")
  await expect(page.getByRole('heading', { name: 'برج الصقر' })).toBeVisible()
  await page.getByRole('button', { name: /سجّل اهتمامك/ }).click()
  await page.getByPlaceholder('you@email.com').fill('sara@example.com')
  await page.getByPlaceholder('اسمك (اختياري)').fill('سارة العتيبي')
  await page.getByRole('button', { name: /أرسل لي الكتيّب/ }).click()
  await expect(page.getByText('شكراً لك يا سارة!')).toBeVisible()

  // switching back to English
  await act(page, 's.select(null)')
  await page.getByRole('button', { name: 'Switch to English' }).click()
  await expect(page.locator('html')).toHaveAttribute('dir', 'ltr')
})
