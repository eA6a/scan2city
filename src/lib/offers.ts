import type { Offer } from './types'

const KEY = 'mpb.offers.v1'

export function loadOffers(): Offer[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? '[]')
    return Array.isArray(list) ? list : []
  } catch {
    return []
  }
}

export function saveOffer(offer: Offer): Offer[] {
  let list = [offer, ...loadOffers()]
  // Thumbnails are small but storage is ~5 MB: keep the newest 60 with images.
  list = list.map((o, i) => (i < 60 ? o : { ...o, thumb: '' }))
  try {
    localStorage.setItem(KEY, JSON.stringify(list))
  } catch {
    try {
      localStorage.setItem(KEY, JSON.stringify(list.map((o) => ({ ...o, thumb: '' }))))
    } catch {
      // storage blocked: the offer still lives in this session
    }
  }
  return list
}

export function clearOffers() {
  try {
    localStorage.removeItem(KEY)
  } catch {
    // ignore
  }
}

const cell = (v: string | number) => {
  const s = String(v)
  const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s
  return `"${safe.replace(/"/g, '""')}"`
}

export function offersToCsv(offers: Offer[], packageName: (id: string) => string): string {
  const header = ['Ref', 'Company', 'Contact', 'Email', 'Phone', 'Project', 'Location', 'Package', 'Timeline', 'Residences', 'Buildings', 'Notes', 'Captured At']
  const rows = offers.map((o) => [o.ref, o.company, o.contact, o.email, o.phone, o.project, o.location, packageName(o.packageId), o.timeline, o.residences, o.buildings, o.notes, o.createdAt])
  return [header, ...rows].map((r) => r.map(cell).join(',')).join('\r\n')
}
