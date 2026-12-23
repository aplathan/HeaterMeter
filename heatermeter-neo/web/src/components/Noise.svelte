<script lang="ts">
  import { setValues } from '../lib/api'
  import { live } from '../lib/live.svelte'
  import { t } from '../lib/i18n.svelte'
  import { cfg } from '../lib/settings.svelte'
  import { PINS, SAMPLE_MS } from '../lib/noise'

  const W = 640
  const H = 220
  const PAD = { l: 40, r: 10, t: 10, b: 24 }

  let pin = $state<number | null>(null)

  async function select(p: number | null) {
    // samples of the previous input must not be shown under the new name
    live.noise = []
    pin = p
    await setValues({ tp: `,${p ?? 255}` })
  }

  async function togglePid() {
    const on = !live.pidint
    await setValues({ tp: on ? '1' : '0' })
    // the last event may still be on its way
    if (!on) setTimeout(() => (live.pidint = null), 1500)
  }

  // Stop the dump when leaving the page: it is extra serial traffic
  $effect(() => () => {
    if (pin !== null) void setValues({ tp: ',255' })
    live.noise = []
  })

  const label = (p: (typeof PINS)[number]) => (p.probe === undefined ? t(p.label!) : cfg(`pn${p.probe}`) || String(p.probe))

  const g = $derived.by(() => {
    const v = live.noise
    if (v.length < 2) return null
    const min = Math.min(...v) - 1
    const max = Math.max(...v) + 1
    const x = (i: number) => PAD.l + (i / (v.length - 1)) * (W - PAD.l - PAD.r)
    const y = (n: number) => PAD.t + ((max - n) / (max - min)) * (H - PAD.t - PAD.b)
    const step = Math.max(1, Math.ceil((max - min) / 6))
    const ticks: number[] = []
    for (let n = Math.ceil(min); n <= max; n += step) ticks.push(n)
    const median = [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)]
    const avg = v.reduce((a, b) => a + b, 0) / v.length
    return {
      points: v.map((n, i) => `${x(i).toFixed(1)},${y(n).toFixed(1)}`).join(' '),
      ticks: ticks.map((n) => ({ n, y: y(n) })),
      median,
      avg,
      range: Math.max(...v) - Math.min(...v),
      yMedian: y(median),
      yAvg: y(avg),
      ms: (v.length - 1) * SAMPLE_MS,
    }
  })
</script>

<section class="card">
  <div class="card-head">
    <h2>{t('noise')}</h2>
    <button class="small" onclick={togglePid}>{t('pidint')}: {live.pidint ? t('stop') : t('start')}</button>
  </div>
  <p class="muted">{t('noise_help')}</p>
  <div class="seg">
    {#each PINS as p (p.pin)}
      {@const n = live.status?.adc?.[p.pin]}
      <button class="small" class:sel={pin === p.pin} onclick={() => select(p.pin)}>
        {label(p)}
        {#if n != null}<span class="n num" class:bad={n >= 5}>±{n}</span>{/if}
      </button>
    {/each}
    <button class="small ghost" disabled={pin === null} onclick={() => select(null)}>{t('stop')}</button>
  </div>
  {#if live.pidint}
    <p class="num muted">
      B {live.pidint.b} · P {live.pidint.p} · I {live.pidint.i} · D {live.pidint.d} · ΔT {live.pidint.t}
    </p>
  {/if}
  {#if pin !== null}
    {#if g}
      <svg viewBox="0 0 {W} {H}" role="img" aria-label={t('noise')}>
        {#each g.ticks as k (k.n)}
          <line x1={PAD.l} x2={W - PAD.r} y1={k.y} y2={k.y} class="grid" />
          <text x={PAD.l - 6} y={k.y + 4} text-anchor="end">{k.n}</text>
        {/each}
        <text x={PAD.l} y={H - 6}>0 ms</text>
        <text x={W - PAD.r} y={H - 6} text-anchor="end">{g.ms.toFixed(1)} ms</text>
        <line x1={PAD.l} x2={W - PAD.r} y1={g.yMedian} y2={g.yMedian} class="median" />
        <line x1={PAD.l} x2={W - PAD.r} y1={g.yAvg} y2={g.yAvg} class="avg" />
        <polyline points={g.points} class="wave" />
      </svg>
      <div class="row muted num legend">
        <span class="k median">{t('median')} {g.median}</span>
        <span class="k avg">{t('average')} {g.avg.toFixed(1)}</span>
        <span>{t('noise_range')} {g.range}</span>
      </div>
    {:else}
      <p class="muted">{t('noise_waiting')}</p>
    {/if}
  {/if}
</section>

<style>
  p {
    margin: 0 0 12px;
  }
  p.num {
    margin-top: 12px;
  }
  .n {
    opacity: 0.7;
    font-size: 0.85em;
  }
  .n.bad {
    color: var(--danger);
    opacity: 1;
  }
  .sel .n.bad {
    color: inherit;
  }
  svg {
    display: block;
    width: 100%;
    margin-top: 14px;
  }
  text {
    fill: var(--muted);
    font-size: 12px;
  }
  .grid {
    stroke: var(--grid);
  }
  .wave {
    fill: none;
    stroke: var(--c-t1);
    stroke-width: 1.5;
  }
  line.median {
    stroke: var(--c-t2);
    stroke-dasharray: 6 4;
  }
  line.avg {
    stroke: var(--c-t0);
    stroke-dasharray: 2 4;
  }
  .legend {
    font-size: 0.85rem;
  }
  .k::before {
    content: '';
    display: inline-block;
    width: 14px;
    border-top: 2px dashed;
    margin-right: 6px;
    vertical-align: middle;
  }
  .k.median::before {
    color: var(--c-t2);
  }
  .k.avg::before {
    color: var(--c-t0);
  }
</style>
