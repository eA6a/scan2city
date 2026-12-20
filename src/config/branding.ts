/**
 * Exhibitor branding. Change any value here and the whole app follows:
 * header, CTA buttons, lead sheet, selection ring and confetti all read from it.
 */
export interface Branding {
  /** URL of a logo image (e.g. "/logo.svg" in /public). null = built-in mark tinted with brandColor. */
  logo: string | null
  /** The single accent color for the app. Any hex works; text on it auto-switches to black or white. */
  brandColor: string
  projectName: string
  tagline: string
  /** Developer / exhibitor name shown under the project name. */
  developer: string
  /** Arabic versions, shown when the interface is in Arabic. */
  projectNameAr: string
  taglineAr: string
  developerAr: string
  /** Language the booth opens in. Visitors can switch with the عربي / EN button. */
  defaultLanguage: 'ar' | 'en'
  /** Where the brochure QR code points. Leave empty to encode a confirmation message instead. */
  brochureUrl: string
  /** Seconds without a touch in showcase before the attract screen starts. */
  idleSeconds: number
  /** Optional PIN that guards the exhibitor studio (empty = no PIN). */
  staffPin: string
}

export const branding: Branding = {
  logo: null,
  brandColor: '#C8734A',
  projectName: 'Al Waha Residences',
  tagline: 'Golden-hour living by the water',
  developer: 'Raml Development Co.',
  projectNameAr: 'مساكن الواحة',
  taglineAr: 'حياة ذهبية على ضفاف الماء',
  developerAr: 'شركة رمل للتطوير',
  defaultLanguage: 'ar',
  brochureUrl: '',
  idleSeconds: 60,
  staffPin: '',
}
