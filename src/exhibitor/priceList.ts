import type { Inventory, UnitStatus } from '../lib/inventory'
import type { UnitRow } from './pack'

/**
 * The exhibitor's price list as a spreadsheet: download a template filled with the current
 * units, edit it in Excel / Google Sheets, upload it back. Tolerant of what spreadsheets do:
 * BOM, ; or , separators, quoted cells, Arabic headers and Arabic status words.
 */

export const PRICE_COLUMNS = ['building', 'unit', 'floor', 'layout', 'bedrooms', 'bathrooms', 'indoor_m2', 'outdoor_m2', 'price_sar', 'status', 'view'] as const

const HEADER_ALIASES: Record<string, (typeof PRICE_COLUMNS)[number]> = {
  building: 'building',
  'building name': 'building',
  المبنى: 'building',
  unit: 'unit',
  'unit no': 'unit',
  'unit number': 'unit',
  الوحدة: 'unit',
  'رقم الوحدة': 'unit',
  floor: 'floor',
  floor_no: 'floor',
  'floor number': 'floor',
  level: 'floor',
  story: 'floor',
  الدور: 'floor',
  الطابق: 'floor',
  layout: 'layout',
  layout_type: 'layout',
  'unit type': 'layout',
  type: 'layout',
  التصميم: 'layout',
  bedrooms: 'bedrooms',
  beds: 'bedrooms',
  'غرف النوم': 'bedrooms',
  bathrooms: 'bathrooms',
  baths: 'bathrooms',
  'دورات المياه': 'bathrooms',
  area: 'indoor_m2',
  area_m2: 'indoor_m2',
  indoor: 'indoor_m2',
  indoor_m2: 'indoor_m2',
  'indoor area': 'indoor_m2',
  'indoor area m2': 'indoor_m2',
  interior: 'indoor_m2',
  interior_m2: 'indoor_m2',
  'interior area': 'indoor_m2',
  internal: 'indoor_m2',
  internal_m2: 'indoor_m2',
  'area (m2)': 'indoor_m2',
  المساحة: 'indoor_m2',
  'المساحة الداخلية': 'indoor_m2',
  outdoor: 'outdoor_m2',
  outdoor_m2: 'outdoor_m2',
  'outdoor area': 'outdoor_m2',
  outdoor_area_m2: 'outdoor_m2',
  external_m2: 'outdoor_m2',
  'external area': 'outdoor_m2',
  balcony: 'outdoor_m2',
  الشرفة: 'outdoor_m2',
  'المساحة الخارجية': 'outdoor_m2',
  price: 'price_sar',
  price_sar: 'price_sar',
  'price (sar)': 'price_sar',
  السعر: 'price_sar',
  status: 'status',
  الحالة: 'status',
  view: 'view',
  الإطلالة: 'view',
}

const STATUS_WORDS: Record<string, UnitStatus> = {
  available: 'available',
  free: 'available',
  open: 'available',
  متاح: 'available',
  متاحة: 'available',
  reserved: 'reserved',
  hold: 'reserved',
  booked: 'reserved',
  محجوز: 'reserved',
  محجوزة: 'reserved',
  sold: 'sold',
  مباع: 'sold',
  مباعة: 'sold',
}

