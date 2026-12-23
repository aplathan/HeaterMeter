// Eyes blink, the fire flickers and the sparks twinkle in short beats: the
// page can be open all night, and an animation without an end would keep the
// machine busy.
export const beat = $state({ on: false })

export function beating() {
  let end = 0
  const every = setInterval(() => {
    if (document.hidden) return
    beat.on = true
    end = window.setTimeout(() => (beat.on = false), 1800)
  }, 5000)
  return () => {
    clearInterval(every)
    clearTimeout(end)
    beat.on = false
  }
}
