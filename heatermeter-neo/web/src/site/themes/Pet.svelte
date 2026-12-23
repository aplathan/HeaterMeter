<script lang="ts">
  // The friend lives beside the grill and potters around the page: short
  // plays, long rests. It runs home when something happens at the grill, and
  // stays there when somebody should go and look. It is one element moved
  // with transforms, so nothing on the page moves because of it.
  import { onMount, tick, untrack } from 'svelte'
  import { site } from '../data.svelte'
  import { around, hits, HOP, ledges, taken, TALL, walls, type Ledge, type Wall } from './ledges'
  import { friend, type Mood } from './mood'
  import Pig, { type Pose } from './Pig.svelte'

  let { mood, away = $bindable(false) }: { mood: Mood; away?: boolean } = $props()

  let slot: HTMLElement
  let pet: HTMLElement
  let spark: HTMLElement
  let body: HTMLElement
  let pose = $state<Pose>('stand')
  let left = $state(false)
  /** Partly behind the edge it stands on */
  let behind = $state(false)
  /** The side of a box it is climbing */
  let wall: Wall | undefined
  /** On its way home, called by the grill */
  let called = false
  const feels = $derived(friend(mood))
  /** Nobody plays now */
  const serious = $derived(!!mood.act || mood.face === 'dizzy' || mood.face === 'sleep')

  const STOP = new Error('stop')
  /** px per second for each px of its width */
  const PACE = 0.95
  /** ms without anybody at the page: it calms down */
  const ALONE = 5 * 60_000

  let job = 0
  let moving: Animation | undefined
  let wake: (() => void) | undefined
  let still = true
  let touched = 0

  const rnd = (a: number, b: number) => a + Math.random() * (b - a)
  const pick = <T,>(list: T[]): T => list[Math.floor(Math.random() * list.length)]

  /** Middle of the feet at home, in the window */
  function home() {
    const r = slot.getBoundingClientRect()
    return { x: r.left + r.width / 2, y: r.bottom, w: r.width }
  }
  function here() {
    const h = home()
    const m = new DOMMatrix(getComputedStyle(pet).transform)
    return { x: h.x + m.e, y: h.y + m.f, k: Math.hypot(m.a, m.b) || 1, w: h.w }
  }
  const at = (x: number, y: number, k: number, turn = 0) => {
    const h = home()
    return `translate(${(x - h.x).toFixed(1)}px, ${(y - h.y).toFixed(1)}px) rotate(${turn}deg) scale(${k})`
  }

  function wait(ms: number, me: number) {
    return new Promise<void>((ok, no) => {
      const id = setTimeout(done, ms)
      function done() {
        clearTimeout(id)
        wake = undefined
        if (me === job) ok()
        else no(STOP)
      }
      wake = done
    })
  }
  async function run(frames: Keyframe[], ms: number, me: number, easing = 'linear', el = pet) {
    moving = el.animate(frames, { duration: ms, easing, fill: 'forwards' })
    const end = frames[frames.length - 1].transform as string
    try {
      await moving.finished
    } catch {
      throw STOP
    }
    if (me !== job) throw STOP
    el.style.transform = end
    moving.cancel()
  }
  /** Ends what is going on, where it is */
  function stop() {
    job++
    if (moving?.playState === 'running') for (const e of [pet, body]) e.style.transform = getComputedStyle(e).transform
    moving?.cancel()
    wake?.()
    return job
  }

  /** Along the edge of the boxes, hopping from one to the next */
  async function walk(x: number, me: number, g: Ledge, pace = 1) {
    const p = here()
    const d = x < p.x ? -1 : 1
    const step = p.w * p.k * 0.3
    const gaps = g.gaps.filter(([a, b]) => (d > 0 ? a > p.x && b < x : b < p.x && a > x))
    for (const [a, b] of d > 0 ? gaps : gaps.reverse()) {
      const [from, to] = d > 0 ? [a - step, b + step] : [b + step, a - step]
      if ((from - here().x) * d > 0) await trot(from, me, pace)
      await hop(Math.min(g.x2, Math.max(g.x1, to)), g.y, g.k, me)
    }
    await trot(x, me, pace)
  }
  async function trot(x: number, me: number, pace = 1) {
    const p = here()
    if (Math.abs(x - p.x) < 3) return
    left = x < p.x
    pose = pace > 1 ? 'run' : 'trot'
    await run([{ transform: at(p.x, p.y, p.k) }, { transform: at(x, p.y, p.k) }], (Math.abs(x - p.x) / (p.w * p.k * PACE * pace)) * 1000, me)
    pose = 'stand'
  }
  async function hop(x: number, y: number, k: number, me: number) {
    const p = here()
    if (Math.abs(x - p.x) > 3) left = x < p.x
    pose = 'leap'
    const top = Math.min(p.y, y) - p.w * p.k * HOP
    await run(
      [
        { transform: at(p.x, p.y, p.k), easing: 'ease-out' },
        { transform: at((p.x + x) / 2, top, (p.k + k) / 2), easing: 'ease-in' },
        { transform: at(x, y, k) },
      ],
      480,
      me,
    )
    pose = 'stand'
  }
  /** Down behind the edge under its feet; at home there is none */
  async function sink(me: number, ms = 420) {
    const p = here()
    pose = 'stand'
    if (away) {
      behind = true
      await run([{ transform: getComputedStyle(body).transform }, { transform: 'translateY(115%)' }], ms, me, 'ease-in', body)
    } else await run([{ transform: at(p.x, p.y, p.k) }, { transform: at(p.x, p.y, 0.01) }], ms / 2, me, 'ease-in')
  }
  async function rise(x: number, y: number, k: number, me: number, turn = 0) {
    pet.style.transform = at(x, y, k, turn)
    if (away) {
      behind = true
      // first only the eyes
      await run([{ transform: 'translateY(115%)' }, { transform: 'translateY(46%)' }], 450, me, 'ease-out', body)
      await wait(rnd(500, 1100), me)
      await run([{ transform: 'translateY(46%)' }, { transform: 'none' }], 380, me, 'ease-out', body)
      behind = false
    } else {
      behind = false
      body.style.transform = ''
      await run([{ transform: at(x, y, 0.01) }, { transform: at(x, y, k * 1.1), offset: 0.7 }, { transform: at(x, y, k) }], 340, me, 'ease-out')
    }
  }
  /** Nothing to read or press on the way of a hop */
  function clear(a: { x: number; y: number; k: number; w: number }, x: number, y: number, k: number) {
    const p = around(a.x, a.y, a.w * a.k)
    const q = around(x, y, a.w * k)
    if (Math.abs(a.x - x) > a.w * 2.5) return false
    const way = { l: Math.min(p.l, q.l) + 6, r: Math.max(p.r, q.r) - 6, t: Math.min(p.t, q.t) - a.w * a.k * HOP, b: Math.max(p.b, q.b) }
    // the bubble makes room by itself, and the grill does not mind
    const grill = document.querySelector('.grill')?.getBoundingClientRect()
    const bubble = document.querySelector('.bubble')?.getBoundingClientRect()
    return !hits(way, taken().filter((b) => ![grill, bubble].some((r) => r && r.left <= b.l + 1 && r.right >= b.r - 1 && r.top <= b.t + 1 && r.bottom >= b.b - 1)))
  }
  const clamp = (x: number, g: Ledge) => Math.min(g.x2, Math.max(g.x1, x))

  async function visit(g: Ledge, me: number) {
    const p = here()
    const x = clamp(p.x, g)
    if (clear(p, x, g.y, g.k)) {
      away = true
      await hop(x, g.y, g.k, me)
    } else {
      await sink(me)
      away = true
      await rise(rnd(g.x1, g.x2), g.y, g.k, me)
    }
  }
  async function back(me: number, hurry = false) {
    if (!away) {
      // called back on its way out or in
      pet.style.transform = body.style.transform = ''
      behind = false
      wall = undefined
      return
    }
    if (!hurry && !wall && !behind) {
      const low = ground()
      const up = low && holes(low, 'y2')[0]
      if (up) await through(up, low, me)
    }
    const g = wall || behind ? undefined : ground()
    const h = home()
    if (g) {
      const x = clamp(h.x, g)
      const near = { x, y: g.y, k: g.k, w: h.w }
      if (clear(near, h.x, h.y, 1)) {
        await walk(x, me, g, hurry ? 3.2 : 1.3)
        away = false
        await hop(home().x, home().y, 1, me)
        pet.style.transform = ''
        left = true
        return
      }
    }
    await sink(me, hurry ? 100 : 420)
    wall = undefined
    away = false
    // the bubble makes room first
    pet.style.transform = 'scale(0)'
    await wait(350, me)
    const to = home()
    await rise(to.x, to.y, 1, me)
    pet.style.transform = ''
    left = true
  }
  /** The free strip under its feet, if it still is one */
  function ground() {
    const p = here()
    return ledges(p.w).find((g) => Math.abs(g.y - p.y) < 2 && Math.abs(g.k - p.k) < 0.02 && p.x > g.x1 - 2 && p.x < g.x2 + 2)
  }

  const held = () => !!wall && walls(home().w).some((o) => Math.abs(o.x - wall!.x) < 2 && Math.abs(o.y2 - wall!.y2) < 2 && o.k === wall!.k)

  async function climb(o: Wall, y: number, me: number) {
    const p = here()
    // up or down: on a side of a card it walks, between two boxes it wriggles
    if (o.turn) left = o.turn > 0 === y < p.y
    pose = o.turn ? 'trot' : 'squeeze'
    await run([{ transform: at(o.x, p.y, o.k, o.turn) }, { transform: at(o.x, y, o.k, o.turn) }], (Math.abs(y - p.y) / (p.w * o.k * 0.6)) * 1000, me)
    pose = 'stand'
  }
  /** Between boxes: those it can get into from where it stands */
  const holes = (g: Ledge, from: 'y1' | 'y2') => walls(home().w).filter((o) => !o.turn && Math.abs(o[from] - g.y) < 2 && o.x > g.x1 - 15 && o.x < g.x2 + 15)

  async function through(o: Wall, g: Ledge, me: number) {
    const down = Math.abs(o.y1 - g.y) < 2
    const p = here()
    await walk(clamp(o.x + (p.x < o.x ? -0.6 : 0.6) * p.w, g), me, g)
    wall = o
    await hop(o.x, g.y, o.k, me)
    await climb(o, down ? o.y2 : o.y1, me)
    wall = undefined
    if (down) return
    // out of the hole, to the top of a box
    const top = ledges(p.w).find((t) => t.walk && Math.abs(t.y - o.y1) < 2 && o.x > t.x1 - 40 && o.x < t.x2 + 40)
    if (top) await hop(clamp(o.x + pick([-0.8, 0.8]) * p.w, top), top.y, top.k, me)
  }
  /** Along the outer side of a card */
  async function outside(o: Wall, me: number) {
    await sink(me)
    away = true
    wall = o
    const reach = home().w * 4
    const y = rnd(o.y1, Math.min(o.y2, o.y1 + reach))
    await rise(o.x, y, o.k, me, o.turn)
    for (let n = 0; n < 3; n++) {
      await climb(o, rnd(Math.max(o.y1, y - reach), Math.min(o.y2, y + reach)), me)
      await wait(rnd(1500, 4000), me)
    }
    await back(me)
  }

  async function chase(g: Ledge, me: number) {
    const p = here()
    const size = p.w * p.k
    const right = g.x2 - p.x > p.x - g.x1
    // it stays this much ahead, inside the free strip as well
    const lead = size * 0.8
    const room = (right ? g.x2 - p.x : p.x - g.x1) - lead / 2
    if (room < size) return walk(rnd(g.x1, g.x2), me, g)
    const d = right ? 1 : -1
    const far = p.x + d * Math.min(room, size * 6)
    left = !right
    const h = home()
    const s = (x: number, up: number, scale: number) => ({
      transform: `translate(${(x + d * lead - h.x).toFixed(1)}px, ${(p.y - h.y - up * size).toFixed(1)}px) scale(${scale})`,
    })
    const ms = (Math.abs(far - p.x) / (size * PACE * 2)) * 1000
    const all = ms + 900
    const n = 6
    const fly = spark.animate(
      [
        { ...s(p.x, 0.5, 0), opacity: 0 },
        { ...s(p.x, 0.2, 1), opacity: 1, offset: 300 / all },
        ...Array.from({ length: n + 1 }, (_, i) => ({ ...s(p.x + ((far - p.x) * i) / n, i % 2 ? 0.55 : 0.2, i % 2 ? 0.8 : 1), opacity: 1, offset: (700 + (ms * i) / n) / all })),
        { ...s(far, 0.6, 0), opacity: 0 },
      ],
      { duration: all, easing: 'linear' },
    )
    try {
      await wait(700, me)
      await walk(far, me, g, 2)
      pose = 'jump'
      await wait(800, me)
    } finally {
      fly.cancel()
    }
    pose = 'stand'
  }

  async function play(g: Ledge, me: number) {
    const what = pick(['walk', 'walk', 'walk', 'walk', 'sniff', 'corner', 'corner', 'jump', 'peek', 'chase', 'nap', 'climb', 'climb', 'climb'])
    if (what === 'walk') {
      const p = here()
      const reach = p.w * p.k * 7
      await walk(rnd(Math.max(g.x1, p.x - reach), Math.min(g.x2, p.x + reach)), me, g)
    } else if (what === 'climb') {
      const near = [...holes(g, 'y1'), ...holes(g, 'y2')]
      const sides = walls(home().w).filter((o) => o.turn)
      if (sides.length && (!near.length || Math.random() < 0.3)) await outside(pick(sides), me)
      else if (near.length) await through(pick(near), g, me)
    } else if (what === 'corner') {
      if (g.corners.length) await walk(pick(g.corners), me, g)
      pose = 'sit'
      await wait(rnd(5000, 12_000), me)
      pose = 'stand'
    } else if (what === 'peek') {
      const p = here()
      await sink(me)
      await wait(rnd(500, 1500), me)
      await rise(Math.min(g.x2, Math.max(g.x1, p.x + rnd(-2, 2) * p.w)), g.y, g.k, me)
    } else if (what === 'chase') await chase(g, me)
    else {
      pose = what as Pose
      await wait(what === 'nap' ? rnd(25_000, 60_000) : what === 'sniff' ? 2400 : 800, me)
      pose = 'stand'
    }
  }

  const calm = () => (performance.now() - touched > ALONE ? 5 : 1)
  async function live(me: number) {
    for (;;) {
      if (!away) {
        pose = Math.random() < 0.6 ? 'sit' : 'stand'
        await wait(rnd(5000, 12_000) * calm(), me)
        if (document.hidden) continue
        const g = ledges(home().w).filter((o) => o.walk)
        if (!g.length) continue
        // mostly where it can hop to
        const p = here()
        const next = g.find((o) => clear(p, clamp(p.x, o), o.y, o.k))
        await visit(next && Math.random() < 0.9 ? next : pick(g), me)
      }
      for (let n = Math.round(rnd(3, 7)); n > 0; n--) {
        await wait(rnd(1200, 5000) * calm(), me)
        if (document.hidden) continue
        const g = ground()
        if (!g) break
        if (Math.random() < 0.12 && !holes(g, 'y1').length && !holes(g, 'y2').length) {
          const other = ledges(home().w).filter((o) => o.walk && Math.abs(o.y - g.y) > 2)
          if (other.length) {
            await visit(pick(other), me)
            continue
          }
        }
        await play(g, me)
        if (!away) break
      }
      await back(me)
    }
  }

  function start(first: (me: number) => Promise<void>) {
    const me = stop()
    called = false
    void (async () => {
      await first(me)
      if (me === job && !untrack(() => serious)) await live(me)
    })().catch((e) => {
      if (e !== STOP) throw e
    })
  }

  // Something happened at the grill
  let last = ''
  $effect(() => {
    const now = mood.say
    if (now === last) return
    const first = !last
    last = now
    if (still) return
    untrack(() =>
      start(async (me) => {
        if (!first) {
          called = true
          await back(me, true)
          called = false
          pose = mood.move === 'jump' ? 'jump' : 'startle'
          await wait(800, me)
        }
        pose = mood.face === 'sleep' ? 'nap' : 'sit'
        if (!first) await wait(15_000, me)
      }),
    )
  })

  /** The page changed under it */
  function check() {
    if (!away || still || called) return
    if (pose === 'leap') return
    if (!(wall ? held() : ground())) start((me) => back(me, true))
  }
  $effect(() => {
    void site.live
    void tick().then(check)
  })

  onMount(() => {
    const calmly = matchMedia('(prefers-reduced-motion: reduce)')
    const set = () => {
      still = calmly.matches
      if (still) {
        stop()
        pet.style.transform = body.style.transform = ''
        away = behind = false
        wall = undefined
        pose = 'sit'
      } else start(async () => {})
    }
    const touch = () => (touched = performance.now())
    const seen = new ResizeObserver(check)
    for (const e of document.querySelectorAll('header, main')) seen.observe(e)
    set()
    calmly.addEventListener('change', set)
    addEventListener('resize', check)
    for (const n of ['pointermove', 'scroll', 'keydown']) addEventListener(n, touch, { passive: true })
    return () => {
      stop()
      seen.disconnect()
      calmly.removeEventListener('change', set)
      removeEventListener('resize', check)
      for (const n of ['pointermove', 'scroll', 'keydown']) removeEventListener(n, touch)
    }
  })
