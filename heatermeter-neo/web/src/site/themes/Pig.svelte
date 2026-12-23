<script module lang="ts">
  export type Pose = 'stand' | 'trot' | 'run' | 'squeeze' | 'leap' | 'jump' | 'startle' | 'sniff' | 'sit' | 'nap'
</script>

<script lang="ts">
  // The friend of the grill in the kawaii look: a pet piglet in a Christmas
  // elf's cap, going to the right. Both are drawn as stickers: a pale edge all
  // around, so that the dark outline shows on any background.
  import type { Mood } from './mood'

  let { face: mood, pose = 'stand', sweat = false, hearts = false, blush = false }: Pick<Mood, 'face' | 'sweat' | 'hearts'> & { pose?: Pose; blush?: boolean } = $props()
  const face = $derived(pose === 'nap' ? 'sleep' : pose === 'jump' && mood === 'dot' ? 'happy' : mood)
  const EYES = [47, 79]

  const BODY = 'M44 42C64 42 78 49 78 62C78 73 66 78 46 78C24 78 11 73 11 60C11 48 25 42 44 42Z'
  const HEAD = 'M62 13C84 13 97 26 97 42C97 58 83 66 62 66C41 66 27 58 27 42C27 26 40 13 62 13Z'
  const EAR = 'M-9 7C-11-4-6-12-1-12C5-12 11-4 10 7Z'
  const TAIL = 'M15 56C9 58 3 55 4 50C5 46 11 47 10 51C9 54 2 53 1 47'
  const LEG = 'M-5-11V-2Q-5 1-1.500 1H1.500Q5 1 5-2V-11Z'
  const CAP = 'M-11 0C-10-10-4-17-14-18C0-26 12-14 11 0Z'
  const TRIM = 'M-12-3Q0-6.500 12-3Q15 0 12 3Q0-.500-12 3Q-15 0-12-3Z'
</script>

