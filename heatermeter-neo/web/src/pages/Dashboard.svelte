<script lang="ts">
  import { get, post, send, type History, type Session } from '../lib/api'
  import { live, refreshInfo, units } from '../lib/live.svelte'
  import { fmtDateTime, fmtDuration, unitSymbol } from '../lib/format'
  import { t } from '../lib/i18n.svelte'
  import { link } from '../lib/router.svelte'
  import PitCard from '../components/PitCard.svelte'
  import ProbeCard from '../components/ProbeCard.svelte'
  import Chart from '../components/Chart.svelte'

  const COLORS = ['var(--c-t0)', 'var(--c-t1)', 'var(--c-t2)', 'var(--c-t3)']
  const RANGES: [string, number][] = [
    ['range_1h', 3600],
    ['range_3h', 3 * 3600],
    ['range_6h', 6 * 3600],
    ['range_12h', 12 * 3600],
    ['range_all', 0],
  ]

  let chart: Chart | undefined = $state()
  let range = $state(loadRange())
  let history = $state<History | null>(null)
  let loaded = ''
  let cook = $state<Session | null>(null)

  function loadRange(): number {
    try {
      const v = parseInt(localStorage.getItem('range') ?? '')
      if (RANGES.some(([, s]) => s === v)) return v
    } catch {
      /* ignore */
    }
    return 3 * 3600
  }

  function setRange(v: number) {
    range = v
    try {
      localStorage.setItem('range', String(v))
    } catch {
      /* ignore */
    }
  }

  async function load() {
    try {
      const id = live.info?.session
      cook = (await get<Session[]>('/sessions')).find((s) => s.id === id) ?? null
    } catch {
      cook = null
    }
    try {
      history = await get<History>('/sessions/current/history?points=2500')
    } catch {
      history = { step: 1, time: [], sp: [], t0: [], t1: [], t2: [], t3: [], out: [], fan: [], servo: [] }
    }
  }

  // Reload history when the current session changes (new cook, reconnect)
  // and when recording starts or stops
  $effect(() => {
    const key = `${live.info?.session} ${live.info?.recording}`
    if (live.info && key !== loaded) {
      loaded = key
      void load()
    }
  })

  async function newCook() {
    await post('/sessions/new')
    // it starts with the next measurement
    setTimeout(refreshInfo, 1500)
  }

  async function rename() {
    if (!cook) return
    const name = prompt(t('cook_name'), cook.name)
    if (name === null) return
    await send('PATCH', `/sessions/${cook.id}`, { name })
    await load()
  }

  const recording = $derived(live.info?.recording ?? false)

  const unit = $derived(unitSymbol(units()))
  const status = $derived(live.status)
  const names = $derived((status?.temps ?? []).map((p) => p.n))
  const now = $derived(status?.time ?? Date.now() / 1000)
  const hide = $derived(live.info?.hide_probes ?? [])
  // one whose alarm is ringing is shown anyway
  const food = $derived((status?.temps ?? []).slice(1).map((p, i) => ({ p, i: i + 1 })).filter((x) => !hide.includes(x.i) || x.p.a.r))
</script>

<div class="layout">
  <div class="top">
    <PitCard {status} {unit} lidtrack={live.info?.lidtrack_enabled ?? false} />
    <div class="probes">
      {#each food as { p, i } (i)}
        <ProbeCard probe={p} index={i} {unit} {now} color={COLORS[i]} set={status?.set ?? null} noise={status?.adc?.[5 - i] ?? null} />
      {/each}
    </div>
  </div>

  <section class="card">
    <div class="card-head">
      <div>
        <h2>
          {cook ? cook.name || t('untitled') : t('history')}
          {#if cook}<span class="chip" class:on={recording}>{recording ? t('recording') : t('previous_cook')}</span>{/if}
        </h2>
        {#if cook}
          <div class="muted small">
            {fmtDateTime(cook.started)}{recording ? '' : ` · ${fmtDuration(cook.last - cook.started)}`}
          </div>
        {/if}
      </div>
      <div class="seg">
        {#if recording}
          {#each RANGES as [k, s] (k)}
            <button class="small" class:sel={range === s} onclick={() => setRange(s)}>{t(k as 'range_1h')}</button>
          {/each}
        {/if}
        <button class="small" onclick={() => chart?.savePng(`HeaterMeter ${fmtDateTime(now)}`)}>{t('save_png')}</button>
      </div>
    </div>
    <Chart bind:this={chart} {history} {names} {hide} {unit} status={recording ? status : null} tick={live.tick} window={recording ? range : 0} />
    <div class="row actions">
      <button class="small primary" onclick={newCook}>＋ {t('new_session')}</button>
      {#if cook}<button class="small" onclick={rename}>{t('rename')}</button>{/if}
      <a class="btn small" href="/history" use:link>{t('all_cooks')}</a>
    </div>
  </section>

  {#if live.pidint}
    <section class="card">
      <div class="card-head"><h2>{t('pidint')}</h2></div>
      <div class="row num muted">
        B {live.pidint.b} · P {live.pidint.p} · I {live.pidint.i} · D {live.pidint.d} · ΔT {live.pidint.t}
      </div>
    </section>
  {/if}
</div>

<style>
  .actions {
    margin-top: 12px;
    flex-wrap: wrap;
  }
  .small {
    font-size: 0.82rem;
  }
  .layout {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .layout > :global(*),
  .top > :global(*) {
    min-width: 0;
  }
  .top {
    display: grid;
    grid-template-columns: minmax(320px, 1.1fr) 2fr;
    gap: 16px;
  }
  .probes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 16px;
  }
  @media (max-width: 900px) {
    .top {
      grid-template-columns: 1fr;
    }
  }
</style>
