<script lang="ts">
  import { ready as estimate, readyText } from '../lib/ready'
  import { fmtTemp, fmtDateTime, fmtDuration } from '../lib/format'
  import { t, lang, setLang } from '../lib/i18n.svelte'
  import { route, link } from '../lib/router.svelte'
  import CookView from './CookView.svelte'
  import { THEMES, applyTheme, theme } from './themes'
  import { admin, api, base, deg, delta, narrow, s, setUnit, sideways, site, start, unit } from './data.svelte'

  start()

  const COLORS = ['var(--c-t0)', 'var(--c-t1)', 'var(--c-t2)', 'var(--c-t3)']
  const path = $derived(route.path.slice(base.length))
  const picked = $derived(Number(/^\/g\/(\d+)/.exec(path)?.[1] ?? 0))
  const listing = $derived(path.startsWith('/g'))
  const cook = $derived(picked ? site.cooks.find((c) => c.id === picked) : site.cooks[0])
  const live = $derived(site.live)
  const pit = $derived(live?.temps[0])
  const food = $derived((live?.temps ?? []).slice(1).map((p, i) => ({ p, i: i + 1 })).filter((x) => x.p.c !== null && (!site.hide.includes(x.i) || x.p.ring)))
  const u = $derived(unit())
  /** When the food is ready: shown with the time the cook started */
  const ready = $derived(
    food.flatMap(({ p }) => {
      const done = live && estimate(p.c, p.hi, p.dph, live.set, live.time)
      return done ? [`${p.n}: ${t('eta').toLowerCase()} ${readyText(done)}`] : []
    }),
  )
  const sign = $derived(`°${u}`)

  const probes = $derived(live?.temps.map((p) => p.n) ?? site.cooks[0]?.probes ?? [])
  let failed = $state(false)

  async function toggle(i: number, box: HTMLInputElement) {
    const show = box.checked
    try {
      await api('/probes', 'PATCH', { hide: show ? site.hide.filter((x) => x !== i) : [...site.hide, i] })
      failed = false
    } catch {
      failed = true
      box.checked = !show
    }
  }

  async function choose(id: string) {
    const old = site.theme
    site.theme = id
    try {
      await api('/theme', 'PATCH', { theme: id })
      failed = false
    } catch {
      failed = true
      site.theme = old
    }
  }

  const skin = $derived(theme(site.theme))
  $effect(() => applyTheme(skin))

  $effect(() => {
    document.documentElement.lang = lang.code
    document.title = pit?.c != null && !listing ? `${fmtTemp(deg(pit.c), 0)}${sign} · HeaterMeter` : 'HeaterMeter'
  })
</script>

