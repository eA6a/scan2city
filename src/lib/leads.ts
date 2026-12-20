import type { Lead } from './types'

const STORAGE_KEY = 'mpb.leads.v1'

export function loadLeads(): Lead[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    const list = raw ? JSON.parse(raw) : []
    return Array.isArray(list) ? list : []
  } catch {
    return []
  }
}

export function saveLead(lead: Lead): Lead[] {
  const list = [lead, ...loadLeads()]
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list))
  } catch {
    // Storage full or blocked: the lead still shows in this session's list.
  }
  return list
}

export function clearLeads() {
  try {
    localStorage.removeItem(STORAGE_KEY)
  } catch {
    // ignore
  }
}

const csvCell = (v: string) => {
  // Neutralize spreadsheet formula injection, then quote.
  const safe = /^[=+\-@\t\r]/.test(v) ? `'${v}` : v
  return `"${safe.replace(/"/g, '""')}"`
}

export function leadsToCsv(leads: Lead[]): string {
  const header = ['Name', 'Email', 'Interested In', 'Type', 'Unit', 'Project', 'Captured At']
  const rows = leads.map((l) => [l.name, l.email, l.buildingName, l.buildingType, l.unit ?? '', l.project, l.createdAt])
  return [header, ...rows].map((r) => r.map(csvCell).join(',')).join('\r\n')
}

export const isEmail = (s: string) => /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(s.trim())
