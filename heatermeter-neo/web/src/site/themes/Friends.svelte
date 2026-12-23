<script lang="ts">
  // In the place of the logo: the grill and its friend show how the cook is
  // going and say it. On a phone they speak only when there is something to do.
  import { onMount, tick } from 'svelte'
  import { link } from '../../lib/router.svelte'
  import { base, narrow, sideways, site } from '../data.svelte'
  import { beat, beating } from './beat.svelte'
  import Kamado from './Kamado.svelte'
  import { mood } from './mood'
  import Pet from './Pet.svelte'
  import { player, type Act } from './play.svelte'

  let { now }: { now: boolean } = $props()

  const feels = $derived(mood())
  let away = $state(false)

  $effect(beating)

  // A click on the grill, when it does not lead to another page
  let grill: HTMLElement
  const fun = player(
    [
      { face: 'happy', move: 'giggle', ms: 1200 },
      { face: 'gasp', move: 'puff', ms: 1300, fire: 'big' },
      { face: 'wink', move: 'shy', ms: 1300 },
      { face: 'gasp', move: 'jump', ms: 1300, lid: true },
      { face: 'happy', move: 'jump', ms: 1500, hearts: true },
    ],
    { face: 'dizzy', move: 'tumble', ms: 2300, hearts: true },
  )
  // What it thinks of the pig pushing it, and when it pushes back
  const PUSHED: Act = { face: 'gasp', move: 'wobble', ms: 1000, sway: true }
  const BACK: Act = { face: 'wink', move: 'bump', ms: 1300, sway: true }
  const serious = $derived(!!feels.act || feels.face === 'dizzy')
  $effect(() => {
    void feels.say
    fun.end()
  })
  const shown = $derived.by(() => {
    const a = fun.act
    if (!a) return feels
    // a cold grill does not light up
    const cold = feels.fire === 'out'
    return { ...feels, face: a.face, hearts: a.hearts, sweat: false, fire: cold ? feels.fire : (a.fire ?? feels.fire), lid: !cold && a.lid, sway: a.sway }
  })
  function poke(e: MouseEvent) {
    // with the keyboard it is only a link
    if (now && e.detail > 0 && e.button === 0) fun.poke(grill, serious)
  }

  // They stand on the edge of what is under them: the first box, the line of
  // the first reading on a phone, or the bubble. Moved with a transform, so
  // that nothing on the page moves because of it.
  let pair: HTMLElement
  let drop = $state(0)
  function settle() {
    const r = pair.getBoundingClientRect()
    const g = grill.getBoundingClientRect()
    const x = g.left + g.width / 2
    const feet = r.bottom - new DOMMatrix(getComputedStyle(pair).transform).f
    const edges = [...document.querySelectorAll('header .bubble, header > .chip, main .banner, main .card, main .temp')]
      .map((e) => e.getBoundingClientRect())
      .filter((e) => e.width && e.left < x && e.right > x && e.top > feet - 14)
      .map((e) => e.top + 1)
    // held sideways the header is the last thing on the page
    const to = edges.length ? Math.min(...edges) : pair.parentElement!.getBoundingClientRect().bottom
    drop = to - feet < 44 ? to - feet : 0
  }
  $effect(() => {
    void [feels.say, now, narrow.current, sideways.current, site.online, site.live === null]
    void tick().then(settle)
  })
  onMount(() => {
    const seen = new ResizeObserver(settle)
    for (const e of document.querySelectorAll('header, main')) seen.observe(e)
    addEventListener('resize', settle)
    return () => {
      seen.disconnect()
      removeEventListener('resize', settle)
    }
  })
</script>

<div class="pair" class:beat={beat.on} bind:this={pair} style:transform="translateY({drop}px)">
  <a href={`${base}/`} use:link aria-label="HeaterMeter" onclickcapture={poke}>
    <span class="grill" bind:this={grill}>
      {#key feels.say}<span class={feels.move}><Kamado mood={shown} /></span>{/key}
    </span>
  </a>
  <span class="friend"><Pet mood={feels} {drop} bind:away onpush={(back) => fun.play(grill, back ? BACK : PUSHED)} /></span>
</div>
<div class="say" class:act={feels.act} class:away class:quiet={!now || (narrow.current && !feels.act)} aria-live="polite">
  {#if now && (feels.act || !narrow.current)}<div class="bubble">{feels.say}</div>{/if}
</div>

<style>
  .pair {
    --size: 82px;
    position: relative;
    z-index: 3;
    flex: none;
    display: flex;
    align-items: flex-end;
    user-select: none;
    -webkit-user-select: none;
  }
  a {
    border-radius: 24px;
    touch-action: manipulation;
    -webkit-tap-highlight-color: transparent;
  }
  span {
    display: block;
    transform-origin: 50% 100%;
  }
  .grill {
    width: var(--size);
    /* the feet, not the pale edge around them, are on the ground */
    margin-bottom: calc(var(--size) * -0.024);
  }
  .friend {
    width: calc(var(--size) * 0.72);
    margin-left: calc(var(--size) * -0.02);
  }
  @media (min-width: 560px) {
    /* off the round corner of the box */
    .pair {
      margin-left: 10px;
    }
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
  /* no room for small talk beside the links */
  @media (min-width: 560px) and (max-width: 767px) and (min-height: 501px) {
    .pair {
      --size: 64px;
    }
    .say {
      flex-shrink: 0;
      max-width: 130px;
    }
    .say:not(.act) {
      display: none;
    }
  }
  @media (max-width: 559px) {
    .pair {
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
