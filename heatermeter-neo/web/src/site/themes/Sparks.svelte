<script lang="ts">
  // Behind everything, in the margins
  import { beat } from './beat.svelte'
</script>

<div class="sparks" class:beat={beat.on} aria-hidden="true">
  {#each [0, 1, 2, 3] as i (i)}
    <svg viewBox="0 0 24 24"><path d="M12 0C13 8 16 11 24 12C16 13 13 16 12 24C11 16 8 13 0 12C8 11 11 8 12 0Z" /></svg>
  {/each}
</div>

<style>
  .sparks {
    position: fixed;
    inset: 0;
    z-index: -1;
    pointer-events: none;
  }
  .sparks svg {
    position: absolute;
    top: 40%;
    left: 3%;
    width: 22px;
    fill: var(--sparkle);
    transform: scale(0.7);
    opacity: 0.6;
  }
  .beat svg {
    animation: twinkle 1.5s ease-in-out;
  }
  .sparks svg:nth-child(2) {
    top: 9%;
    left: 92%;
    width: 14px;
  }
  .sparks svg:nth-child(3) {
    top: 62%;
    left: 95%;
    width: 18px;
  }
  .sparks svg:nth-child(4) {
    top: 78%;
    left: 2%;
    width: 12px;
  }
  @keyframes twinkle {
    0%, 100% { transform: scale(0.7); opacity: 0.6; }
    50% { transform: rotate(20deg); opacity: 1; }
  }
</style>
