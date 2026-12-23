// When will the food be ready? A big piece of meat does not warm up evenly:
// at 60-72 °C the water evaporating from its surface takes as much heat as the
// grill gives, and the temperature stands still for hours. Continuing the
// present rise in a straight line is therefore hours too early.
//
// The estimate compares with earlier hams: how long did they take from this
// temperature to the target? The speed of the rise at the start did not
// predict the end in them, so it is not used.

import { fmtTime } from './format'

/** °C */
const AT = [5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 62, 64, 66, 68, 70, 72, 74, 76, 78]

/** Christmas hams in a kamado at 100-135 °C, read from their graphs: hours
 *  when each temperature was reached. A ham taken out just before 74 °C is
 *  counted as an hour from it. Two hams a year; `null` = not measured. */
export const HAMS: { cook: string; h: (number | null)[] }[] = [
  { cook: '2019', h: [null, null, 0, 0.3, 0.6, 0.9, 1.3, 1.7, 2.2, 2.9, 3.9, 5.7, 6.2, 6.8, 7.7, 8.5, null, null, 12.7, null, null] },
  { cook: '2019', h: [0, 0.3, 0.7, 1, 1.3, 1.7, 2.2, 2.7, 3.2, 4, 5.1, 6.6, 7.1, 7.6, 8.2, 8.7, 9.5, 10.3, 13.3, null, null] },
  { cook: '2015', h: [null, 0, 0.2, 0.3, 0.5, 0.7, 0.9, 1.3, 1.9, 2.2, 2.6, 3.1, 3.4, 3.6, 3.7, 3.9, 4.2, 4.4, 4.8, 15.7, 16.1] },
  { cook: '2015', h: [0, 0.3, 0.6, 0.8, 1.2, 1.5, 1.8, 2.3, 2.8, 3.4, 4, 4.7, 4.9, 5.2, 5.7, 6.2, 7, 9.9, 13, 15.3, 15.7] },
  { cook: '2016', h: [null, null, null, null, null, null, null, 0, 0.3, 0.6, 1.1, 1.9, 2.3, 2.8, 3.3, 4, 6.3, 9, 10.5, 17.6, null] },
  { cook: '2016', h: [null, null, null, null, 0, 0.3, 0.5, 0.8, 1.2, 1.6, 2.1, 2.8, 3.1, 3.4, 3.8, 4.4, 6.7, 11.5, 13.4, 18.2, 19.1] },
  { cook: '2018', h: [null, null, null, null, null, null, 0, 0.4, 0.8, 1.4, 2.7, 5.8, 6.9, 8.9, 9.8, 10.5, 11.1, 12.8, 15.2, null, null] },
  { cook: '2018', h: [null, null, null, 0, 0.4, 0.8, 1.2, 1.7, 2.3, 3.2, 4.8, 7.3, 9, 10.1, 10.8, 11.6, 12.5, 14.6, 17.2, null, null] },
  { cook: '2017', h: [null, null, null, null, null, 0, 0.4, 1, 1.6, 2.2, 3.2, 4.9, 5.7, 6.4, 6.9, 7.3, 8.1, 9, 10, null, null] },
  { cook: '2017', h: [null, null, 0, 0.5, 1.1, 1.6, 2.1, 2.6, 3.2, 3.7, 4.5, 6.3, 6.9, 7.4, 7.9, 8.4, 8.9, 9.6, 11.7, null, null] },
  { cook: 'A', h: [null, 0, 0.5, 0.8, 1.2, 1.7, 2.2, 2.7, 3.2, 3.7, 4.2, 4.9, 5.3, 5.9, 6.6, 7.1, 7.5, 8.1, 16.8, null, null] },
  { cook: 'A', h: [0, 0.8, 1.3, 1.8, 2.4, 2.9, 3.4, 3.9, 4.5, 5.1, 5.9, 6.9, 7.4, 7.9, 8.7, 10.2, 15, 15.2, 15.4, 15.6, null] },
  { cook: 'B', h: [0, 0.4, 0.8, 1.2, 1.6, 2, 2.4, 3, 3.7, 4.6, 5.7, 7.4, 8.5, 9.7, 10.7, 11.4, 12, 12.7, 13.7, null, null] },
  { cook: 'B', h: [0, 0.3, 0.7, 0.8, 1.2, 1.7, 2.1, 2.6, 3.3, 4.2, 5.2, 6.2, 6.7, 7.2, 8.2, 10.3, 11.3, 12.1, 13, 14.3, null] },
  { cook: 'C', h: [0, 0.5, 0.9, 1.2, 1.7, 2.1, 2.5, 3, 3.5, 4.1, 4.8, 5.7, 6.2, 6.6, 7.2, 7.8, 10.2, 14.8, 15.4, null, null] },
  { cook: 'C', h: [0, 0.3, 0.7, 1, 1.3, 1.7, 2.1, 2.4, 2.8, 3.3, 3.8, 4.4, 4.7, 5.2, 5.7, 6.2, 6.9, 9.1, 10.7, 15.3, null] },
]

export interface Ready {
  at: number
  /** Eight of ten earlier hams were ready between these; absent in a plain estimate */
  from?: number
  to?: number
}

function when(h: (number | null)[], c: number): number | null {
  const i = AT.findIndex((x) => x >= c)
  if (i < 0) return null
  const b = h[i]
  if (AT[i] === c) return b
  const a = i > 0 ? h[i - 1] : null
  return a === null || b === null ? null : a + ((b - a) * (c - AT[i - 1])) / (AT[i] - AT[i - 1])
}

function quantile(sorted: number[], q: number): number {
  const x = (sorted.length - 1) * q
  const i = Math.floor(x)
  return sorted[i] + (x - i) * ((sorted[i + 1] ?? sorted[i]) - sorted[i])
}

/** "06.30 (03.00–08.30)": to the half hour, as it is no more exact than that */
export function readyText(r: Ready): string {
  const half = (t: number) => fmtTime(Math.round(t / 1800) * 1800)
  return r.from && r.to ? `${half(r.at)} (${half(r.from)}–${half(r.to)})` : fmtTime(r.at)
}

/** Temperatures in °C, `dph` in °C an hour, `now` in seconds. */
export function ready(c: number | null, target: number | null, dph: number | null | undefined, pit: number | null, now: number, hams = HAMS): Ready | null {
  if (c === null || target === null || target <= c) return null
  const line = dph && dph > 0.3 ? (target - c) / dph : null
  const straight = line !== null && line <= 48 ? { at: now + line * 3600 } : null
  // a hot grill or a small piece: no long standstill
  if ((pit !== null && pit > 140) || (dph ?? 0) > 25 || target < 60) return straight
  const left = hams
    .flatMap(({ h }) => {
      const a = when(h, Math.max(c, AT[0]))
      const b = when(h, target)
      return a === null || b === null ? [] : [b - a]
    })
    .sort((a, b) => a - b)
  // too few got this far to compare with: say nothing rather than a wrong hour
  if (left.length < 8) return c >= 70 ? straight : null
  const from = quantile(left, 0.1)
  const to = quantile(left, 0.9)
  // past the standstill the present rise tells more than the earlier hams
  const best = c >= 70 && line !== null ? Math.min(Math.max(line, from), to) : quantile(left, 0.5)
  return { at: now + best * 3600, from: now + from * 3600, to: now + to * 3600 }
}
