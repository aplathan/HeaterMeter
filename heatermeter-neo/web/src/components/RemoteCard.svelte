<script lang="ts">
  import { get, type Remote } from '../lib/api'
  import { fmtDateTime } from '../lib/format'
  import { t } from '../lib/i18n.svelte'

  let r = $state<Remote | null>(null)

  $effect(() => {
    const load = () => get<Remote>('/remote').then((x) => (r = x), () => {})
    void load()
    const timer = setInterval(load, 10000)
    return () => clearInterval(timer)
  })
</script>

{#if r}
  {@const h = r.https}
  {@const ts = r.tailscale}
  <section class="card">
    <div class="card-head"><h2>{t('remote')}</h2></div>
    <dl>
      <dt>HTTPS</dt>
      <dd>
        {#if !h.enabled}
          {t('not_configured')}
        {:else}
          <a href={`https://${h.fqdn}/`}>https://{h.fqdn}/</a>
          <div class="muted small">
            {#if h.expires}{t('cert_valid')} {fmtDateTime(h.expires)}{h.staging ? ' (test CA)' : ''}
            {:else if h.automatic}{t('cert_waiting')}{/if}
          </div>
        {/if}
        {#if h.error}<div class="err small">{h.error}</div>{/if}
      </dd>
      <dt>Tailscale</dt>
      <dd>
        {#if !ts.status.installed}
          {t('not_installed')}
        {:else if ts.status.state === 'Running'}
          {ts.status.name ?? ''} <span class="num muted">{ts.status.ip ?? ''}</span>
          {#if ts.status.key_expiry}
            <div class="muted small">{t('login_expires')} {fmtDateTime(Date.parse(ts.status.key_expiry) / 1000)}</div>
          {/if}
        {:else}
          {ts.joining ? t('connecting') : t('not_configured')}
        {/if}
        {#if ts.error}<div class="err small">{ts.error}</div>{/if}
      </dd>
    </dl>
    <p class="muted small">{t('remote_help')}</p>
  </section>
{/if}

<style>
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 8px 18px;
    margin: 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  p {
    margin: 12px 0 0;
  }
  .small {
    font-size: 0.82rem;
  }
  .err {
    color: var(--danger);
  }
</style>
