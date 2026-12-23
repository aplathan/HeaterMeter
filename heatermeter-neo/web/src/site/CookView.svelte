<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import type { History } from '../lib/api'
  import { fmtDateTime, fmtDuration, fmtTime } from '../lib/format'
  import { t } from '../lib/i18n.svelte'
  import { navigate } from '../lib/router.svelte'
  import Chart from '../components/Chart.svelte'
  import { admin, api, asStatus, base, closeHint, hint, loadCooks, narrow, quickMarks, s, sideways, site, toUnit, touch, unit, type Cook } from './data.svelte'

  /** `readings`: the live values are shown above, so no legend on a phone */
  let { cook, readings = false, ready = [], doing }: { cook: Cook; readings?: boolean; ready?: string[]; doing?: Snippet } = $props()

  // Height of the screen with a phone's address bar in view, so that the chart
  // does not change size while scrolling
  let screen = $state(0)
  const turnHint = $derived(narrow.current && touch.current && !hint.seen)
  const height = $derived(
    sideways.current ? Math.max(200, screen - (readings ? 52 : 20))
    : narrow.current ? Math.max(300, screen - (readings ? 240 : 255) - (turnHint ? 34 : 0))
    : 400,
  )
  $effect(() => {
    if (sideways.current && touch.current && !hint.seen) closeHint()
  })

  const RANGES = [
    ['range_1h', 3600],
    ['range_3h', 3 * 3600],
    ['range_6h', 6 * 3600],
    ['range_12h', 12 * 3600],
    ['range_all', 0],
  ] as const

  let chart: Chart | undefined = $state()
  let raw = $state.raw<History | null>(null)
  let range = $state(0)
  let zoomed = $state(false)
  let failed = $state(false)
  // The page starts a new view for each cook, so these are its own
  // svelte-ignore state_referenced_locally
  let name = $state(cook.name)
  // svelte-ignore state_referenced_locally
  let notes = $state(cook.notes)
  // svelte-ignore state_referenced_locally
  let labels = $state([0, 1, 2, 3].map((i) => cook.labels[i] ?? ''))

  const u = $derived(unit())
  const history = $derived(raw && toUnit(raw, u))
  const following = $derived(cook.current && site.online)
  const status = $derived(following && site.live ? asStatus(site.live, u) : null)
  const names = $derived(cook.probes.length === 4 ? cook.probes : undefined)

  // The list is replaced every minute; the id stays the same
  const id = $derived(cook.id)

  async function load() {
    try {
      raw = await api<History>(`/cooks/${id}/history`)
      failed = false
    } catch {
      failed = true
    }
  }

  // Again when the connection returns: something may have been filled in. And
  // when the unit changes: the live points in the chart are in the old one.
  $effect(() => {
    void following
    void u
    void id
    untrack(load)
  })

  async function edit(f: () => Promise<unknown>) {
    try {
      await f()
      failed = false
    } catch {
      failed = true
    }
    await loadCooks()
  }

  const update = (body: object) => edit(() => api(`/cooks/${cook.id}`, 'PATCH', body))

  let markText = $state('')
  let markTime = $state('')
  /** Null until picked: then the default follows the clock past midnight */
  let pickedDate = $state<string | null>(null)
  let markFailed = $state(false)
  /** For <input type="date">, in local time */
  const local = (ts: number) => new Date((ts - new Date(ts * 1000).getTimezoneOffset() * 60) * 1000).toISOString().slice(0, 10)
  const lastDay = $derived((void site.tick, local(cook.current ? Date.now() / 1000 : cook.last)))
  const markDate = $derived(pickedDate ?? lastDay)

  async function mark(text: string) {
    let time = cook.current ? undefined : cook.last
    if (markTime) {
      time = new Date(`${markDate}T${markTime}`).getTime() / 1000
      markFailed = time < cook.started - 60 || time > (cook.current ? Date.now() / 1000 : cook.last) + 60
      if (markFailed) return
    }
    markFailed = false
    await edit(async () => {
      await api(`/cooks/${cook.id}/marks`, 'POST', { text, t: time })
      markText = ''
      markTime = ''
      pickedDate = null
    })
  }

  async function remove() {
    if (!confirm(t('confirm_delete'))) return
    await edit(async () => {
      await api(`/cooks/${cook.id}`, 'DELETE')
      navigate(`${base}/g`)
    })
  }
