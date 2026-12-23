// ADC noise samples as sent by HeaterMeter.

/** Time between samples: 16 MHz clock / 128 prescaler / 13 cycles, in ms. */
export const SAMPLE_MS = 1000 / (16_000_000 / 128 / 13)

/** ADC pin of each probe input, and the other analog inputs. */
export const PINS: { pin: number; probe?: number; label?: 'fan_feedback' | 'buttons' }[] = [
  { pin: 5, probe: 0 },
  { pin: 4, probe: 1 },
  { pin: 3, probe: 2 },
  { pin: 2, probe: 3 },
  { pin: 1, label: 'fan_feedback' },
  { pin: 0, label: 'buttons' },
]

/**
 * Decode a dump: each token is the change from the previous sample, starting
 * from 0. `.` = none, `+`/`-` = one, `+N`/`-N` = more.
 */
export function decodeNoise(s: string): number[] {
  let v = 0
  return (s.match(/[+\-.]\d*/g) ?? []).map((x) => {
    if (x === '+') v += 1
    else if (x === '-') v -= 1
    else if (x[0] !== '.') v += parseInt(x)
    return v
  })
}
