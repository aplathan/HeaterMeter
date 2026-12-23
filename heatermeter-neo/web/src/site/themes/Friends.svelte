<script lang="ts">
  // In the place of the logo: the grill and its friend show how the cook is
  // going and say it. On a phone they speak only when there is something to do.
  import { link } from '../../lib/router.svelte'
  import { base, narrow } from '../data.svelte'
  import { beat, beating } from './beat.svelte'
  import Kamado from './Kamado.svelte'
  import { mood } from './mood'
  import Pet from './Pet.svelte'

  let { now }: { now: boolean } = $props()

  const feels = $derived(mood())
  let away = $state(false)

  $effect(beating)
</script>

<a href={`${base}/`} use:link aria-label="HeaterMeter" class:beat={beat.on}>
  {#key feels.say}
    <span class="grill {feels.move}"><Kamado mood={feels} /></span>
  {/key}
  <span class="friend"><Pet mood={feels} bind:away /></span>
</a>
<div class="say" class:away class:quiet={!now || (narrow.current && !feels.act)} aria-live="polite">
  {#if now && (feels.act || !narrow.current)}<div class="bubble">{feels.say}</div>{/if}
</div>

<style>
  a {
    --size: 82px;
    flex: none;
    display: flex;
    align-items: flex-end;
    border-radius: 24px;
  }
  span {
    display: block;
    transform-origin: 50% 100%;
  }
  .grill {
    width: var(--size);
  }
  .friend {
    width: calc(var(--size) * 0.72);
    margin-left: calc(var(--size) * -0.02);
  }
  .say {
    flex: 0 1 auto;
    min-width: 0;
    /* leaves the friend room to walk under it */
    margin-bottom: 40px;
    transition: transform 0.4s ease-out;
  }
  /* closer to the grill while the friend is out */
  .away {
    transform: translateX(-58px);
    transition-delay: 0.45s;
  }
  .quiet {
    display: none;
  }
  .bubble {
    position: relative;
    padding: 5px 13px 4px;
    background: var(--surface);
    border: 2.5px solid var(--line);
    border-radius: 8px 16px 16px 8px;
    font: 700 15px/1.3 var(--display);
    text-wrap: balance;
    filter: drop-shadow(0 4px 0 var(--card-edge));
  }
  /* points at the two, on its left */
  .bubble::before {
    content: '';
    position: absolute;
    left: -6.75px;
    top: 50%;
    width: 11px;
    height: 11px;
    margin-top: -5.5px;
    background: inherit;
    border: solid var(--line);
    border-width: 0 0 2.5px 2.5px;
    border-bottom-left-radius: 2px;
    transform: scaleX(1.5) rotate(45deg);
  }
  @media (max-width: 559px) {
    a {
      --size: 46px;
      margin: -2px 0;
    }
    /* a line of its own under the two */
    .say {
      order: 2;
      flex: 1 0 100%;
      margin: 0;
      transform: none;
    }
    .quiet {
      display: none;
    }
    .bubble {
      width: fit-content;
      padding: 2px 11px 1px;
      border-radius: 14px;
      font-size: 14px;
    }
    .bubble::before {
      left: 18px;
      top: -7px;
      margin: 0;
      transform: scaleY(1.4) rotate(135deg);
    }
  }
  .hop {
    animation: hop 0.5s cubic-bezier(0.3, 1.6, 0.5, 1);
  }
  .jump {
    animation: jump 0.8s cubic-bezier(0.3, 1.4, 0.5, 1);
  }
  .shake {
    animation: shake 0.45s linear;
  }
  @keyframes hop {
    30% { transform: scale(1.12, 0.86); }
    60% { transform: translateY(-10%) scale(0.94, 1.08); }
  }
  @keyframes jump {
    20% { transform: scale(1.15, 0.82); }
    50% { transform: translateY(-20%) rotate(-6deg) scale(0.92, 1.1); }
    75% { transform: scale(1.08, 0.92); }
  }
  @keyframes shake {
    20%, 60% { transform: translateX(-4%); }
    40%, 80% { transform: translateX(4%); }
  }
</style>
