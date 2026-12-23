<script lang="ts">
  import { encode } from 'uqr'

  let { text }: { text: string } = $props()

  const qr = $derived(encode(text, { border: 3 }))
  const path = $derived(
    qr.data.flatMap((row, y) => row.flatMap((on, x) => (on ? [`M${x} ${y}h1v1h-1z`] : []))).join(''),
  )
</script>

<!-- Always dark on white: many readers cannot scan inverted codes -->
<svg viewBox="0 0 {qr.size} {qr.size}" shape-rendering="crispEdges" role="img" aria-label="QR">
  <rect width={qr.size} height={qr.size} fill="#fff" />
  <path d={path} fill="#000" />
</svg>

<style>
  svg {
    display: block;
    width: min(256px, 100%);
    border-radius: var(--radius-sm);
  }
</style>
