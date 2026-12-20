/**
 * Sales inventory settings for the building explorer and unit tours.
 *
 * Every number here is ILLUSTRATIVE demo content for the fictional "Al Waha Residences".
 * Replace with the developer's real price list and availability before showing a real project.
 */
export const inventory = {
  /** Show prices on unit cards. Set false to show "Price on request" instead. */
  showPrices: true,
  currency: 'SAR',
  /** Base price per m² of internal area, by building type (SAR). */
  ratePerSqm: { tower: 7400, construction: 6600, midrise: 6300 } as Record<string, number>,
  /** Each floor up adds this share to the price (0.008 = +0.8% per floor). */
  floorPremium: 0.008,
  /** Villa prices by layout (SAR); each villa varies a little around these. */
  villaPrice: { villa4: 3_150_000, villa5: 3_780_000 } as Record<string, number>,
  /** Share of units shown as sold / reserved (the rest are available). */
  statusMix: { sold: 0.24, reserved: 0.12 },
  /** Off-plan phases sell less at launch. */
  offPlanStatusMix: { sold: 0.06, reserved: 0.1 },
}

export const STATUS_COLORS = {
  available: '#2f9e6b',
  reserved: '#e0a33a',
  sold: '#a8a29e',
} as const

/** One colour per layout for the "colour by layout" view. */
export const KIND_COLORS = {
  '1br': '#5b8def',
  '2br': '#2fa5a0',
  '3br': '#8b6fd8',
  villa4: '#d9894b',
  villa5: '#c8604a',
} as const
