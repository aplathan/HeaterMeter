<script lang="ts">
  // The main character of the kawaii look, the same grill as in favicon.svg.
  // The fire and the lid show what the real one does.
  import type { Mood } from './mood'

  let { mood }: { mood: Mood } = $props()
  const face = $derived(mood.face)
  const EYES = [23.5, 40.5]

  const FLAME = 'M34 4c6 4 10 8 10 13 0 6-5 9-12 9s-12-3-12-9c0-4 2-6 5-8l3 3c3-2 5-5 6-8z'
  const LID = 'M32 21C42 21 50 28 53.600 37H10.400C14 28 22 21 32 21Z'
  const BOWL = 'M10.400 37C9.500 39.500 9 42 9 44C9 55 19 59 32 59S55 55 55 44C55 42 54.500 39.500 53.600 37Z'
  /** Between the bowl and the open lid */
  const GAP = 'M10.400 37L14.100 19.400L53.600 37Z'
  const LEGS = 'M20 57l-3 4M44 57l3 4'
</script>

<svg class="kamado {face} {mood.fire}" class:open={mood.lid} class:sway={mood.sway} viewBox="0 0 64 64" aria-hidden="true">
  <g class="breath">
    <g class="edge">
      <g class="fire"><g class="flicker"><path d={FLAME} /></g></g><g class="lid"><path d={LID} /></g>{#if mood.lid}<path d={GAP} />{/if}<path d={BOWL} /><path d={LEGS} />
    </g>
    <path class="o line" d={LEGS} />
    {#if mood.lid}
      <g class="lid"><path class="o top" d={LID} /></g>
      <path class="o hole" d={GAP} />
    {/if}
    <g class="fire">
      <g class="flicker">
        <path class="o flame" d={FLAME} />
        <path class="core" d="M33 11.500c3 2 4.500 3.500 4.500 5.500 0 1.800-2 3-5.500 3s-5.500-1.200-5.500-3c0-2 5-2.500 6.500-5.500z" />
      </g>
    </g>
    <path class="o bowl" d={BOWL} />
    {#if !mood.lid}
      <path class="o top" d={LID} />
      <path class="shine-line" d="M20 30.500q2-2.500 5-4" />
      <rect class="handle" x="26.500" y="34.700" width="11" height="4.600" rx="2.300" />
    {/if}
    <ellipse class="cheek" cx="16.800" cy="50" rx="3.800" ry="2.500" /><ellipse class="cheek" cx="47.200" cy="50" rx="3.800" ry="2.500" />

    {#if face === 'happy'}
      <path class="o face-line" d="M19.500 47Q23.500 41.500 27.500 47M36.500 47Q40.500 41.500 44.500 47" />
      <path class="mouth" d="M27.500 49.300Q32 50.800 36.500 49.300Q36 55 32 55Q28 55 27.500 49.300Z" />
    {:else if face === 'strain'}
      <path class="o face-line" d="M20 42.500L26.500 45.800L20 49M44 42.500L37.500 45.800L44 49M27.500 52.500Q29.700 50 32 52.300Q34.300 54.500 36.500 52" />
    {:else if face === 'dizzy'}
      <path class="o face-line" d="M20.500 42.500L26.500 48.500M26.500 42.500L20.500 48.500M37.500 42.500L43.500 48.500M43.500 42.500L37.500 48.500" />
      <circle class="ink" cx="32" cy="52" r="2.200" />
    {:else if face === 'wink'}
      <circle class="ink" cx="23.500" cy="45.500" r="4" /><circle class="white" cx="24.800" cy="44" r="1.400" />
      <path class="o face-line" d="M36.500 46.500Q40.500 42 44.500 46.500M27.700 50q2.200 3.200 4.300.500 2.100 2.700 4.300-.500" />
    {:else if face === 'sleep'}
      <path class="o face-line" d="M19.500 45Q23.500 49.500 27.500 45M36.500 45Q40.500 49.500 44.500 45M29.800 51.500Q32 53 34.200 51.500" />
    {:else}
      <g class="blink">
        {#each EYES as x (x)}
          <circle class="ink" cx={x} cy="45.500" r={face === 'dot' ? 3.6 : 4} />
          <circle class="white" cx={x + 1.3} cy="44" r="1.400" /><circle class="white" cx={x - 1.2} cy="47" r="0.700" />
        {/each}
      </g>
      {#if face === 'sad'}
        <path class="o face-line" d="M18 40.500l4.500-1.800M46 40.500l-4.500-1.800M28 54Q32 49.500 36 54" />
        <path class="drop" d="M19.500 49.500q-3.500 5 0 6.800q3.500-1.800 0-6.800z" />
      {:else if face === 'gasp'}
        <ellipse class="mouth" cx="32" cy="52" rx="2.700" ry="2.900" />
      {:else}
        <path class="o face-line" d="M27.700 50q2.200 3.200 4.300.500 2.100 2.700 4.300-.500" />
      {/if}
    {/if}
  </g>
  {#if mood.sweat}<path class="drop" d="M57 27q-4 6 0 8.200q4-2.200 0-8.200z" />{/if}
  {#if face === 'dizzy' && mood.fire === 'out'}<path class="loose" d="M32 17q-4-3.500 0-7t0-7" />{/if}
  {#if face === 'sleep'}<path class="loose" d="M42 13h5.500l-5.500 6h5.500M51 4h4l-4 4.500h4" />{/if}
  {#if mood.hearts}
    {#each [[9, 13], [53, 10]] as [x, y] (x)}
      <path class="heart" transform="translate({x} {y}) scale(.6)" d="M0 8C-9 2-10-4-7-7C-4-10 0-7 0-4C0-7 4-10 7-7C10-4 9 2 0 8Z" />
    {/each}
  {/if}
</svg>

<style>
  .kamado {
    display: block;
    overflow: visible;
    clip-path: inset(-60% -60% 2.4% -60%);
  }
  .edge path {
    fill: var(--edge);
    stroke: var(--edge);
    stroke-width: 7.4;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .o {
    stroke: var(--face);
    stroke-width: 2.9;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .line {
    fill: none;
  }
  .face-line {
    fill: none;
    stroke-width: 2.4;
  }
  .flame {
    fill: #ff8a2b;
  }
  .core {
    fill: #ffd95e;
  }
  .bowl {
    fill: #5cc486;
  }
  .top {
    fill: #9aebb8;
  }
  .hole {
    fill: #8a3a30;
  }
  .shine-line {
    fill: none;
    stroke: #fff;
    stroke-width: 2.6;
    stroke-linecap: round;
  }
  .handle {
    fill: #fffbf5;
    stroke: var(--face);
    stroke-width: 2.2;
  }
  .cheek {
    fill: #ff8fb3;
  }
  .ink {
    fill: var(--face);
  }
  .white {
    fill: #fff;
  }
  .mouth {
    fill: #e0486f;
    stroke: var(--face);
    stroke-width: 2.2;
    stroke-linejoin: round;
  }
  .drop {
    fill: #8ed1ff;
    stroke: var(--face);
    stroke-width: 1.5;
  }
  .loose {
    fill: none;
    stroke: var(--line);
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .heart {
    fill: #ff6f9c;
    stroke: var(--line);
    stroke-width: 2.8;
  }
  .fire {
    transform-origin: 32px 25px;
    transition: transform 0.25s ease-out;
  }
  .out .fire {
    display: none;
  }
  .small .fire {
    transform: scale(0.62);
  }
  .big .fire {
    transform: scale(1.28);
  }
  .lid {
    transform-origin: 53.600px 37px;
    transform: rotate(24deg);
  }
  .kamado:not(.open) .lid {
    transform: none;
  }
  .open .fire {
    transform: translate(-8px, 12px) scale(0.72);
  }
  .flicker {
    transform-origin: 32px 26px;
  }
  .blink {
    transform-box: fill-box;
    transform-origin: center;
  }
  /* Now and then, see Friends.svelte */
  :global(.beat) .flicker {
    animation: flicker 0.9s ease-in-out 2;
  }
  .sway .flicker {
    animation: sway 0.9s ease-in-out;
  }
  @keyframes sway {
    20% { transform: skewX(16deg); }
    45% { transform: skewX(-12deg); }
    70% { transform: skewX(6deg); }
  }
  :global(.beat) .blink {
    animation: blink 0.3s;
  }
  .sleep .breath {
    transform-origin: 32px 60px;
  }
  :global(.beat) .sleep .breath {
    animation: breathe 1.8s ease-in-out;
  }
  @keyframes flicker {
    0%, 100% { transform: none; }
    30% { transform: scale(0.95, 1.07); }
    65% { transform: scale(1.04, 0.95); }
  }
  @keyframes blink {
    50% { transform: scaleY(0.1); }
  }
  @keyframes breathe {
    50% { transform: scale(1.03, 0.96); }
  }
</style>
