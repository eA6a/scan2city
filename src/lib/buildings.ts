import type { BuildingType } from './types'

export interface BuildingDef {
  type: BuildingType
  /** home = residences, amenity = park, infra = roads & parking (not selectable in showcase). */
  kind: 'home' | 'amenity' | 'infra'
  label: string
  units: number
  /** Footprint in cells (x by z). */
  w: number
  d: number
  blurb: string
  bedrooms: string
  /** Card facts for non-residential buildings. */
  facts?: { value: string; label: string }[]
}

export const BUILDINGS: Record<BuildingType, BuildingDef> = {
  tower: {
    type: 'tower',
    kind: 'home',
    label: 'Tower',
    units: 120,
    w: 2,
    d: 2,
    blurb: 'High-rise apartments with sea views and a sky lounge.',
    bedrooms: '1–3 BR',
  },
  midrise: {
    type: 'midrise',
    kind: 'home',
    label: 'Mid-Rise',
    units: 40,
    w: 2,
    d: 2,
    blurb: 'Boutique terraced apartments around a shaded courtyard.',
    bedrooms: '2–3 BR',
  },
  villa: {
    type: 'villa',
    kind: 'home',
    label: 'Villa Block',
    units: 3,
    w: 3,
    d: 2,
    blurb: 'Three private villas with gardens, pools and roof terraces.',
    bedrooms: '4–5 BR',
  },
  amenity: {
    type: 'amenity',
    kind: 'amenity',
    label: 'Park',
    units: 0,
    w: 3,
    d: 3,
    blurb: 'Landscaped park with fountain, shaded pavilion and kids’ play.',
    bedrooms: 'Amenity',
  },
  roundabout: {
    type: 'roundabout',
    kind: 'infra',
    label: 'Roundabout',
    units: 0,
    w: 3,
    d: 3,
    blurb: 'Landscaped roundabout that keeps traffic flowing.',
    bedrooms: '',
  },
  mosque: {
    type: 'mosque',
    kind: 'amenity',
    label: 'Mosque',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Community mosque with a shaded courtyard, a short walk from every home.',
    bedrooms: '',
    facts: [
      { value: '600', label: 'Worshippers' },
      { value: '5 min', label: 'Walk' },
    ],
  },
  mall: {
    type: 'mall',
    kind: 'amenity',
    label: 'Mall',
    units: 0,
    w: 3,
    d: 3,
    blurb: 'Neighbourhood mall: supermarket, cafés, pharmacy and a family entertainment centre.',
    bedrooms: '',
    facts: [
      { value: '60+', label: 'Shops' },
      { value: '10–12', label: 'Open daily' },
    ],
  },
  school: {
    type: 'school',
    kind: 'amenity',
    label: 'School',
    units: 0,
    w: 3,
    d: 2,
    blurb: 'Bilingual school from kindergarten to grade 12, with sports courts.',
    bedrooms: '',
    facts: [
      { value: 'KG–12', label: 'Grades' },
      { value: '900', label: 'Students' },
    ],
  },
  construction: {
    type: 'construction',
    kind: 'home',
    label: 'Tower · Phase 2',
    units: 120,
    w: 2,
    d: 2,
    blurb: 'Next phase under construction. Register now for priority choice of units.',
    bedrooms: '1–3 BR',
  },
  najdi: {
    type: 'najdi',
    kind: 'home',
    label: 'Najdi Villa',
    units: 1,
    w: 2,
    d: 2,
    blurb: 'Standalone Najdi-style villa: walled courtyard, majlis, crenellated roof terrace, palms and a private pool.',
    bedrooms: '5–6 BR',
  },
  townhouse: {
    type: 'townhouse',
    kind: 'home',
    label: 'Townhouses',
    units: 4,
    w: 3,
    d: 2,
    blurb: 'Row of four Salmani-style townhouses with front courtyards, shaded parking and roof terraces.',
    bedrooms: '3–4 BR',
  },
  souq: {
    type: 'souq',
    kind: 'amenity',
    label: 'Souq',
    units: 0,
    w: 3,
    d: 2,
    blurb: 'Traditional souq of shaded arcades and a courtyard: dates, oud, cafés and crafts.',
    bedrooms: '',
    facts: [
      { value: '40+', label: 'Shops' },
      { value: '4pm–12am', label: 'Open daily' },
    ],
  },
  office: {
    type: 'office',
    kind: 'amenity',
    label: 'Office Tower',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Grade-A offices behind a mashrabiya screen, with a ground-floor café and prayer rooms.',
    bedrooms: '',
    facts: [
      { value: '18', label: 'Floors' },
      { value: 'Grade A', label: 'Offices' },
    ],
  },
  gate: {
    type: 'gate',
    kind: 'amenity',
    label: 'Compound Gate',
    units: 0,
    w: 3,
    d: 1,
    blurb: 'Grand Najdi-style entrance with 24/7 security, a palm-lined median and welcome walls.',
    bedrooms: '',
    facts: [
      { value: '24/7', label: 'Security' },
      { value: '2', label: 'Lanes' },
    ],
  },
  clubhouse: {
    type: 'clubhouse',
    kind: 'amenity',
    label: 'Clubhouse & Padel',
    units: 0,
    w: 3,
    d: 2,
    blurb: 'Residents’ club: three shaded padel courts, gym, family café and a pool with a kids’ splash area.',
    bedrooms: '',
    facts: [
      { value: '3', label: 'Padel courts' },
      { value: '6am–12am', label: 'Open daily' },
    ],
  },
  clinic: {
    type: 'clinic',
    kind: 'amenity',
    label: 'Family Clinic',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Family polyclinic with paediatrics, dental and a pharmacy, steps from every home.',
    bedrooms: '',
    facts: [
      { value: '7 days', label: 'Open' },
      { value: '5 min', label: 'Walk' },
    ],
  },
  hotel: {
    type: 'hotel',
    kind: 'amenity',
    label: 'Heritage Hotel',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Boutique Najdi heritage hotel: courtyard pool, palm garden and a rooftop majlis for your guests.',
    bedrooms: '',
    facts: [
      { value: '48', label: 'Keys' },
      { value: '5★', label: 'Boutique' },
    ],
  },
  sales: {
    type: 'sales',
    kind: 'amenity',
    label: 'Sales Pavilion',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Sales gallery with a walk-around masterplan model, an immersive media wall and show-home tours.',
    bedrooms: '',
    facts: [
      { value: '1:200', label: 'Scale model' },
      { value: '10am–10pm', label: 'Open daily' },
    ],
  },
  expo: {
    type: 'expo',
    kind: 'amenity',
    label: 'Exhibition Centre',
    units: 0,
    w: 5,
    d: 4,
    blurb: 'Exhibition and convention centre: four halls round a courtyard of event tents, built for shows like Cityscape.',
    bedrooms: '',
    facts: [
      { value: '4', label: 'Halls' },
      { value: '70,000 m²', label: 'Indoor space' },
    ],
  },
  parking: {
    type: 'parking',
    kind: 'infra',
    label: 'Parking',
    units: 0,
    w: 2,
    d: 2,
    blurb: 'Shaded visitor parking.',
    bedrooms: '',
  },
}

export const BUILDING_ORDER: BuildingType[] = ['tower', 'midrise', 'villa', 'najdi', 'townhouse', 'amenity']

export const GRID = 20
export const MAX_GRID_SIZE = 60
export const GRID_EXPANSION_STEP = 10
