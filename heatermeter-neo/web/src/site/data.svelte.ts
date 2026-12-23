// Live state and helpers of the public site. The server speaks Celsius.

import { MediaQuery } from 'svelte/reactivity'
import type { History, Status } from '../lib/api'
import { lang } from '../lib/i18n.svelte'

export interface Probe {
  n: string
  c: number | null
  dph: number | null
  lo: number | null
  hi: number | null
  ring: string | null
}

export interface Live {
  time: number
  unit: 'C' | 'F'
  set: number | null
  manual: number | null
  lid: number
  out: number | null
  fan: number | null
  servo: number | null
  temps: Probe[]
}

export interface Mark {
  id: number
  t: number
  text: string
}

export interface Cook {
  /** What was done when */
  marks: Mark[]
  id: number
  name: string
  notes: string
  started: number
  last: number
  hidden: boolean
  /** Names to show */
  probes: string[]
  /** Admin only: given names (empty = the device's own) and the device's own */
  labels: string[]
  device_probes: string[]
  current: boolean
}

export const admin = location.pathname.startsWith('/hallinta')
export const base = admin ? '/hallinta' : ''

function savedUnit(): 'C' | 'F' | null {
  try {
    const u = localStorage.getItem('unit')
    return u === 'C' || u === 'F' ? u : null
  } catch {
    return null
  }
}

export const site = $state({
  live: null as Live | null,
  /** Probes not shown */
  hide: [] as number[],
  /** Look of the site, the same for everybody */
  theme: document.documentElement.dataset.skin ?? 'perus',
  online: false,
  /** Pages open now */
  viewers: 0,
  loaded: false,
  tick: 0,
  cooks: [] as Cook[],
  unit: savedUnit(),
})

/** A phone held upright: the chart gets the screen, the readings one line */
export const narrow = new MediaQuery('max-width: 559px')
/** A phone on its side. The width keeps out an upright phone whose keyboard is open. */
export const sideways = new MediaQuery('(orientation: landscape) and (max-height: 500px) and (min-width: 560px)')
export const touch = new MediaQuery('pointer: coarse')

function hintSeen(): boolean {
  try {
    return localStorage.getItem('turnHint') === 'seen'
  } catch {
    return false
  }
}

/** The advice to turn the phone is shown until it is closed or followed */
export const hint = $state({ seen: hintSeen() })

export function closeHint() {
  hint.seen = true
  try {
    localStorage.setItem('turnHint', 'seen')
  } catch {
    /* storage unavailable */
  }
}

export const unit = () => site.unit ?? site.live?.unit ?? 'C'

export function setUnit(u: 'C' | 'F') {
  site.unit = u
  try {
    localStorage.setItem('unit', u)
  } catch {
    /* storage unavailable */
  }
}

export const deg = (c: number | null | undefined, u = unit()) => (c == null ? null : u === 'F' ? c * 1.8 + 32 : c)
/** A difference, not a temperature */
export const delta = (c: number, u = unit()) => (u === 'F' ? c * 1.8 : c)

export function toUnit(h: History, u: 'C' | 'F'): History {
  const f = (a: (number | null)[]) => a.map((v) => deg(v, u))
  return { ...h, sp: f(h.sp), t0: f(h.t0), t1: f(h.t1), t2: f(h.t2), t3: f(h.t3) }
}

/** The live values in the form the chart takes */
export function asStatus(l: Live, u: 'C' | 'F'): Status {
  return {
    time: l.time,
    set: deg(l.set, u),
    lid: l.lid,
    fan: { c: l.out, a: null, f: l.fan, s: l.servo },
    temps: l.temps.map((p) => ({ n: p.n, c: deg(p.c, u), a: { l: null, h: null, r: null } })),
  }
}

