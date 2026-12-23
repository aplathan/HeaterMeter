// Looks of the public site. The admin chooses one for everybody. A look is CSS
// under :root[data-skin='<id>'] on top of app.css, and optionally a component.
// To add one: its CSS and a line here, `theme_<id>` in the texts of
// data.svelte.ts, and the id to the end of THEMES in crates/hm-site/src/store.rs.

import type { Component } from 'svelte'
import './kawaii.css'
import Friends from './Friends.svelte'
import Sparks from './Sparks.svelte'

interface Theme {
  id: string
  /** Browser's own bars: the background of the page, light and dark */
  bars: [string, string]
  /** Behind the content */
  decor?: Component
  /** In the page header instead of the logo and the name */
  brand?: Component<{ now: boolean }>
}

export const THEMES = [
  { id: 'perus', bars: ['#f5f4f1', '#0e0f11'] },
  { id: 'kawaii', bars: ['#f2dfa6', '#211a2e'], decor: Sparks, brand: Friends },
] as const satisfies Theme[]

export const theme = (id: string): Theme => THEMES.find((x) => x.id === id) ?? THEMES[0]

/** The server puts the attribute on the page; this follows later changes. */
export function applyTheme({ id, bars }: Theme) {
  const root = document.documentElement
  if (root.dataset.skin !== id) root.dataset.skin = id
  document.querySelectorAll<HTMLMetaElement>('meta[name=theme-color]').forEach((m) => {
    m.content = bars[m.media.includes('dark') ? 1 : 0]
  })
}
