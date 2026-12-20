/**
 * What we sell to exhibitors. Shown on the "Get a proposal" form and the generated proposal.
 * Prices are left null on purpose: null shows "Custom quote". Set a number (SAR) to print a price.
 */
export interface OfferPackage {
  id: string
  name: string
  tagline: string
  includes: string[]
  timeline: string
  priceSar: number | null
}

export const seller = {
  name: 'Master Plan Builder',
  tagline: 'Interactive master plans that turn booth visitors into leads',
  /** Shown on the proposal only when filled in. */
  contactName: '',
  email: '',
  phone: '',
  website: '',
  /** Where proposals are generated, printed in the footer when no contact details are set. */
  preparedAt: 'Cityscape Global 2026',
}

export const PACKAGES: OfferPackage[] = [
  {
    id: 'booth',
    name: 'Booth Kit',
    tagline: 'Your compound on your touchscreen',
    includes: [
      'Your compound built and branded in the master plan builder',
      'Touchscreen showcase with attract mode',
      'Lead capture with CSV export for the sales team',
    ],
    timeline: 'About 1 week',
    priceSar: null,
  },
  {
    id: 'real-site',
    name: 'Real-World Site',
    tagline: 'Your real plot in its real neighbourhood',
    includes: [
      'Everything in Booth Kit',
      'Your actual plot with surrounding streets, buildings and landmarks (open map data)',
      'Your architect’s building models and live unit inventory',
      'Arabic and English, sun at the real golden-hour angle',
    ],
    timeline: '2–3 weeks',
    priceSar: null,
  },
  {
    id: 'twin',
    name: 'Digital Twin',
    tagline: 'Photoreal capture, everywhere you sell',
    includes: [
      'Everything in Real-World Site',
      'Drone capture of the site as a photoreal Gaussian splat',
      '“View from your floor” panoramas for every building',
      'Deployment to sales centre, website and visitor phones, plus CRM sync',
    ],
    timeline: '4–6 weeks',
    priceSar: null,
  },
]

export const TIMELINES = ['Next event', 'Within 1 month', '1–3 months', '3–6 months', 'Just exploring']
