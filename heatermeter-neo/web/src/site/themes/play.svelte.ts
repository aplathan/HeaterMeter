// What the characters do when somebody pokes them: a moment of fun with a
// face and a motion, then back to what is going on at the grill.
import type { Mood } from './mood'

const MOVES = {
  nod: ['none', 'rotate(3deg)', 'none'],
  giggle: ['none', 'rotate(-6deg)', 'rotate(6deg)', 'rotate(-6deg)', 'rotate(6deg)', 'rotate(-3deg)', 'none'],
  jump: ['none', 'scale(1.12, .82)', 'translateY(-12%) scale(.95, 1.06)', 'scale(1.08, .9)', 'translateY(-6%)', 'none'],
  wobble: ['none', 'rotate(-7deg)', 'rotate(5deg)', 'rotate(-4deg)', 'rotate(2deg)', 'rotate(-1deg)', 'none'],
  bump: ['none', 'rotate(-4deg)', 'translateX(5%) rotate(6deg)', 'rotate(-2deg)', 'none'],
  puff: ['none', 'scale(.94, 1.04)', 'scale(1.1, .92)', 'scale(1.1, .92)', 'scale(.97, 1.04)', 'none'],
  spin: ['none', 'scaleX(-1)', 'none', 'scaleX(-1)', 'none'],
  shy: ['none', 'rotate(-7deg) scale(.95)', 'rotate(-7deg) scale(.95)', 'rotate(-7deg) scale(.95)', 'none'],
  tumble: [
    [0, 0, 1, 1],
    [0, 0, 1.1, 0.84],
    [-8, 180, 0.85, 0.85],
    [-8, 360, 0.85, 0.85],
    [-8, 540, 0.85, 0.85],
    [0, 720, 1.04, 0.95],
    [0, 727, 1, 1],
    [0, 714, 1, 1],
    [0, 720, 1, 1],
  ].map(([y, turn, w, h]) => `translateY(${y}%) rotate(${turn}deg) scale(${w}, ${h})`),
}

export interface Act {
  face: Mood['face']
  move: keyof typeof MOVES
  ms: number
  /** Says its word */
  word?: boolean
  hearts?: boolean
  blush?: boolean
  /** The grill only */
  fire?: Mood['fire']
  lid?: boolean
  sway?: boolean
}

/** ms: a poke this soon after the last one counts as teasing */
const SOON = 1500
/** Pokes in a row for the finale */
const MANY = 5

export function player(acts: Act[], finale: Act) {
  let act = $state<Act>()
  let next = 0
  let row = 0
  let last = 0
  let timer = 0
  let move: Animation | undefined

  function end() {
    clearTimeout(timer)
    move?.cancel()
    act = undefined
  }
  function play(el: HTMLElement, a: Act, still = false) {
    end()
    // without motion only the face changes
    act = still ? { face: a.face, move: a.move, ms: a.ms } : a
    if (!still) {
      el.style.transformOrigin = a.move === 'tumble' ? '50% 55%' : ''
      move = el.animate(MOVES[a.move].map((transform) => ({ transform })), { duration: Math.min(a.ms, a.move === 'tumble' ? 1500 : 900), easing: 'ease-in-out' })
    }
    timer = window.setTimeout(end, a.ms)
  }
  return {
    play,
    get act() {
      return act
    },
    end,
    /** `serious`: something is wrong at the grill, and it must go on showing */
    poke(el: HTMLElement, serious: boolean) {
      const still = matchMedia('(prefers-reduced-motion: reduce)').matches
      const now = performance.now()
      row = now - last < SOON ? row + 1 : 1
      last = now
      if (serious) {
        end()
        if (!still) move = el.animate(MOVES.nod.map((transform) => ({ transform })), { duration: 350, easing: 'ease-in-out' })
        return
      }
      const a = row >= MANY ? finale : acts[next++ % acts.length]
      if (row >= MANY) row = 0
      play(el, a, still)
    },
  }
}
