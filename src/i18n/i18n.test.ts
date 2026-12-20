import { describe, expect, it } from 'vitest'
import { buildingName, translate } from './index'

describe('i18n', () => {
  it('translates with placeholders and falls back to English', () => {
    expect(translate('ar', 'Thank you, {name}!', { name: 'سارة' })).toBe('شكراً لك يا سارة!')
    expect(translate('ar', 'Some untranslated text')).toBe('Some untranslated text')
    expect(translate('en', 'Register Interest')).toBe('Register Interest')
  })

  it('names buildings in Arabic', () => {
    expect(buildingName({ name: 'Pearl Tower', nameAr: 'برج اللؤلؤ' }, 'ar')).toBe('برج اللؤلؤ')
    expect(buildingName({ name: 'Tower B' }, 'ar')).toBe('برج B')
    expect(buildingName({ name: 'Tower B' }, 'en')).toBe('Tower B')
  })
})