<header>
  {#if skin.brand}<skin.brand now={!listing} />
  {:else}<a href={`${base}/`} use:link class="brand"><img src="/favicon.svg" alt="" width="26" height="26" /> <span>HeaterMeter</span></a>{/if}
  <nav>
    <a href={`${base}/`} use:link class:active={!listing}>{s('now')}</a>
    <a href={`${base}/g`} use:link class:active={listing}>{s('cooks')}</a>
  </nav>
  {#if admin}<span class="chip on">{s('admin')}</span>{/if}
  <div class="tools">
    <button class="ghost small" onclick={() => setUnit(u === 'C' ? 'F' : 'C')} title="°C / °F">°{u === 'C' ? 'F' : 'C'}</button>
    <button class="ghost small" onclick={() => setLang(lang.code === 'fi' ? 'en' : 'fi')}>{lang.code === 'fi' ? 'EN' : 'FI'}</button>
  </div>
</header>

<!-- What the controller is doing: beside the title of the cook going on -->
{#snippet doing()}
  {#if live}
    <span class="chip on">
      {#if live.set !== null}{s('target')} {fmtTemp(deg(live.set), 0)}{sign}
      {:else if live.manual !== null}{s('manual')} {live.manual} %
      {:else}{s('off')}{/if}
    </span>
    <span class="chip">{t('fan')} {live.fan ?? 0} %</span>
    {#if site.viewers}<span class="chip">{s('viewers')} {site.viewers}</span>{/if}
    {#if live.lid > 0}<span class="chip on lid">{s('lid')} {live.lid} s</span>{/if}
  {/if}
{/snippet}

<main>
  {#if skin.decor}<skin.decor />{/if}
  {#if !listing}
    {#if live && !site.online}
      <div class="banner warn">{s('offline')} {fmtDateTime(live.time)}</div>
    {/if}
    {#if live && pit && (narrow.current || sideways.current)}
      <!-- the last probe is inside the controller: on a phone it is in the chart only -->
      <section class="strip" class:stale={!site.online}>
        <div class="temps">
          {#each [{ p: pit, i: 0 }, ...food.filter((x) => x.i < 3 || x.p.ring)] as { p, i } (i)}
            <div class="temp" class:ringing={p.ring} style:--pc={COLORS[i]}>
              <div class="name">{p.n}</div>
              <div class="value num">{fmtTemp(deg(p.c))}°</div>
              {#if i > 0 && p.hi !== null}<div class="goal num">→ {fmtTemp(deg(p.hi), 0)}°</div>{/if}
            </div>
          {/each}
        </div>
        <div class="line">
          <span>
            {#if live.set !== null}{s('target')} {fmtTemp(deg(live.set), 0)}{sign}
            {:else if live.manual !== null}{s('manual')} {live.manual} %
            {:else}{s('off')}{/if}
          </span>
          <span>{t('fan')} {live.fan ?? 0} %</span>
          {#if site.viewers}<span>{s('viewers')} {site.viewers}</span>{/if}
          {#if live.lid > 0}<span class="chip on lid">{s('lid')} {live.lid} s</span>{/if}
          {#if live.temps.some((p) => p.ring)}<span class="chip ring">{s('alarm')}</span>{/if}
        </div>
      </section>
    {:else if live && pit}
      <section class="now" class:stale={!site.online}>
        <div class="card pit">
          <h2>{pit.n}</h2>
          <div class="big num">{fmtTemp(deg(pit.c))}<span class="unit">{sign}</span></div>
          {#if pit.ring || !cook?.current}
            <div class="row facts">
              {#if pit.ring}<span class="chip ring">{s('alarm')}</span>{/if}
              {#if !cook?.current}{@render doing()}{/if}
            </div>
          {/if}
        </div>
        {#each food as { p, i } (i)}
          <div class="card probe" style:--pc={COLORS[i]}>
            <h3 title={p.n}>{p.n}</h3>
            <div class="main">
              <div class="mid num">{fmtTemp(deg(p.c))}<span class="unit">{sign}</span></div>
              {#if p.dph}<span class="muted small num">{p.dph > 0 ? '▲' : '▼'} {Math.abs(delta(p.dph)).toFixed(1)}°/h</span>{/if}
            </div>
            <div class="muted small">
              {#if p.hi !== null}→ {fmtTemp(deg(p.hi), 0)}{sign}{/if}
              {#if p.ring}<span class="chip ring">{s('alarm')}</span>{/if}
            </div>
          </div>
        {/each}
      </section>
    {:else if site.loaded}
      <div class="banner info">{s('nothing')}</div>
    {/if}
  {/if}

  {#if listing && !picked}
    <section class="card">
      <h2>{s('cooks')}</h2>
      <ul>
        {#each site.cooks as c (c.id)}
          <li>
            <a href={`${base}/g/${c.id}`} use:link>
              <strong>{c.name || t('untitled')}</strong>
              {#if c.current}<span class="chip on">{s('ongoing')}</span>{/if}
              {#if c.hidden}<span class="chip">{s('hidden')}</span>{/if}
              <span class="muted small">{fmtDateTime(c.started)} · {fmtDuration(c.last - c.started)}</span>
            </a>
          </li>
        {:else}
          <li class="muted">{s('empty')}</li>
        {/each}
      </ul>
    </section>
  {:else if cook}
    {#key cook.id}<CookView {cook} readings={!listing && !!live} ready={!listing && cook.current ? ready : []} {doing} />{/key}
  {:else if site.loaded}
    <div class="card muted">{picked ? t('no_data') : s('empty')}</div>
  {/if}

  {#if failed}<div class="banner warn">{s('failed')}</div>{/if}
  {#if admin && !listing && probes.length === 4}
    <section class="card">
      <h2>{s('shown')}</h2>
      <div class="row facts">
        {#each probes as n, i (i)}
          {#if i > 0}
            <label class="check"><input type="checkbox" checked={!site.hide.includes(i)} onchange={(e) => toggle(i, e.currentTarget)} /> {n}</label>
          {/if}
        {/each}
      </div>
      <small class="muted">{s('shown_help')}</small>
    </section>
  {/if}
  {#if admin && !listing}
    <section class="card">
      <h2>{s('look')}</h2>
      <div class="row facts" role="radiogroup" aria-label={s('look')}>
        {#each THEMES as { id } (id)}
          <label class="check"><input type="radio" name="theme" value={id} checked={site.theme === id} onchange={() => choose(id)} /> {s(`theme_${id}`)}</label>
        {/each}
      </div>
      <small class="muted">{s('look_help')}</small>
    </section>
  {/if}
</main>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: 1200px;
    margin: 0 auto;
    padding: 12px 16px;
  }
  .brand,
  nav {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .brand {
    font-weight: 700;
    color: var(--text);
  }
  header a {
    text-decoration: none;
    color: var(--muted);
  }
  nav a {
    font-weight: 600;
  }
  nav a.active {
    color: var(--text);
  }
  .tools {
    margin-left: auto;
    display: flex;
  }
  main {
    max-width: 1200px;
    margin: 0 auto;
    padding: 4px 16px 40px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  main > :global(*) {
    min-width: 0;
  }
  .now {
    display: flex;
    flex-wrap: wrap;
    gap: 16px;
  }
  .now .card {
    flex: 1 1 190px;
    padding: 10px 16px;
  }
  .now h2,
  .now h3 {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .main {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }
  .strip {
    padding: 0 4px;
  }
  /* names, values and goals each on a line of their own across the probes */
  .temps {
    display: grid;
    grid: auto auto auto / auto-flow minmax(0, 1fr);
    gap: 0 8px;
  }
  .temp {
    display: grid;
    grid-row: span 3;
    grid-template-rows: subgrid;
    min-width: 0;
    padding-top: 4px;
    border-top: 4px solid var(--pc);
  }
  .temp.ringing .value {
    color: var(--danger);
  }
  .name {
    align-self: end;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
    hyphens: auto;
    line-height: 1.2;
    font-size: 0.8rem;
    font-weight: 600;
  }
  .value {
    font-size: clamp(1.2rem, 6.2vw, 1.7rem);
    font-weight: 750;
    letter-spacing: -0.03em;
    line-height: 1.15;
  }
  .goal,
  .line {
    font-size: 0.75rem;
    color: var(--muted);
    line-height: 1.3;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 14px;
    margin-top: 4px;
    font-size: 0.82rem;
  }
  .stale {
    opacity: 0.55;
  }
  .pit {
    background:
      radial-gradient(500px 220px at 0% 0%, color-mix(in srgb, var(--accent) 16%, transparent), transparent 70%),
      var(--surface);
  }
  .probe {
    border-top: 3px solid var(--pc);
  }
  .big {
    font-size: 3.2rem;
    font-weight: 750;
    letter-spacing: -0.04em;
    line-height: 1.1;
  }
  .mid {
    font-size: 2.1rem;
    line-height: 1.2;
    font-weight: 700;
    letter-spacing: -0.03em;
  }
  .unit {
    font-size: 0.4em;
    color: var(--muted);
    margin-left: 4px;
    letter-spacing: 0;
  }
  .facts {
    flex-wrap: wrap;
  }
  input[type='radio'] {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--accent);
  }
  .small {
    font-size: 0.82rem;
  }
  ul {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
  }
  li a {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    align-items: center;
    padding: 12px 4px;
    border-top: 1px solid var(--border);
    color: var(--text);
    text-decoration: none;
  }
  li a .muted {
    margin-left: auto;
  }
  /* A phone on its side: the readings in one row, the page header last */
  @media (orientation: landscape) and (max-height: 500px) and (min-width: 560px) {
    :global(#app) {
      display: flex;
      flex-direction: column;
    }
    header {
      order: 1;
      width: 100%;
    }
    main {
      width: 100%;
      gap: 4px;
      padding: 4px max(6px, env(safe-area-inset-right)) 10px max(6px, env(safe-area-inset-left));
    }
    .strip {
      display: flex;
      align-items: center;
      gap: 16px;
      height: 28px;
    }
    .temps {
      display: flex;
      gap: 14px;
      min-width: 0;
    }
    .temp {
      flex: 0 1 auto;
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 0 0 0 6px;
      border-top: 0;
      border-left: 4px solid var(--pc);
    }
    .name {
      align-self: center;
      max-width: 7.5em;
      font-size: 0.7rem;
      line-height: 1.1;
    }
    .value {
      font-size: 1.15rem;
    }
    .goal {
      white-space: nowrap;
    }
    .line {
      flex: 1 1 0;
      flex-wrap: nowrap;
      min-width: 0;
      margin: 0;
      overflow: hidden;
      white-space: nowrap;
    }
    .line .chip {
      order: -1;
      flex: none;
      padding: 1px 8px;
    }
  }
  @media (max-width: 559px) {
    header {
      padding: 8px;
    }
    main {
      padding: 2px 6px 24px;
      gap: 10px;
    }
  }
  @media (max-width: 480px) {
    .brand span {
      display: none;
    }
    li a .muted {
      margin-left: 0;
      width: 100%;
    }
  }
</style>
