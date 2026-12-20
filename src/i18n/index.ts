import { useStore } from '../store/useStore'
import { AR } from './ar'

export type Lang = 'en' | 'ar'

/**
 * Tiny i18n: the English text is the key, Arabic lives in ./ar.ts.
 * Missing translations fall back to English, so nothing ever renders blank.
 * Placeholders: t('Thank you, {name}!', { name })
 */
export function translate(lang: Lang, key: string, vars?: Record<string, string | number>) {
  let s = lang === 'ar' ? (AR[key] ?? key) : key
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v))
  return s
}

export function useT() {
  const lang = useStore((s) => s.lang)
  return (key: string, vars?: Record<string, string | number>) => translate(lang, key, vars)
}

/** Pick the Arabic variant of a data field when Arabic is on and one exists. */
export function useLocal() {
  const lang = useStore((s) => s.lang)
  return (en: string, ar?: string) => (lang === 'ar' && ar ? ar : en)
}

export function applyLang(lang: Lang) {
  const root = document.documentElement
  root.lang = lang
  root.dir = lang === 'ar' ? 'rtl' : 'ltr'
}

const LETTER_NAME = /^(.*) ([A-Z])$/

/** Display name of a building: Arabic name if given, else translate "Tower B" -> "برج B". */
export function buildingName(b: { name: string; nameAr?: string }, lang: Lang) {
  if (lang !== 'ar') return b.name
  if (b.nameAr) return b.nameAr
  const m = b.name.match(LETTER_NAME)
  return m ? `${translate('ar', m[1])} ${m[2]}` : b.name
}