const csvCell = (v: string | number) => {
  const s = String(v)
  return /[",;\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s
}

/** A template with one row per home in the given buildings, pre-filled with today's values. */
export function priceTemplate(invs: Inventory[]): string {
  const rows = [PRICE_COLUMNS.join(',')]
  for (const inv of invs)
    for (const u of inv.units)
      rows.push(
        [inv.building.name, u.code, u.floor, u.kind, u.bedrooms, u.bathrooms, u.area, u.outdoor, u.price, u.status, u.viewOverride ?? '']
          .map(csvCell)
          .join(','),
      )
  // BOM so Excel opens Arabic text correctly
  return '﻿' + rows.join('\r\n')
}

/** Split CSV text into rows of cells (RFC 4180 quotes; separator auto-detected). */
export function parseCsv(text: string): string[][] {
  const src = text.replace(/^﻿/, '')
  const firstLine = src.split(/\r?\n/, 1)[0] ?? ''
  const sep = (firstLine.match(/;/g)?.length ?? 0) > (firstLine.match(/,/g)?.length ?? 0) ? ';' : firstLine.includes('\t') && !firstLine.includes(',') ? '\t' : ','
  const rows: string[][] = []
  let row: string[] = []
  let cell = ''
  let quoted = false
  for (let i = 0; i < src.length; i++) {
    const c = src[i]
    if (quoted) {
      if (c === '"' && src[i + 1] === '"') {
        cell += '"'
        i++
      } else if (c === '"') quoted = false
      else cell += c
      continue
    }
    if (c === '"' && cell === '') quoted = true
    else if (c === sep) {
      row.push(cell)
      cell = ''
    } else if (c === '\n' || c === '\r') {
      if (c === '\r' && src[i + 1] === '\n') i++
      row.push(cell)
      if (row.some((x) => x.trim() !== '')) rows.push(row)
      row = []
      cell = ''
    } else cell += c
  }
  row.push(cell)
  if (row.some((x) => x.trim() !== '')) rows.push(row)
  return rows
}

export interface PriceListResult {
  rows: UnitRow[]
  errors: { line: number; message: string }[]
  /** Rows whose building/unit is not in the current plan. */
  unknown: number
}

export interface KnownUnit {
  floor: number
  layout: string
}

/** Numbers as people type them: "1,250,000", "1 250 000", "١٢٥٠٠٠٠", "SAR 950000". */
export function parseNumber(s: string): number | undefined {
  const western = s.replace(/[٠-٩]/g, (d) => String('٠١٢٣٤٥٦٧٨٩'.indexOf(d))).replace(/[٫]/g, '.')
  const cleaned = western.replace(/[^\d.-]/g, '')
  if (!cleaned) return undefined
  const n = Number(cleaned)
  return Number.isFinite(n) ? n : undefined
}

/**
 * Read an uploaded price list. `known(building, unit)` says whether the home exists in the
 * current plan; unknown rows are counted and skipped rather than failing the import.
 */
export function readPriceList(text: string, known: (building: string, unit: string) => boolean | KnownUnit): PriceListResult {
  const table = parseCsv(text)
  const out: PriceListResult = { rows: [], errors: [], unknown: 0 }
  if (!table.length) {
    out.errors.push({ line: 1, message: 'The file is empty' })
    return out
  }
  const head = table[0].map((h) => HEADER_ALIASES[h.trim().toLowerCase()] ?? HEADER_ALIASES[h.trim()])
  const col = (name: (typeof PRICE_COLUMNS)[number]) => head.indexOf(name)
  if (col('building') < 0 || col('unit') < 0) {
    out.errors.push({ line: 1, message: 'Columns "building" and "unit" are required (download the template to start)' })
    return out
  }
  for (let i = 1; i < table.length; i++) {
    const r = table[i]
    const get = (name: (typeof PRICE_COLUMNS)[number]) => (col(name) >= 0 ? (r[col(name)] ?? '').trim() : '')
    const building = get('building')
    const unit = get('unit')
    const line = i + 1
    if (!building || !unit) {
      out.errors.push({ line, message: 'Missing building or unit' })
      continue
    }
    const unitInfo = known(building, unit)
    if (!unitInfo) {
      out.unknown++
      continue
    }
    let validUnitInfo = true
    const expected = typeof unitInfo === 'boolean' ? undefined : unitInfo
    const floor = get('floor')
    if (floor) {
      const actual = parseNumber(floor)
      if (actual === undefined || !Number.isInteger(actual) || actual < 0 || actual > 200) {
        out.errors.push({ line, message: `floor "${floor}" is not a valid whole number` })
        validUnitInfo = false
      } else if (expected && actual !== expected.floor) {
        out.errors.push({ line, message: `floor "${floor}" does not match unit ${unit} (floor ${expected.floor})` })
        validUnitInfo = false
      }
    }
    const layout = get('layout')
    if (layout && expected && normalizeLayout(layout) !== normalizeLayout(expected.layout)) {
      out.errors.push({ line, message: `layout "${layout}" does not match unit ${unit} (${expected.layout})` })
      validUnitInfo = false
    }
    if (!validUnitInfo) continue
    const row: UnitRow = { building, unit }
    const num = (name: (typeof PRICE_COLUMNS)[number], key: 'bedrooms' | 'bathrooms' | 'area' | 'outdoor' | 'price', min: number, max: number) => {
      const raw = get(name)
      if (!raw) return true
      const n = parseNumber(raw)
      if (n === undefined || n < min || n > max) {
        out.errors.push({ line, message: `${name} "${raw}" is not a valid number` })
        return false
      }
      row[key] = n
      return true
    }
    const ok = [num('bedrooms', 'bedrooms', 0, 12), num('bathrooms', 'bathrooms', 0, 12), num('indoor_m2', 'area', 10, 5000), num('outdoor_m2', 'outdoor', 0, 5000), num('price_sar', 'price', 0, 1e9)].every(Boolean)
    const st = get('status')
    if (st) {
      const s = STATUS_WORDS[st.toLowerCase()] ?? STATUS_WORDS[st]
      if (!s) {
        out.errors.push({ line, message: `status "${st}" should be available, reserved or sold` })
        continue
      }
      row.status = s
    }
    const view = get('view')
    if (view) row.view = view
    if (ok) out.rows.push(row)
  }
  return out
}

const normalizeLayout = (value: string) => value.trim().toLowerCase().replace(/[\s_-]+/g, '')
