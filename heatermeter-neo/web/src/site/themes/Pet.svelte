<script lang="ts">
  // The friend lives beside the grill and potters around the page: short
  // plays, long rests. It runs home when something happens at the grill, and
  // stays there when somebody should go and look. It is one element moved
  // with transforms, so nothing on the page moves because of it.
  import { onMount, tick, untrack } from 'svelte'
  import { route } from '../../lib/router.svelte'
  import { s, site } from '../data.svelte'
  import { around, hits, HOP, ledges, taken, TALL, walls, type Ledge, type Wall } from './ledges'
  import { friend, type Mood } from './mood'
  import { player } from './play.svelte'
  import Pig, { type Pose } from './Pig.svelte'

  let { mood, away = $bindable(false), drop, onpush }: { mood: Mood; away?: boolean; /** Home moves with this */ drop: number; onpush?: (back: boolean) => void } = $props()

  let slot: HTMLElement
  let pet: HTMLElement
  let spark: HTMLElement
  let body: HTMLElement
  let toy: HTMLElement
  let word = $state<{ x: number; y: number }>()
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

  // Poked: it stops for a moment, and then goes on with what it was doing
  const fun = player(
    [
      { face: 'happy', move: 'jump', ms: 1200, word: true },
      { face: 'gasp', move: 'spin', ms: 1200 },
      { face: 'happy', move: 'shy', ms: 1500, blush: true },
      { face: 'happy', move: 'jump', ms: 1500, hearts: true },
      { face: 'wink', move: 'giggle', ms: 1200, word: true },
    ],
    { face: 'dizzy', move: 'tumble', ms: 2400 },
  )
  const STEPS: Pose[] = ['trot', 'run', 'squeeze']
  const shownPose = $derived(!fun.act ? pose : STEPS.includes(pose) || pose === 'nap' || pose === 'sniff' ? 'stand' : pose)
  const shownFace = $derived(fun.act?.face ?? (away && feels.face === 'happy' ? 'dot' : feels.face))
  let paused: Animation[] = []
  $effect(() => {
    if (fun.act) return
    word = undefined
    for (const a of paused) if (a.playState === 'paused') a.play()
    paused = []
  })

  function poke() {
    fun.poke(toy, serious && mood.face !== 'sleep')
    if (!fun.act) return
    if (STEPS.includes(pose)) {
      for (const a of [moving, flying]) {
        if (a?.playState !== 'running') continue
        a.pause()
        paused.push(a)
      }
    }
    word = fun.act.word ? spot() : undefined
  }
  /** Room for its word beside or above it, if there is any */
  function spot() {
    const p = here()
    if (wall?.turn) return
    const size = p.w * p.k
    const [w, h] = [46, 24]
    const blocks = taken()
    const places = [
      { x: p.x + size / 2 + 2, y: p.y - size * 0.95 },
      { x: p.x - size / 2 - 2 - w, y: p.y - size * 0.95 },
      { x: p.x - w / 2, y: p.y - size - h },
    ]
    const at = places.find(({ x, y }) => x > 4 && y > 2 && x + w < innerWidth - 4 && !hits({ l: x, r: x + w, t: y, b: y + h }, blocks))
    const o = slot.getBoundingClientRect()
    return at && { x: at.x - o.left, y: at.y - o.top }
  }

  const OTHERS = 'a, button, input, textarea, select, label, summary, [role=button], .wrap'
  /** On the pig, and not on anything there is to press under it */
  function mine(e: MouseEvent) {
    if (!(e.target instanceof Element) || e.target.closest(OTHERS)) return false
    const r = toy.getBoundingClientRect()
    const cut = pet.getBoundingClientRect()
    if (behind && (e.clientX > cut.right || e.clientX < cut.left || e.clientY > cut.bottom || e.clientY < cut.top)) return false
    const x = (e.clientX - (r.left + r.right) / 2) / (r.width / 2 + 3)
    const y = (e.clientY - (r.top + r.bottom) / 2) / (r.height / 2 + 3)
    return x * x + y * y < 1.15
  }
  // It never takes a tap itself: the page is asked where the tap was
  let pressed: { x: number; y: number; t: number } | undefined
  const down = (e: PointerEvent) => (pressed = e.isPrimary && e.button === 0 && mine(e) ? { x: e.clientX, y: e.clientY, t: e.timeStamp } : undefined)
  const up = (e: PointerEvent) => {
    if (pressed && Math.hypot(e.clientX - pressed.x, e.clientY - pressed.y) < 10 && e.timeStamp - pressed.t < 600) poke()
    pressed = undefined
  }
  const cancel = () => (pressed = undefined)
  /** Teasing it must not select the texts around it */
  const hold = (e: MouseEvent) => {
    if (pressed) e.preventDefault()
  }

  const STOP = new Error('stop')
  /** px per second for each px of its width */
  const PACE = 0.95
  /** ms without anybody at the page: it calms down */
  const ALONE = 5 * 60_000

  let job = 0
  let moving: Animation | undefined
  let flying: Animation | undefined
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
    while (untrack(() => fun.act)) await wait(100, me)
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
    fun.end()
    paused = []
    if (moving?.playState === 'running' || moving?.playState === 'paused') for (const e of [pet, body]) e.style.transform = getComputedStyle(e).transform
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
    const fly = (flying = spark.animate(
      [
        { ...s(p.x, 0.5, 0), opacity: 0 },
        { ...s(p.x, 0.2, 1), opacity: 1, offset: 300 / all },
        ...Array.from({ length: n + 1 }, (_, i) => ({ ...s(p.x + ((far - p.x) * i) / n, i % 2 ? 0.55 : 0.2, i % 2 ? 0.8 : 1), opacity: 1, offset: (700 + (ms * i) / n) / all })),
        { ...s(far, 0.6, 0), opacity: 0 },
      ],
      { duration: all, easing: 'linear' },
    ))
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
    const what = lively() ? pick(['walk', 'walk', 'climb', 'chase', 'chase', 'jump']) : pick(['walk', 'walk', 'walk', 'walk', 'sniff', 'corner', 'corner', 'jump', 'peek', 'chase', 'nap', 'climb', 'climb', 'climb'])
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

  /** ms: somebody has just come to the page and should see that it is alive */
  const SHOW = 18_000
  let show = 0
  const lively = () => performance.now() < show
  const calm = () => (performance.now() - touched > ALONE ? 5 : 1)

  /** ms: it pushes the grill seldom, so that it stays a surprise */
  const SELDOM = 4 * 60_000
  let pushed = performance.now() - rnd(0, SELDOM)
  /** Beside the grill: a push, a rub, or a nap in its warmth */
  async function push(me: number) {
    pushed = performance.now()
    const h = home()
    const go = (x: number, turn: number, ms: number, easing = 'ease-in-out') =>
      run([{ transform: getComputedStyle(pet).transform }, { transform: at(home().x + x * h.w, home().y, 1, turn) }], ms, me, easing)
    left = true
    pose = 'stand'
    const what = pick(['push', 'push', 'back', 'rub', 'lean'])
    if (what === 'rub') {
      for (let n = 0; n < 3; n++) {
        await go(-0.16, -9, 450)
        await go(-0.08, -3, 450)
      }
      fun.play(toy, { face: 'happy', move: 'shy', ms: 1400, blush: true })
      onpush?.(true)
    } else if (what === 'lean') {
      await go(-0.14, -7, 600)
      pose = 'nap'
      await wait(rnd(25_000, 50_000), me)
      pose = 'stand'
    } else {
      for (let n = what === 'back' ? 1 : 2; n > 0; n--) {
        await go(0.09, 3, 500)
        pose = 'run'
        await go(-0.2, -5, 170, 'ease-in')
        pose = 'stand'
        onpush?.(false)
        await go(-0.04, 0, 350, 'ease-out')
        await wait(700, me)
      }
      if (what === 'back') {
        await wait(500, me)
        onpush?.(true)
        await wait(260, me)
        await go(0.1, 8, 160, 'ease-out')
        fun.play(toy, { face: 'gasp', move: 'jump', ms: 1000 })
      } else fun.play(toy, { face: 'happy', move: 'giggle', ms: 1200 })
    }
    await go(0, 0, 400)
    pet.style.transform = ''
  }

  // Its place, for the next load of the page and for the other pages
  interface Place {
    id: string
    /** How far along the edge, 0-1 */
    f: number
    left: boolean
    pose: Pose
  }
  const KEY = 'pig'
  let place: Place | undefined
  const was = saved()
  /** ms: until this it is put where it was if the page still moves */
  let settling = 0
  function note() {
    if (still || !ready) return
    place = undefined
    if (!away) return
    const p = here()
    // on a side, behind an edge or in the air: the nearest edge
    const g = ground() ?? ledges(p.w).sort((a, b) => Math.abs(a.y - p.y) - Math.abs(b.y - p.y))[0]
    if (g) place = { id: g.id, f: (p.x - g.from) / (g.to - g.from), left, pose: pose === 'nap' || pose === 'sit' ? pose : 'stand' }
  }
  function save() {
    note()
    try {
      if (place) sessionStorage.setItem(KEY, JSON.stringify(place))
      else sessionStorage.removeItem(KEY)
    } catch {
      // private mode: it starts at home
    }
  }
  function saved(): Place | undefined {
    try {
      const p = JSON.parse(sessionStorage.getItem(KEY) ?? 'null') as Place | null
      return p && typeof p.id === 'string' && Number.isFinite(p.f) ? p : undefined
    } catch {
      return undefined
    }
  }
  /** Puts it at its place, or the nearest one with room. False: there is none. */
  function put(o: Place) {
    const w = home().w
    const all = ledges(w)
    const own = all.filter((g) => g.id === o.id)
    const far = (g: Ledge) => {
      const x = g.from + o.f * (g.to - g.from)
      return Math.abs(clamp(x, g) - x)
    }
    // the biggest it can be there, else as near as it gets
    const g = own.filter((g) => far(g) < 1).sort((a, b) => b.k - a.k)[0] ?? own.filter((g) => g.walk).sort((a, b) => far(a) - far(b))[0] ?? all.find((g) => g.walk)
    if (!g) return false
    wall = undefined
    behind = false
    body.style.transform = ''
    left = o.left
    pose = o.pose
    away = true
    pet.style.transform = at(clamp(g.from + o.f * (g.to - g.from), g), g.y, g.k)
    return true
  }
  /** Goes on at the place it had */
  function resume(o: Place) {
    place = o
    start(async (me) => {
      if (!put(o)) {
        await back(me)
        return
      }
      if (pose === 'nap' || pose === 'sit') {
        // it was only resting: stretches, and off it goes
        await wait(250, me)
        pose = 'stand'
        await run([{ transform: 'none' }, { transform: 'scale(1.16, 0.82)' }, { transform: 'scale(1.16, 0.82)' }, { transform: 'scale(0.94, 1.08)' }, { transform: 'none' }], 700, me, 'ease-in-out', body)
      }
    })
  }

  async function live(me: number) {
    for (;;) {
      if (!away) {
        if (!lively() && performance.now() - pushed > SELDOM && Math.random() < 0.4) await push(me)
        pose = Math.random() < 0.6 ? 'sit' : 'stand'
        await wait(lively() ? 250 : rnd(5000, 12_000) * calm(), me)
        if (document.hidden) continue
        const g = ledges(home().w).filter((o) => o.walk)
        if (!g.length) continue
        // mostly where it can hop to
        const p = here()
        const next = g.find((o) => clear(p, clamp(p.x, o), o.y, o.k))
        await visit(next && Math.random() < 0.9 ? next : pick(g), me)
      }
      for (let n = Math.round(rnd(3, 7)); n > 0; n--) {
        await wait(lively() ? rnd(100, 600) : rnd(1200, 5000) * calm(), me)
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

  /** The page has got its data, or is not going to */
  let late = $state(false)
  const ready = $derived(late || (site.loaded && site.live !== null))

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
    if (!ready || now === last) return
    const first = !last
    last = now
    if (first) show = performance.now() + SHOW
    if (still) return
    if (first) {
      const o = untrack(() => serious) ? undefined : saved()
      if (o) {
        settling = performance.now() + 2500
        // when the page has been drawn with the data
        void tick().then(() => resume(o))
        return
      }
    }
    untrack(() =>
      start(async (me) => {
        if (!first) {
          called = true
          await back(me, true)
          called = false
          pose = mood.move === 'jump' ? 'jump' : 'startle'
          await wait(800, me)
        }
        if (!first || untrack(() => serious)) pose = mood.face === 'sleep' ? 'nap' : 'sit'
        if (!first) await wait(15_000, me)
      }),
    )
  })

  /** The page changed under it */
  function check() {
    if (!away || still || called) return
    if (pose === 'leap') return
    if (wall ? held() : ground()) return
    if (place && performance.now() < settling) resume(place)
    else start((me) => back(me, true))
  }
  $effect(() => {
    void [site.live, drop]
    void tick().then(check)
  })
  // To another page of the site: the same place there
  let path = route.path
  $effect.pre(() => {
    if (route.path === path) return
    path = route.path
    untrack(() => {
      note()
      settling = performance.now() + 1500
      void tick().then(check)
    })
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
      } else if (last) start(async () => {})
    }
    let left = 0
    const hide = () => {
      if (document.hidden) {
        left = performance.now()
        save()
      } else if (performance.now() - left > 60_000 && !still && !serious && last) {
        show = performance.now() + SHOW
        start(async () => {})
      }
    }
    const touch = () => (touched = performance.now())
    const seen = new ResizeObserver(check)
    for (const e of document.querySelectorAll('header, main')) seen.observe(e)
    const patience = setTimeout(() => (late = true), 3000)
    set()
    calmly.addEventListener('change', set)
    addEventListener('resize', check)
    addEventListener('pagehide', save)
    document.addEventListener('visibilitychange', hide)
    addEventListener('pointerdown', down, true)
    addEventListener('pointerup', up, true)
    addEventListener('pointercancel', cancel, true)
    addEventListener('mousedown', hold, true)
    for (const n of ['pointermove', 'scroll', 'keydown']) addEventListener(n, touch, { passive: true })
    return () => {
      stop()
      clearTimeout(patience)
      seen.disconnect()
      calmly.removeEventListener('change', set)
      removeEventListener('resize', check)
      removeEventListener('pagehide', save)
      document.removeEventListener('visibilitychange', hide)
      removeEventListener('pointerdown', down, true)
      removeEventListener('pointerup', up, true)
      removeEventListener('pointercancel', cancel, true)
      removeEventListener('mousedown', hold, true)
      for (const n of ['pointermove', 'scroll', 'keydown']) removeEventListener(n, touch)
    }
  })
</script>

<span class="slot" bind:this={slot} style:--tall={TALL} data-pet aria-hidden="true">
  <span class="pet" class:unseen={!ready && !!was} bind:this={pet}>
    <span class="side" class:left class:behind><span class="body" bind:this={body}><span class="toy" bind:this={toy}><span class="bob {shownPose}"><Pig pose={shownPose} face={shownFace} sweat={feels.sweat && !fun.act} hearts={fun.act?.hearts} blush={fun.act?.blush} /></span></span></span></span>
  </span>
  {#if word}<span class="word" style:left="{word.x}px" style:top="{word.y}px">{s('oink')}</span>{/if}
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
  .word {
    position: absolute;
    width: 46px;
    height: 22px;
    background: var(--surface);
    border: 2px solid var(--line);
    border-radius: 11px;
    font: 700 12px/18px var(--display);
    text-align: center;
    animation: word 0.25s ease-out;
  }
  @keyframes word {
    0% { transform: scale(0.4); opacity: 0; }
  }
  .toy {
    transform-origin: 50% 60%;
  }
  /* it was somewhere else: not home first */
  .unseen {
    visibility: hidden;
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