</script>

<span class="slot" bind:this={slot} style:--tall={TALL} data-pet aria-hidden="true">
  <span class="pet" bind:this={pet}>
    <span class="side" class:left class:behind><span class="body" bind:this={body}><span class="bob {pose}"><Pig {pose} face={away && feels.face === 'happy' ? 'dot' : feels.face} sweat={feels.sweat} /></span></span></span>
  </span>
  <span class="spark" bind:this={spark}><svg viewBox="0 0 24 24"><path d="M12 0C13 8 16 11 24 12C16 13 13 16 12 24C11 16 8 13 0 12C8 11 11 8 12 0Z" /></svg></span>
</span>

<style>
  .slot {
    position: relative;
    z-index: 3;
    width: 100%;
    aspect-ratio: 1 / var(--tall);
    pointer-events: none;
  }
  span {
    display: block;
  }
  .pet,
  .spark {
    position: absolute;
    inset: 0;
    transform-origin: 50% 100%;
  }
  .spark {
    inset: auto auto 0 calc(50% - 9px);
    width: 18px;
    opacity: 0;
  }
  .spark svg {
    display: block;
    fill: var(--star);
    stroke: var(--line);
    stroke-width: 2.4;
    overflow: visible;
  }
  .left {
    transform: scaleX(-1);
  }
  /* cut at the feet */
  .behind {
    clip-path: inset(-60% -60% 0 -60%);
  }
  .bob {
    transform-origin: 50% 100%;
  }
  .trot {
    animation: bob 0.44s ease-in-out infinite;
  }
  .run {
    animation: bob 0.26s ease-in-out infinite;
  }
  .squeeze {
    animation: squeeze 0.6s ease-in-out infinite;
  }
  .jump {
    animation: jump 0.8s cubic-bezier(0.3, 1.4, 0.5, 1);
  }
  .startle {
    animation: startle 0.5s ease-out;
  }
  @keyframes bob {
    0%, 100% { transform: rotate(-2deg); }
    50% { transform: translateY(-4%) rotate(2deg); }
  }
  @keyframes squeeze {
    0%, 100% { transform: rotate(-7deg); }
    50% { transform: rotate(7deg); }
  }
  @keyframes jump {
    20% { transform: scale(1.12, 0.84); }
    50% { transform: translateY(-12%) scale(0.94, 1.06); }
    75% { transform: scale(1.06, 0.93); }
  }
  @keyframes startle {
    25% { transform: translateY(-9%) scale(0.94, 1.07); }
    55% { transform: scale(1.08, 0.92); }
  }
</style>
