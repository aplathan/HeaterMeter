// Formatting helpers.

import { locale } from './i18n.svelte'

export function fmtTemp(v: number | null | undefined, digits = 1): string {
  if (v === null || v === undefined || Number.isNaN(v)) return '–'
  return v.toFixed(digits)
}

export function unitSymbol(u: unknown): string {
  if (u === 'C') return '°C'
  if (u === 'R') return 'Ω'
  if (u === 'A') return 'ADC'
  return '°F'
}

/** Convert a temperature to the other unit. */
export function convertTemp(v: number, to: string): number {
  return to === 'C' ? ((v - 32) * 5) / 9 : (v * 9) / 5 + 32
}

export function fmtTime(ts: number): string {
  return new Date(ts * 1000).toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' })
}

export function fmtDateTime(ts: number): string {
  return new Date(ts * 1000).toLocaleString(locale(), {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
}

export function fmtDuration(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return '–'
  const h = Math.floor(secs / 3600)
  const m = Math.floor((secs % 3600) / 60)
  if (h > 24) return `${Math.floor(h / 24)} d ${h % 24} h`
  if (h > 0) return `${h} h ${m.toString().padStart(2, '0')} min`
  return `${m} min`
}

/** Number parse helper for config values. */
export function num(v: unknown, fallback = 0): number {
  const n = typeof v === 'number' ? v : parseFloat(String(v ?? ''))
  return Number.isFinite(n) ? n : fallback
}
