// What is really going on at the grill, for the characters to show and say.
// Everything it says is also on the page itself.

import { s, site } from '../data.svelte'

export interface Mood {
  face: 'dot' | 'happy' | 'strain' | 'dizzy' | 'sad' | 'sleep' | 'gasp' | 'wink'
  move: 'hop' | 'jump' | 'shake'
  say: string
  /** Somebody should go and look. Not when offline: the page has a banner for that. */
  act?: boolean
  fire: 'out' | 'small' | 'mid' | 'big'
  /** Open */
  lid?: boolean
  hearts?: boolean
  sweat?: boolean
  /** The flame, when somebody pushes the grill */
  sway?: boolean
}

/** °C: this close to the target is "at the target" */
const CLOSE = 8
/** °C: food almost done */
const SOON = 4
/** A grill silent for this long (s) has been put out, not lost */
const ASLEEP = 1800

export function mood(): Mood {
  const l = site.live
  if (!l || (!site.online && Date.now() / 1000 - l.time > ASLEEP)) return { face: 'sleep', say: s('m_sleep'), move: 'hop', fire: 'out' }
  if (!site.online) return { face: 'dizzy', say: s('m_offline'), move: 'shake', fire: 'out' }
  const [pit, ...rest] = l.temps
  const food = rest.filter((p, i) => p.c !== null && (!site.hide.includes(i + 1) || p.ring))
  // food that rings because it reached its target is good news
  const done = food.find((p) => p.hi !== null && p.c! >= p.hi)
  const ring = [pit, ...food].find((p) => p?.ring && p !== done)
  if (ring) return { face: 'sad', say: `${s('m_alarm')} ${ring.n}`, move: 'shake', fire: 'mid', lid: l.lid > 0, act: true }
  if (l.lid > 0) return { face: 'gasp', say: s('m_lid'), move: 'hop', fire: 'mid', lid: true, act: true }
  if (done) return { face: 'happy', say: `${done.n} ${s('m_done')}`, move: 'jump', fire: 'mid', hearts: true }
  const soon = food.find((p) => p.hi !== null && p.c! >= p.hi - SOON)
  if (soon) return { face: 'happy', say: `${soon.n} ${s('m_soon')}`, move: 'jump', fire: 'mid' }
  if (l.set === null || pit?.c == null) return { face: 'dot', say: s('m_watch'), move: 'hop', fire: 'mid' }
  if (pit.c < l.set - CLOSE) return { face: 'strain', say: s('m_cold'), move: 'hop', fire: 'small' }
  if (pit.c > l.set + CLOSE) return { face: 'strain', say: s('m_hot'), move: 'hop', fire: 'big', sweat: true }
  return { face: 'happy', say: s('m_good'), move: 'hop', fire: 'mid' }
}

/** The friend looks at the grill, so it does not feel quite the same. */
export function friend({ face, sweat }: Mood): Pick<Mood, 'face' | 'sweat'> {
  if (face === 'strain') return { face: sweat ? 'gasp' : 'dot', sweat }
  if (face === 'dizzy') return { face: 'sad' }
  return { face: face === 'sad' ? 'gasp' : face }
}
