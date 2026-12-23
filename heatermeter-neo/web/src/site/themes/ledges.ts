// Where the friend can walk and climb: the edges of the boxes and the cards. It must never be in front of anything there is to read or
// to press, so everything of that kind is measured first.

export interface Box {
  l: number
  t: number
  r: number
  b: number
}

/** The feet can be anywhere from x1 to x2 (their middle), at y. In CSS px of the window. */
export interface Ledge {
  y: number
  /** Which one, from a load of the page to the next */
  id: string
  /** The whole edge, for telling a place on it */
  from: number
  to: number
  x1: number
  x2: number
  /** Size there, 1 = at home */
  k: number
  /** Between boxes: from, to */
  gaps: [number, number][]
  corners: number[]
  /** Long enough to stroll on, and as big as it gets there */
  walk: boolean
}

/** Height of the drawing compared with its width */
export const TALL = 0.94
/** How high it hops, compared with its width */
export const HOP = 0.12
const SIZES = [1, 0.93, 0.86, 0.8, 0.74, 0.62, 0.52]
const GAP = 5
/** px: smaller than this is not worth looking at */
const TINY = 27

const box = (r: DOMRect): Box => ({ l: r.left, t: r.top, r: r.right, b: r.bottom })

/** All texts, controls and pictures */
export function taken(): Box[] {
  const out: Box[] = []
  const range = document.createRange()
  for (const root of document.querySelectorAll('header, main')) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
    while (walk.nextNode()) {
      const n = walk.currentNode
      if (!n.nodeValue?.trim() || n.parentElement?.closest('[data-pet]')) continue
      range.selectNodeContents(n)
      for (const r of range.getClientRects()) out.push(box(r))
    }
    for (const e of root.querySelectorAll('header nav a, .grill, .bubble, .banner, .chip, .turn, .wrap, .temp > .name, button, .btn, input, textarea, label')) {
      const r = e.getBoundingClientRect()
      if (r.width && r.height) out.push(box(r))
    }
  }
  // the coloured line above each reading
  for (const e of document.querySelectorAll('.temp')) {
    const r = box(e.getBoundingClientRect())
    out.push({ ...r, b: r.t + 5 })
  }
  return out
}

export const hits = (a: Box, list: Box[]) => list.some((b) => a.l < b.r + GAP && a.r > b.l - GAP && a.t < b.b + 2 && a.b > b.t)

/** What a friend of width w covers when its feet are at (x, y) */
export const around = (x: number, y: number, w: number): Box => ({ l: x - w / 2, r: x + w / 2, t: y - w * TALL, b: y - 1 })

function free(y: number, from: number, to: number, w: number, more: number, blocks: Box[]): [number, number][] {
  const near = blocks.filter((b) => b.b + 2 > y - w * TALL * more && b.t < y - 1).sort((a, b) => a.l - b.l)
  const out: [number, number][] = []
  let x = from
  for (const b of [...near, { l: to + GAP, r: to }]) {
    if (b.l - GAP - x >= w) out.push([x + w / 2, b.l - GAP - w / 2])
    x = Math.max(x, b.r + GAP)
  }
  return out
}

/** A row of cards side by side, or one card */
interface Row {
  y: number
  b: number
  cards: Box[]
}
function rows(): Row[] {
  const out: Row[] = []
  for (const e of document.querySelectorAll('main .card')) {
    const c = box(e.getBoundingClientRect())
    if (c.r <= c.l) continue
    const row = out.find((o) => Math.abs(o.y - c.t - 1) < 2)
    if (row) {
      row.cards.push(c)
      row.b = Math.max(row.b, c.b)
    } else out.push({ y: c.t + 1, b: c.b, cards: [c] })
  }
  for (const o of out) o.cards.sort((a, b) => a.l - b.l)
  return out.sort((a, b) => a.y - b.y)
}

const width = () => document.documentElement.clientWidth

export function ledges(w: number): Ledge[] {
  const texts = taken()
  const out: Ledge[] = []
  const add = (id: string, y: number, l: number, r: number, gaps: [number, number][], corners: number[]) => {
    // room for the hop from a box to the next
    const more = gaps.length ? 1 + HOP / TALL : 1
    const found: Ledge[] = []
    for (const k of SIZES) {
      const size = w * k
      if (size < TINY || y - size * TALL * more < 0 || y > innerHeight) continue
      for (const [x1, x2] of free(y, Math.max(l, 4), Math.min(r, width() - 4), size, more, texts)) {
        found.push({ y, id, from: l, to: r, x1, x2, k, gaps, corners: corners.filter((x) => x >= x1 && x <= x2), walk: false })
      }
    }
    // rather a long road than a big friend
    const good = (g: Ledge) => (g.x2 - g.x1) * g.k ** 1.5
    found.sort((a, b) => good(b) - good(a))
    for (const g of found) {
      const size = w * g.k
      g.walk = g.x2 - g.x1 > size * 0.9 && !found.some((o) => o.walk && o.x1 < g.x2 + size && o.x2 > g.x1 - size)
    }
    out.push(...found)
  }
  for (const [i, { y, cards }] of rows().entries()) {
    const gaps = cards.slice(1).map((c, i): [number, number] => [cards[i].r, c.l])
    add(`row${i}`, y, cards[0].l + 12, cards[cards.length - 1].r - 12, gaps, cards.flatMap((c) => [c.l + 24, c.r - 24]))
  }
  for (const [i, e] of document.querySelectorAll('main .actions').entries()) {
    const r = e.getBoundingClientRect()
    add(`floor${i}`, r.bottom + 4, r.left, r.right, [], [])
  }
  return out
}

/** The side of a card to climb */
export interface Wall {
  x: number
  /** Feet from here... */
  y1: number
  /** ...down to here */
  y2: number
  k: number
  /** Degrees: 0 = between two boxes, upright */
  turn: 0 | 90 | -90
}

export function walls(w: number): Wall[] {
  const texts = taken()
  const out: Wall[] = []
  const all = rows()
  all.forEach(({ y, b, cards }, n) => {
    // between two boxes, down to the card under them
    const under = all[n + 1]
    if (under && under.y - b < 40 && under.y < innerHeight) {
      cards.slice(1).forEach((c, i) => {
        const x = (cards[i].r + c.l) / 2
        const k = SIZES.find((k) => w * k >= TINY && y - w * k * TALL > 0 && !hits({ l: x - (w * k) / 2, r: x + (w * k) / 2, t: y - w * k * (TALL + HOP), b: under.y - 1 }, texts))
        if (k) out.push({ x, y1: y, y2: under.y, k, turn: 0 })
      })
    }
    // the outer sides, where the page has margins
    for (const [x, turn, space] of [[cards[0].l, -90, cards[0].l], [cards[cards.length - 1].r, 90, width() - cards[cards.length - 1].r]] as const) {
      const k = SIZES.find((k) => w * k >= TINY && w * k * (TALL + 0.1) < space)
      if (!k) continue
      const half = (w * k) / 2
      const y1 = Math.max(y + 22, 0) + half
      const y2 = Math.min(b - 22, innerHeight) - half
      if (y2 - y1 > w * 0.5) out.push({ x, y1, y2, k, turn })
    }
  })
  return out
}