export async function api<T>(path: string, method = 'GET', body?: unknown): Promise<T> {
  const r = await fetch(`${base}/api${path}`, {
    method,
    headers: body === undefined ? {} : { 'content-type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!r.ok) throw new Error(`${r.status}`)
  return r.json() as Promise<T>
}

export async function loadCooks() {
  try {
    site.cooks = await api<Cook[]>('/cooks')
  } catch {
    /* tried again soon */
  }
  site.loaded = true
}

export function start() {
  let es: EventSource
  const connect = () => {
    es = new EventSource(`${base}/api/events`)
    es.addEventListener('state', (e) => {
      const s = JSON.parse((e as MessageEvent).data) as { online: boolean; live: Live | null; hide: number[]; theme: string; viewers: number }
      site.online = s.online
      site.viewers = s.viewers
      if (s.live?.time !== site.live?.time) site.tick++
      site.live = s.live
      if (s.hide.join() !== site.hide.join()) site.hide = s.hide
      site.theme = s.theme
    })
    es.addEventListener('error', () => {
      site.online = false
      if (es.readyState === EventSource.CLOSED) setTimeout(connect, 5000)
    })
  }
  connect()
  void loadCooks()
  setInterval(loadCooks, 60000)
}

const texts = {
  fi: {
    now: 'Nyt',
    cooks: 'Grillaukset',
    admin: 'Hallinta',
    offline: 'Grilliin ei ole yhteyttä. Viimeisin tieto',
    nothing: 'Grilli ei ole nyt päällä.',
    target: 'Tavoite',
    manual: 'Käsiohjaus',
    off: 'Pois',
    lid: 'Kansi auki',
    viewers: 'Katselijoita',
    ongoing: 'Käynnissä',
    last: 'Viimeisin grillaus',
    empty: 'Ei vielä grillauksia.',
    hidden: 'Piilotettu',
    hide: 'Piilota yleisöltä',
    show: 'Näytä yleisölle',
    notes: 'Muistiinpanot (vain hallinnassa)',
    name: 'Nimi',
    probes: 'Anturien nimet tässä grillauksessa',
    probes_help: 'Tyhjä kenttä = HeaterMeterin oma nimi.',
    save: 'Tallenna',
    failed: 'Ei onnistunut',
    from: 'alkoi',
    alarm: 'Hälytys',
    turn: 'Käännä puhelin: kaavio koko näytölle',
    close: 'Sulje vinkki',
    marks: 'Merkinnät aikajanalla',
    mark_text: 'Mitä tapahtui',
    mark_time: 'Kellonaika (tyhjä = nyt)',
    mark_date: 'Päivä',
    mark_range: 'Ajan pitää olla grillauksen alun ja nykyhetken (tai lopun) välissä.',
    mark_help: 'Nappi lisää merkinnän heti. Merkinnät näkyvät kaikille.',
    add: 'Lisää',
    shown: 'Näytettävät mittarit',
    shown_help: 'Koskee koko saittia, myös vanhoja grillauksia. Piilotetunkin mittarin lukemat tallentuvat.',
    look: 'Teema',
    look_help: 'Koko saitin ulkoasu. Vaihtuu heti kaikille kävijöille.',
    theme_perus: 'Perus',
    theme_kawaii: 'Kawaii',
    m_sleep: 'Zzz… odotan seuraavaa grillausta.',
    m_offline: 'Hups, yhteys grilliin katkesi.',
    m_alarm: 'Apua, hälytys!',
    m_lid: 'Kansi on auki, lämpö karkaa!',
    m_done: 'on tavoitteessa!\u00a0♡',
    m_soon: 'on kohta tavoitteessa!',
    m_good: 'Grillin lämpö on kohdallaan.',
    m_cold: 'Grilli on alle tavoitteen.',
    m_hot: 'Huh, grilli on yli tavoitteen!',
    m_watch: 'Pidän grilliä silmällä.',
    oink: 'Röh!',
  },
  en: {
    now: 'Now',
    cooks: 'Cooks',
    admin: 'Admin',
    offline: 'No connection to the grill. Latest reading',
    nothing: 'The grill is not on right now.',
    target: 'Target',
    manual: 'Manual',
    off: 'Off',
    lid: 'Lid open',
    viewers: 'Watching',
    ongoing: 'Going on',
    last: 'Latest cook',
    empty: 'No cooks yet.',
    hidden: 'Hidden',
    hide: 'Hide from the public',
    show: 'Show to the public',
    notes: 'Notes (admin only)',
    name: 'Name',
    probes: 'Probe names in this cook',
    probes_help: 'Empty = the name set in HeaterMeter.',
    save: 'Save',
    failed: 'Failed',
    from: 'started',
    alarm: 'Alarm',
    turn: 'Turn your phone: full-screen chart',
    close: 'Close the tip',
    marks: 'Marks on the timeline',
    mark_text: 'What happened',
    mark_time: 'Time (empty = now)',
    mark_date: 'Date',
    mark_range: 'The time must be between the start of the cook and now (or its end).',
    mark_help: 'A button adds the mark at once. Everyone can see the marks.',
    add: 'Add',
    shown: 'Thermometers shown',
    shown_help: 'Applies to the whole site, old cooks included. A hidden thermometer is still recorded.',
    look: 'Theme',
    look_help: 'The look of the whole site. Changes at once for every visitor.',
    theme_perus: 'Basic',
    theme_kawaii: 'Kawaii',
    m_sleep: 'Zzz… waiting for the next cook.',
    m_offline: 'Oops, I lost the grill.',
    m_alarm: 'Help, an alarm!',
    m_lid: 'The lid is open, heat gets out!',
    m_done: 'is at its target!\u00a0♡',
    m_soon: 'is almost at its target!',
    m_good: 'The grill is just right.',
    m_cold: 'The grill is below the target.',
    m_hot: 'Phew, the grill is above the target!',
    m_watch: 'I am keeping an eye on the grill.',
    oink: 'Oink!',
  },
}

export const quickMarks = () =>
  lang.code === 'en'
    ? ['Grill lit', 'Wood chips added', 'Charcoal added', 'Meat on the grill', 'Meat off the grill']
    : ['Grilli sytytetty', 'Savulastuja lisätty', 'Hiiliä lisätty', 'Kinkku laitettu grilliin', 'Kinkku otettu pois']

export const s = (k: keyof (typeof texts)['fi']) => texts[lang.code === 'en' ? 'en' : 'fi'][k]