</script>

<div class="screen" bind:clientHeight={screen}></div>
<section class="card cook">
  <div class="card-head">
    <div>
      <h2>
        {cook.name || t('untitled')}
        {#if !(narrow.current && readings && cook.current)}<span class="chip" class:on={cook.current}>{cook.current ? s('ongoing') : fmtDuration(cook.last - cook.started)}</span>{/if}
        {#if readings && cook.current && !narrow.current && !sideways.current}{@render doing?.()}{/if}
        {#if cook.hidden}<span class="chip">{s('hidden')}</span>{/if}
      </h2>
      <div class="muted small">{s('from')} {fmtDateTime(cook.started)}</div>
      {#if ready.length}<div class="small num ready">{#each ready as r (r)}<span>{r}</span>{/each}</div>{/if}
    </div>
    <!-- with fingers it is undone the way it was done -->
    {#if zoomed && narrow.current && !touch.current}<button class="small unzoom" onclick={() => chart?.resetZoom()}>⤢ {t('reset_zoom')}</button>{/if}
    {#if !narrow.current}<div class="seg">
      {#if zoomed && !touch.current}<button class="small" onclick={() => chart?.resetZoom()}>⤢ {t('reset_zoom')}</button>{/if}
      {#each RANGES as [k, secs] (k)}
        <button class="small" class:sel={range === secs} onclick={() => (range = secs)}>{t(k)}</button>
      {/each}
    </div>{/if}
  </div>
  {#if failed}<div class="banner warn">{s('failed')}</div>{/if}
  {#if turnHint}
    <div class="turn">
      <svg viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <rect x="3" y="3" width="8" height="14" rx="2" /><path d="M14 5a6 6 0 0 1 6 6m-2.5-2 2.5 2.5L22 9" /><path d="M14 13h5a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H9" />
      </svg>
      <span>{s('turn')}</span>
      <button class="ghost small" aria-label={s('close')} onclick={closeHint}>✕</button>
    </div>
  {/if}
  <Chart bind:this={chart} bind:zoomed resetButton={false} notes={sideways.current && ready.length ? [`${s('from')} ${fmtDateTime(cook.started)}`, ...ready] : []} {history} {names} hide={site.hide} marks={cook.marks} unit={`°${u}`} {status} viewers={{ label: s('viewers'), now: site.viewers }} tick={site.tick} window={narrow.current ? 0 : range} {height} compact={narrow.current} legend={!((narrow.current || sideways.current) && readings)} />
  {#if cook.marks.length}
    <ul class="marks">
      {#each cook.marks as m (m.id)}
        <li>
          <span class="muted num">{fmtTime(m.t)}</span> {m.text}
          {#if admin}<button class="ghost small" aria-label={`${t('delete')}: ${m.text}`} title={t('delete')} onclick={() => edit(() => api(`/cooks/${cook.id}/marks/${m.id}`, 'DELETE'))}>✕</button>{/if}
        </li>
      {/each}
    </ul>
  {/if}
  <div class="row actions">
    <button class="small" onclick={() => chart?.savePng(`${cook.name || 'HeaterMeter'} ${fmtDateTime(cook.started)}`)}>{t('save_png')}</button>
    {#if admin}
      <a class="btn small" href={`${base}/api/cooks/${cook.id}/csv`} download>{t('download_csv')}</a>
      <button class="small" onclick={() => update({ hidden: !cook.hidden })}>{cook.hidden ? s('show') : s('hide')}</button>
      {#if !cook.current}<button class="small danger" onclick={remove}>{t('delete')}</button>{/if}
    {/if}
  </div>
  {#if admin}
    <form onsubmit={(e) => { e.preventDefault(); void mark(markText) }}>
      <fieldset>
        <legend>{s('marks')}</legend>
        <div class="row quick">
          {#each quickMarks() as q (q)}<button type="button" class="small" onclick={() => mark(q)}>＋ {q}</button>{/each}
        </div>
        <div class="names">
          <label class="field">{s('mark_text')}<input bind:value={markText} maxlength="60" required /></label>
          <label class="field">{s('mark_time')}<input type="time" bind:value={markTime} required={markDate !== lastDay} /></label>
          <label class="field">{s('mark_date')}<input type="date" value={markDate} oninput={(e) => (pickedDate = e.currentTarget.value || null)} min={local(cook.started)} max={lastDay} /></label>
        </div>
        {#if markFailed}<div class="banner warn" role="alert">{s('mark_range')}</div>{/if}
        <small class="muted">{s('mark_help')}</small>
      </fieldset>
      <button class="primary">{s('add')}</button>
    </form>
    <form onsubmit={(e) => { e.preventDefault(); void update({ name, notes, labels }) }}>
      <label class="field">{s('name')}<input bind:value={name} maxlength="80" /></label>
      <label class="field">{s('notes')}<textarea bind:value={notes} rows="3" maxlength="4000"></textarea></label>
      <fieldset>
        <legend>{s('probes')}</legend>
        <div class="names">
          {#each cook.device_probes as own, i (i)}
            <label class="field">{own}<input bind:value={labels[i]} placeholder={own} maxlength="40" /></label>
          {/each}
        </div>
        <small class="muted">{s('probes_help')}</small>
      </fieldset>
      <button class="primary">{s('save')}</button>
    </form>
  {/if}
</section>

<style>
  .ready {
    display: flex;
    flex-wrap: wrap;
    gap: 0 14px;
    font-weight: 600;
  }
  /* appears without moving the chart */
  .unzoom {
    margin-block: -6px;
  }
  .cook .card-head {
    flex-wrap: wrap;
    gap: 8px 12px;
  }
  .marks {
    list-style: none;
    margin: 10px 0 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 18px;
    font-size: 0.88rem;
  }
  .quick {
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .actions {
    margin-top: 12px;
    flex-wrap: wrap;
  }
  .small {
    font-size: 0.82rem;
  }
  .screen {
    position: fixed;
    top: 0;
    height: 100vh;
    height: 100svh;
    visibility: hidden;
    pointer-events: none;
  }
  .turn {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 34px;
    font-size: 0.8rem;
    line-height: 1.2;
    color: var(--muted);
  }
  .turn svg {
    flex: none;
  }
  .turn span {
    flex: 1;
  }
  /* A phone on its side: the chart first, everything else below it */
  @media (orientation: landscape) and (max-height: 500px) and (min-width: 560px) {
    .cook {
      display: flex;
      flex-direction: column;
      padding: 6px 8px 10px;
    }
    .cook .card-head {
      order: 1;
      margin: 10px 0 0;
    }
    .cook > :global(*) {
      order: 2;
    }
    .cook > :global(.wrap) {
      order: 0;
    }
  }
  @media (max-width: 559px) {
    .cook {
      padding: 10px 8px;
    }
    .cook .card-head {
      flex-wrap: wrap;
      gap: 8px;
      margin-bottom: 6px;
    }
  }
  form {
    margin-top: 16px;
    display: grid;
    gap: 12px;
    justify-items: start;
  }
  fieldset {
    width: 100%;
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0 0 8px;
    font-weight: 600;
  }
  .names {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 12px;
    margin-bottom: 6px;
  }
  form .field {
    width: 100%;
  }
</style>