{#snippet shape()}
  <g class="tail"><path class="o line" d={TAIL} /></g>
  <g class="hind"><g transform="translate(27 80)"><path class="o skin leg a" d={LEG} /></g><g transform="translate(39 81)"><path class="o skin leg b" d={LEG} /></g></g>
  <g class="fore"><g transform="translate(60 80)"><path class="o skin leg b" d={LEG} /></g><g transform="translate(72 81)"><path class="o skin leg a" d={LEG} /></g></g>
  <path class="o skin body" d={BODY} />
{/snippet}
{#snippet top()}
  <g transform="translate(40 20) rotate(-24)"><path class="o back ear" d={EAR} /></g>
  <g transform="translate(84 20) rotate(24) scale(-1 1)"><path class="o back ear" d={EAR} /></g>
  <path class="o skin" d={HEAD} />
  <g transform="translate(62 14) rotate(-4)"><path class="o cap" d={CAP} /><circle class="o white" cx="-14" cy="-16" r="4.400" /><path class="o white" d={TRIM} /></g>
{/snippet}

<svg class="pig {pose}" viewBox="0 -12 100 94" aria-hidden="true">
  <g class="all">
    <g class="edge">{@render shape()}<g class="head">{@render top()}</g></g>
    {@render shape()}
    <g class="head">
      {@render top()}
      <g class:blush><ellipse class="cheek" cx="41" cy="51.500" rx="6" ry="3.800" /><ellipse class="cheek" cx="85" cy="51.500" rx="6" ry="3.800" /></g>
      {#if face === 'happy'}
        <path class="o line" d="M41 45Q47 37 53 45M73 45Q79 37 85 45" />
        <path class="o mouth" d="M57.500 55.500Q63 57 68.500 55.500Q68 62 63 62Q58 62 57.500 55.500Z" />
      {:else if face === 'dizzy'}
        <path class="o line thin" d="M47 43q1.500-1.500 2.500.500t-2.500 2.500-4-3.500 5-4.500 6 5.500M79 43q1.500-1.500 2.500.500t-2.500 2.500-4-3.500 5-4.500 6 5.500M58 59Q60.500 56.500 63 59T68 58.500" />
      {:else if face === 'wink'}
        <ellipse class="ink" cx="47" cy="43" rx="5.200" ry="6" /><circle class="shine" cx="48.800" cy="40.500" r="2.200" />
        <path class="o line" d="M73 44Q79 38 85 44M57.500 56.500Q60.500 60 63 57.200Q65.500 60 68.500 56.500" />
      {:else if face === 'sleep'}
        <path class="o line" d="M41 43Q47 49 53 43M73 43Q79 49 85 43M60 57Q63 59 66 57" />
      {:else}
        <g class="blink">
          {#each EYES as x (x)}
            <ellipse class="ink" cx={x} cy="43" rx="5.200" ry="6" />
            <circle class="shine" cx={x + 1.800} cy="40.500" r="2.200" /><circle class="shine" cx={x - 1.800} cy="45.800" r="1.100" />
          {/each}
        </g>
        {#if face === 'sad'}
          <path class="o line" d="M40 34L48 30.500M86 34L78 30.500M58.500 60Q63 55.500 67.500 60" />
          <path class="drop" d="M40.500 50q-5 7 0 9.500q5-2.500 0-9.500z" />
        {:else if face === 'gasp'}
          <ellipse class="o mouth" cx="63" cy="58.500" rx="3" ry="3.200" />
        {:else}
          <path class="o line" d="M57.500 56.500Q60.500 60 63 57.200Q65.500 60 68.500 56.500" />
        {/if}
      {/if}
      <ellipse class="o snout" cx="63" cy="49" rx="9" ry="6" />
      <ellipse class="ink" cx="59.800" cy="49" rx="1.500" ry="2.300" /><ellipse class="ink" cx="66.200" cy="49" rx="1.500" ry="2.300" />
    </g>
  </g>
  {#if hearts}
    {#each [[11, 28, 0.9], [22, 11, 0.7]] as [x, y, k] (x)}
      <path class="heart" transform="translate({x} {y}) scale({k})" d="M0 8C-9 2-10-4-7-7C-4-10 0-7 0-4C0-7 4-10 7-7C10-4 9 2 0 8Z" />
    {/each}
  {/if}
  {#if sweat}<path class="drop" d="M99 22q-5 7 0 9.500q5-2.500 0-9.500z" />{/if}
</svg>

<style>
  .pig {
    display: block;
    overflow: visible;
    clip-path: inset(-60% -60% -0.8% -60%);
  }
  .edge :is(path, circle) {
    fill: var(--edge);
    stroke: var(--edge);
    stroke-width: 9;
  }
  .edge .line {
    fill: none;
  }
  .o {
    stroke: var(--face);
    stroke-width: 3.500;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .line {
    fill: none;
  }
  .skin {
    fill: #ffc9da;
  }
  .back {
    fill: #ffa9c5;
  }
  .snout {
    fill: #ff9dbb;
  }
  .cap {
    fill: #f0505f;
  }
  .white,
  .shine {
    fill: #fffbf5;
  }
  .cheek {
    fill: #ff6f9c;
    opacity: 0.5;
  }
  .blush .cheek {
    opacity: 1;
    transform: scale(1.35);
  }
  .cheek {
    transform-box: fill-box;
    transform-origin: center;
    transition: transform 0.25s, opacity 0.25s;
  }
  .thin {
    stroke-width: 2.200;
  }
  .heart {
    fill: #ff6f9c;
    stroke: var(--line);
    stroke-width: 3;
  }
  .ink {
    fill: var(--face);
  }
  .mouth {
    fill: #e0486f;
  }
  .drop {
    fill: #8ed1ff;
    stroke: var(--face);
    stroke-width: 2;
  }

  .head,
  .body,
  .hind,
  .fore,
  .tail,
  .all {
    transition: transform 0.35s ease-out;
  }
  .body {
    transform-origin: 68px 76px;
  }
  .head {
    transform-origin: 56px 60px;
  }
  .sit .body {
    transform: rotate(-9deg) scale(0.86, 1.08);
  }
  .sit .hind {
    transform: translate(3px, -6px);
  }
  .sit .tail {
    transform: translate(8px, 8px);
  }
  .sit .head {
    transform: translateY(-1px);
  }
  .nap .all {
    transform: translateY(3px);
  }
  .nap .hind,
  .nap .fore {
    transform: translateY(-9px);
  }
  .nap .head {
    transform: translateY(13px) rotate(3deg);
  }
  .sniff .head {
    animation: sniff 2.4s ease-in-out;
  }
  .leg {
    transform-origin: 0 -11px;
  }
  .squeeze .a,
  .trot .a,
  .run .a {
    animation: step 0.44s ease-in-out infinite;
  }
  .squeeze .b,
  .trot .b,
  .run .b {
    animation: step 0.44s ease-in-out -0.22s infinite;
  }
  .run .leg {
    animation-duration: 0.26s;
  }
  .leap .hind {
    transform: translate(-3px, -2px) rotate(8deg);
  }
  .leap .fore {
    transform: translate(3px, -4px) rotate(-3deg);
  }
  .blink {
    transform-box: fill-box;
    transform-origin: center;
  }
  /* Now and then, see Friends.svelte */
  :global(.beat) .blink {
    animation: blink 0.3s 0.2s;
  }
  :global(.beat) .ear {
    animation: flick 0.35s 0.7s 2;
  }
  :global(.beat) .tail {
    animation: wag 0.4s 2;
  }
  :global(.beat) .nap .body {
    animation: breathe 1.7s ease-in-out;
  }
  @keyframes step {
    0%, 100% { transform: rotate(24deg); }
    50% { transform: rotate(-24deg); }
  }
  @keyframes sniff {
    15%, 85% { transform: translate(3px, 9px) rotate(7deg); }
    30%, 60% { transform: translate(5px, 12px) rotate(9deg); }
    45%, 72% { transform: translate(5px, 9px) rotate(6deg); }
  }
  @keyframes blink {
    50% { transform: scaleY(0.1); }
  }
  @keyframes flick {
    50% { transform: rotate(-12deg); }
  }
  @keyframes wag {
    50% { transform: translateY(-2px) rotate(3deg); }
  }
  @keyframes breathe {
    50% { transform: scale(1.02, 1.05); }
  }
</style>
