<script lang="ts">
  import { untrack } from 'svelte'
  import uPlot from 'uplot'
  import 'uplot/dist/uPlot.min.css'
  import type { History, Status } from '../lib/api'
  import { lang, locale, t } from '../lib/i18n.svelte'

  let {
    history,
    names = ['Pit', 'Food 1', 'Food 2', 'Ambient'],
    hide = [],
    marks = [],
    unit = '°F',
    status = null,
    tick = 0,
    window: windowSecs = 0,
    height = 340,
    compact = false,
    legend = true,
    zoomed = $bindable(false),
    resetButton = true,
    notes = [],
    viewers = null,
  }: {
    history: History | null
    names?: string[]
    /** Probes left out (0 = pit) */
    hide?: number[]
    /** Lines with a text on the timeline */
    marks?: { t: number; text: string }[]
    unit?: string
    /** Latest live status; appended when `tick` changes */
    status?: Status | null
    tick?: number
    /** Visible time window in seconds (0 = everything) */
    window?: number
    height?: number
    /** For a narrow screen: the plot gets the room of the axes */
    compact?: boolean
    legend?: boolean
    /** The user picked a range by dragging; the view is left alone until reset */
    zoomed?: boolean
    /** False: the page has its own button for `resetZoom` */
    resetButton?: boolean
    /** Lines of text in the upper right corner of the plot */
    notes?: string[]
    /** Public site: people watching the page, a line of its own */
    viewers?: { label: string; now: number } | null
  } = $props()

  let el: HTMLDivElement | undefined = $state()
  let plot: uPlot | null = null
  // Plain (non-reactive) copy of the history plus the live points added since
  let data: (number | null)[][] = [[], [], [], [], [], [], [], [], []]
  let loaded: History | null = null
  let themeKey = $state(0)
  let noteWidth = $state(0)
  let noteHeight = $state(0)
  /** Names and values at the cursor */
  let tip = $state<{ x: number; y: number; room: number; time: string; marks: string[]; rows: { label: string; value: string; color: string }[] } | null>(null)
  let tipWidth = $state(0)
  let tipHeight = $state(0)
  /** A finger hides what is under it: the values stay at the top */
  let finger = false
  /** The zoomed range, kept over a rebuild (turning the phone) */
  let view: { min: number; max: number } | null = null

  function css(name: string) {
    return getComputedStyle(document.documentElement).getPropertyValue(name).trim()
  }

  function toData(h: History | null): (number | null)[][] {
    if (!h) return [[], [], [], [], [], [], [], [], []]
    const out: (number | null)[] = []
    const lid: (number | null)[] = []
    for (const v of h.out) {
      out.push(v === null ? null : v < 0 ? 0 : v)
      lid.push(v !== null && v < 0 ? 100 : null)
    }
    return [...[h.time, h.sp, h.t0, h.t1, h.t2, h.t3].map((a) => [...a]), out, lid, h.viewers ? [...h.viewers] : h.time.map(() => null)]
  }

  /** Clock times, with the date below the first one of each day */
  function timeLabels(_u: uPlot, splits: number[], _axis: number, _space: number, incr: number): string[] {
    const time: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' }
    if (incr < 60) time.second = '2-digit'
    let day = ''
    return splits.map((v) => {
      const d = new Date(v * 1000)
      const date = d.toLocaleDateString(locale(), { day: 'numeric', month: 'numeric' })
      const label = d.toLocaleTimeString(locale(), time)
      if (date === day) return label
      day = date
      return `${label}\n${date}`
    })
  }

  function opts(width: number): uPlot.Options {
    const grid = { stroke: css('--grid'), width: 1 }
    const axis = { stroke: css('--muted'), grid, ticks: { stroke: css('--grid'), width: 1 }, font: '12px ' + css('--font') }
    const temp = (c: string, i: number): uPlot.Series => ({
      label: names[i],
      show: !hide.includes(i),
      class: hide.includes(i) ? 'left-out' : undefined,
      stroke: css(c),
      width: 2,
      spanGaps: false,
      value: (_u, v) => (v == null ? '–' : `${v.toFixed(1)}${unit}`),
    })
    return {
      width,
      height,
      cursor: {
        drag: { x: true, y: false },
        points: { size: 7 },
        // uPlot's own reset would forget the chosen time window
        bind: { dblclick: () => () => (resetZoom(), null) },
      },
      hooks: {
        draw: [drawMarks],
        setCursor: [() => legendLatest(), showTip],
        setSelect: [
          (u) => {
            if (u.select.width > 0) zoomed = true
          },
        ],
      },
      scales: {
        x: { time: true },
        y: { auto: true, range: (_u, min, max) => [Math.floor((min ?? 0) / 25) * 25, Math.ceil(((max ?? 100) + 5) / 25) * 25] },
        pct: { range: [0, 100] },
        // low in the chart, whatever their number
        people: { range: (_u, _min, max) => [0, Math.max(5, (max ?? 0) * 4)] },
      },
      legend: { live: true },
      series: [
        { label: t('chart_time'), value: (_u, v) => (v == null ? '' : new Date(v * 1000).toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' })) },
        {
          label: t('setpoint'),
          stroke: css('--c-sp'),
          width: 1.5,
          dash: [6, 4],
          paths: uPlot.paths.stepped!({ align: 1 }),
          value: (_u, v) => (v == null ? '–' : `${Math.round(v)}${unit}`),
        },
        temp('--c-t0', 0),
        temp('--c-t1', 1),
        temp('--c-t2', 2),
        temp('--c-t3', 3),
        {
          label: t('fan'),
          scale: 'pct',
          stroke: css('--c-out'),
          fill: css('--c-out-fill'),
          width: 1,
          value: (_u, v) => (v == null ? '–' : `${Math.round(v)} %`),
        },
        {
          label: t('lid_open'),
          scale: 'pct',
          stroke: 'transparent',
          fill: css('--c-lid'),
          width: 0,
          paths: uPlot.paths.stepped!({ align: 1 }),
          value: (_u, v) => (v ? '●' : ''),
        },
        {
          label: viewers?.label ?? '',
          show: !!viewers,
          class: viewers ? undefined : 'left-out',
          scale: 'people',
          stroke: css('--c-people') || '#0891b2',
          width: 1.5,
          points: { show: false },
          paths: uPlot.paths.stepped!({ align: 1 }),
          value: (_u, v) => (v == null ? '–' : String(v)),
        },
      ],
      axes: [
        { ...axis, values: timeLabels },
        { ...axis, size: compact ? 45 : 52, values: (_u, s) => s.map((v) => `${v}°`) },
        { ...axis, show: !compact, scale: 'pct', side: 1, size: parseInt(css('--axis-pct')) || 44, grid: { show: false }, values: (_u, s) => s.map((v) => `${v}%`) },
      ],
    }
  }

  /** Drawn on the canvas, so a saved picture has them too */
  function drawMarks(u: uPlot) {
    const { left, top, width, height } = u.bbox
    const g = u.ctx
    const px = g.canvas.width / u.width
    g.save()
    g.beginPath()
    g.rect(left, top, width, height)
    g.clip()
    g.font = `600 ${12 * px}px ${css('--font')}`
    g.textAlign = 'right'
    g.textBaseline = 'alphabetic'
    g.lineJoin = 'round'
    let before = -Infinity
    let end = 0
    for (const m of marks) {
      const x = u.valToPos(m.t, 'x', true)
      if (x < left - 1 || x > left + width + 1) continue
      g.strokeStyle = css('--text')
      g.lineWidth = 1.5 * px
      g.setLineDash([2 * px, 3 * px])
      g.beginPath()
      g.moveTo(x, top)
      g.lineTo(x, top + height)
      g.stroke()
      g.setLineDash([])
      // close to the one before: continue below its text
      const long = g.measureText(m.text).width
      // below the notes in the corner
      const top0 = notes.length && x > left + width - (noteWidth + 12) * px ? (noteHeight + 14) * px : 6 * px
      let y = x - before < 16 * px ? end + 10 * px : top0
      // no room below it either: on the other side of its own line
      const right = y + long > height || x - left < 18 * px
      if (y + long > height) y = top0
      before = x
      end = y + long
      // reads upwards along the line, on its left unless there is no room
      g.save()
      g.translate(right ? x + 14 * px : x - 5 * px, top + y)
      g.rotate(-Math.PI / 2)
      g.strokeStyle = css('--surface')
      g.lineWidth = 4 * px
      g.strokeText(m.text, 0, 0)
      g.fillStyle = css('--text')
      g.fillText(m.text, 0, 0)
      g.restore()
    }
    g.restore()
  }

  const marksKey = $derived(`${JSON.stringify(marks)} ${noteWidth} ${noteHeight}`)
  $effect(() => {
    void marksKey
    untrack(() => plot?.redraw())
  })

  function showTip(u: uPlot) {
    const { left, top, idx } = u.cursor
    if (left == null || left < 0 || idx == null) {
      tip = null
      return
    }
    const time = data[0][idx] as number
    const rows = u.series.flatMap((s, i) => {
      const v = data[i][idx]
      if (i === 0 || !s.show || v == null) return []
      const color = i === 7 ? css('--c-lid') : typeof s.stroke === 'function' ? String(s.stroke(u, i)) : String(s.stroke)
      return [{ label: String(s.label), value: i === 7 ? '' : String((s.value as (u: uPlot, v: number) => string)(u, v)), color }]
    })
    tip = {
      x: u.over.offsetLeft + left,
      y: u.over.offsetTop + (finger ? 0 : (top ?? 0)),
      room: u.over.offsetLeft + u.over.clientWidth,
      time: new Date(time * 1000).toLocaleString(locale(), { day: 'numeric', month: 'numeric', hour: '2-digit', minute: '2-digit' }),
      marks: marks.filter((m) => Math.abs(u.valToPos(m.t, 'x') - left) < 8).map((m) => m.text),
      rows,
    }
  }
  // beside the cursor, on the side with room, and inside the chart
  const tipLeft = $derived(!tip ? 0 : tip.x + 14 + tipWidth <= tip.room ? tip.x + 14 : Math.max(0, tip.x - 14 - tipWidth))
  const tipTop = $derived(!tip ? 0 : Math.max(4, Math.min(tip.y + 12, height - tipHeight - 8)))

  /** Show the latest values in the legend while the cursor is not on the plot. */
  function legendLatest() {
    if (!plot) return
    const n = (data[0] as number[]).length
    if (n && (plot.cursor.left == null || plot.cursor.left < 0)) plot.setLegend({ idx: n - 1 })
  }

  function applyWindow() {
    if (!plot) return
    legendLatest()
    if (zoomed) return
    const xs = data[0] as number[]
    if (!xs.length) return
    const last = xs[xs.length - 1]
    const first = xs[0]
    const min = windowSecs > 0 ? Math.max(first, last - windowSecs) : first
    plot.setScale('x', { min, max: last })
  }

  /** Seconds visible at least when zooming with fingers */
  const CLOSEST = 120

  /** One finger shows the values, two zoom and move the timeline; the page itself stays. */
  function touches(node: HTMLElement) {
    /** Times that were under the fingers when they came down */
    let held: number[] = []
    /** Where a single finger came down, until its direction is known */
    let start: Touch | null = null
    let reading = false
    let hide = 0
    const at = (e: TouchEvent) => {
      const left = plot!.over.getBoundingClientRect().left
      return [...e.touches].slice(0, 2).map((f) => f.clientX - left)
    }
    const hold = (e: TouchEvent) => {
      finger = true
      clearTimeout(hide)
      start = e.touches.length === 1 ? e.touches[0] : null
      reading = false
      held = plot && e.touches.length === 2 ? at(e).map((x) => plot!.posToVal(x, 'x')) : []
      // time to read the values after the finger is lifted
      if (!e.touches.length) hide = window.setTimeout(noTip, 4000)
      else if (held.length) noTip()
    }
    const read = (e: TouchEvent) => {
      if (start) {
        const dx = Math.abs(e.touches[0].clientX - start.clientX)
        const dy = Math.abs(e.touches[0].clientY - start.clientY)
        if (!dx && !dy) return
        // up or down: the page scrolls
        reading = dx > dy
        start = null
      }
      if (!plot || !reading) return
      if (e.cancelable) e.preventDefault()
      plot.setCursor({ left: Math.min(plot.over.clientWidth - 1, Math.max(0, at(e)[0])), top: 0 })
    }
    const move = (e: TouchEvent) => {
      if (e.touches.length === 1) return read(e)
      const xs = data[0] as number[]
      const { min, max } = plot?.scales.x ?? {}
      if (!plot || min == null || max == null || xs.length < 2 || held.length !== e.touches.length) return
      if (e.cancelable) e.preventDefault()
      const p = at(e)
      const width = plot.over.clientWidth
      const first = xs[0]
      const all = xs[xs.length - 1] - first
      let span = max - min
      if (held.length === 2) {
        const perPx = (held[1] - held[0]) / (p[1] - p[0])
        if (!(perPx > 0) || !isFinite(perPx)) return
        span = Math.min(all, Math.max(CLOSEST, perPx * width))
      }
      // the middle of the fingers stays on the time it was put on
      const mid = (a: number[]) => a.reduce((x, y) => x + y, 0) / a.length
      const from = Math.min(first + all - span, Math.max(first, mid(held) - (mid(p) / width) * span))
      zoomed = span < all * 0.99
      if (zoomed) plot.setScale('x', { min: from, max: from + span })
      else applyWindow()
    }
    // Safari zooms the page by its own event
    const stop = (e: Event) => e.preventDefault()
    const on: [string, (e: never) => void][] = [['touchstart', hold], ['touchend', hold], ['touchcancel', hold], ['touchmove', move], ['gesturestart', stop]]
    for (const [k, f] of on) node.addEventListener(k, f as EventListener, { passive: false })
    const mouse = (e: PointerEvent) => {
      if (e.pointerType === 'mouse') finger = false
    }
    node.addEventListener('pointermove', mouse)
    return () => {
      clearTimeout(hide)
      node.removeEventListener('pointermove', mouse)
      for (const [k, f] of on) node.removeEventListener(k, f as EventListener)
    }
  }

  function noTip() {
    plot?.setCursor({ left: -10, top: -10 })
    tip = null
  }

  export function resetZoom() {
    zoomed = false
    applyWindow()
  }

  function build() {
    if (!el) return
    plot?.destroy()
    plot = new uPlot(opts(el.clientWidth || 600), data as uPlot.AlignedData, el)
    if (zoomed && view) plot.setScale('x', view)
    applyWindow()
  }

  // (Re)build when the element, history, names, unit or theme change
  // only. Everything else is read untracked: status updates replace `names`
  // every second and must not rebuild the plot.
  const namesKey = $derived(`${names.join('|')} ${hide.join()}`)
  $effect(() => {
    void themeKey
    void namesKey
    void unit
    void lang.code
    void compact
    void height
    void el
    void history
    untrack(() => {
      if (history !== loaded) {
        data = toData(history)
        loaded = history
        zoomed = false
      }
      build()
    })
    return () => {
      const { min, max } = plot?.scales.x ?? {}
      view = min != null && max != null ? { min, max } : null
      plot?.destroy()
      plot = null
      tip = null
    }
  })

  $effect(() => {
    void windowSecs
    untrack(() => {
      zoomed = false
      applyWindow()
    })
  })

  // Live append
  $effect(() => {
    void tick
    untrack(appendLive)
  })

  function appendLive() {
    const s = status
    if (!plot || !s || !history) return
    const xs = data[0] as number[]
    if (xs.length && s.time <= xs[xs.length - 1]) return
    const sp = typeof s.set === 'number' && s.set > 0 ? s.set : null
    const row = [s.time, sp, s.temps[0]?.c ?? null, s.temps[1]?.c ?? null, s.temps[2]?.c ?? null, s.temps[3]?.c ?? null,
      s.lid > 0 ? 0 : s.fan.c, s.lid > 0 ? 100 : null, viewers?.now ?? null]
    row.forEach((v, i) => data[i].push(v))
    plot.setData(data as uPlot.AlignedData, false)
    // without this the plot is not redrawn while zoomed
    if (zoomed) plot.redraw()
    else applyWindow()
  }

  /** Save what the chart shows now, with a title and a legend, as a PNG. */
  export function savePng(title: string) {
    if (!plot) return
    const src = plot.ctx.canvas
    const px = src.width / plot.width // device pixels per CSS pixel
    const pad = 14 * px
    const line = 20 * px
    const shown = plot.series.filter((s, i) => i > 0 && i !== 7 && s.show && data[i].some((v) => v !== null))
    const c = document.createElement('canvas')
    const g = c.getContext('2d')!
    const font = (weight: number, size: number) => `${weight} ${size * px}px ${css('--font')}`
    // lay the legend out first, to know the height
    g.font = font(400, 12)
    const width = src.width + 2 * pad
    let x = pad
    let row = 0
    const legend = shown.map((s) => {
      const label = String(s.label)
      const w = g.measureText(label).width + 34 * px
      if (x > pad && x + w > width - pad) {
        x = pad
        row++
      }
      const at = { label, color: s.stroke as unknown, x, row }
      x += w
      return at
    })
    c.width = width
    c.height = src.height + 3 * pad + line * (row + 2)
    g.fillStyle = css('--surface')
    g.fillRect(0, 0, c.width, c.height)
    g.fillStyle = css('--text')
    g.font = font(600, 15)
    g.fillText(title, pad, pad + 14 * px)
    const top = pad + line + pad / 2
    g.drawImage(src, pad, top)
    g.font = font(400, 12)
    for (const l of legend) {
      const y = top + src.height + pad + l.row * line
      // uPlot turns `stroke` into a function
      g.fillStyle = typeof l.color === 'function' ? l.color(plot, 0) : String(l.color)
      g.fillRect(l.x, y, 12 * px, 12 * px)
      g.fillStyle = css('--text')
      g.fillText(l.label, l.x + 18 * px, y + 11 * px)
    }
    c.toBlob((blob) => {
      if (!blob) return
      const a = document.createElement('a')
      a.href = URL.createObjectURL(blob)
      a.download = `${title.replace(/[\\/:*?"<>|]+/g, '-')}.png`
      a.click()
      setTimeout(() => URL.revokeObjectURL(a.href), 10000)
    }, 'image/png')
  }

  /** Double click: back to the selected time range (uPlot shows everything). */
  $effect(() => {
    if (!el) return
    const untouch = touches(el)
    const ro = new ResizeObserver(() => plot?.setSize({ width: el!.clientWidth, height }))
    ro.observe(el)
    const mq = matchMedia('(prefers-color-scheme: dark)')
    const bump = () => themeKey++
    mq.addEventListener('change', bump)
    const mo = new MutationObserver(bump)
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-skin'] })
    // the canvas does not take a font into use when it arrives
    document.fonts.addEventListener('loadingdone', bump)
    return () => {
      untouch()
      ro.disconnect()
      mq.removeEventListener('change', bump)
      mo.disconnect()
      document.fonts.removeEventListener('loadingdone', bump)
    }
  })
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && zoomed && resetZoom()} />

<div class="wrap" style:--plot={`${height}px`} class:compact class:nolegend={!legend}>
  <div class="chart" bind:this={el} role="figure"></div>
{#if history && history.time.length === 0}
  <div class="empty muted">{t('no_data')}</div>
{/if}
  {#if notes.length}
    <div class="notes num" bind:clientWidth={noteWidth} bind:clientHeight={noteHeight}>
      {#each notes as n (n)}<div>{n}</div>{/each}
    </div>
  {/if}
  {#if tip}
    <div class="tip num" aria-hidden="true" style:transform={`translate(${tipLeft}px, ${tipTop}px)`} bind:offsetWidth={tipWidth} bind:offsetHeight={tipHeight}>
      <div class="when">{tip.time}</div>
      {#each tip.marks as m, i (i)}<div class="mark">{m}</div>{/each}
      {#each tip.rows as r (r.label)}
        <div class="row"><i style:background={r.color}></i><span>{r.label}</span><b>{r.value}</b></div>
      {/each}
    </div>
  {/if}
  {#if zoomed && resetButton}<button class="small reset" aria-label={t('reset_zoom')} title={t('reset_zoom')} onclick={resetZoom}>⤢</button>{/if}
</div>

<style>
  /* up and down still scrolls the page */
  .wrap :global(.uplot) {
    touch-action: pan-y;
  }
  @media (pointer: coarse) {
    .reset {
      display: none;
    }
  }
  .notes {
    position: absolute;
    top: 14px;
    right: calc(var(--axis-pct, 44px) + 16px);
    z-index: 4;
    padding: 2px 8px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--surface) 86%, transparent);
    font-size: 0.8rem;
    font-weight: 600;
    text-align: right;
    pointer-events: none;
  }
  .tip {
    position: absolute;
    top: 0;
    left: 0;
    z-index: 6;
    max-width: 240px;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: color-mix(in srgb, var(--surface) 94%, transparent);
    box-shadow: var(--shadow);
    font-size: 0.8rem;
    line-height: 1.5;
    pointer-events: none;
  }
  .tip .when {
    color: var(--muted);
  }
  .tip .mark {
    font-weight: 700;
  }
  .tip .row {
    display: flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
  }
  .tip .row span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tip .row b {
    margin-left: auto;
    padding-left: 8px;
  }
  .tip i {
    flex: none;
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }
  .compact .notes {
    right: 28px;
  }
  .nolegend :global(.u-legend) {
    display: none;
  }
  .wrap.compact :global(.u-legend) {
    font-size: 0.75rem;
    margin-top: 2px;
  }
  .wrap.compact :global(.u-legend .u-series) {
    padding: 0 4px;
  }
  .wrap {
    position: relative;
    min-width: 0;
  }
  .reset {
    position: absolute;
    /* the empty corner under the right axis: nothing of the chart is there */
    top: calc(var(--plot) - 30px);
    right: 0;
    z-index: 5;
    width: 36px;
    height: 30px;
    min-height: 0;
    padding: 0;
  }
  .chart {
    width: 100%;
    min-width: 0;
    min-height: 200px;
    overflow: hidden;
  }
  .empty {
    text-align: center;
    padding: 8px;
  }
  .chart :global(.u-legend) {
    font-size: 0.82rem;
    color: var(--muted);
    margin-top: 6px;
  }
  .chart :global(.u-legend .u-series) {
    padding: 2px 6px;
    cursor: pointer;
  }
  .chart :global(.u-legend .left-out) {
    display: none;
  }
  .chart :global(.u-legend .u-value) {
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }
  .chart :global(.u-legend .u-off) {
    opacity: 0.35;
  }
  .chart :global(.u-select) {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
  }
</style>
