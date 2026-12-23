// Global live state: status stream, device config and daemon info.

import { get, setUnauthorizedHandler, type DeviceConfig, type Info, type Status } from './api'
import { decodeNoise } from './noise'

export interface LogLine {
  time: number
  msg: string
}

export interface PidInternals {
  b: number
  p: number
  i: number
  d: number
  t: number
}

export const live = $state({
  status: null as Status | null,
  config: {} as DeviceConfig,
  info: null as Info | null,
  streamOk: false,
  log: [] as LogLine[],
  pidint: null as PidInternals | null,
  /** Latest ADC samples of the input chosen in the diagnostics */
  noise: [] as number[],
  /** Incremented on each new status, used by charts to append points */
  tick: 0,
  loginOpen: false,
})

export const units = () => (live.config.u as string) || 'F'

let es: EventSource | null = null
let retry = 0

function connect() {
  es?.close()
  es = new EventSource('/api/v2/events')
  es.addEventListener('open', () => {
    live.streamOk = true
    retry = 0
  })
  es.addEventListener('error', () => {
    live.streamOk = false
    if (es?.readyState === EventSource.CLOSED) {
      es = null
      setTimeout(connect, Math.min(30000, 1000 * 2 ** retry++))
    }
  })
  es.addEventListener('hmstatus', (e) => {
    const s = JSON.parse((e as MessageEvent).data) as Status
    const prev = live.status
    live.status = s
    live.tick++
    // refresh config when names change or after (re)connect
    if (!prev || prev.temps.some((p, i) => p.n !== s.temps[i]?.n)) void refreshConfig()
  })
  es.addEventListener('alarm', () => {
    void refreshConfig()
  })
  es.addEventListener('log', (e) => {
    const { msg } = JSON.parse((e as MessageEvent).data)
    live.log = [...live.log.slice(-49), { time: Date.now() / 1000, msg }]
  })
  es.addEventListener('noisedump', (e) => {
    live.noise = decodeNoise(JSON.parse((e as MessageEvent).data))
  })
  es.addEventListener('pidint', (e) => {
    live.pidint = JSON.parse((e as MessageEvent).data)
  })
}

/** One key from every configuration message HeaterMeter sends. */
const CONFIG_KEYS = ['ucid', 'pidp', 'sceil', 'pn3', 'pt0', 'pt1', 'pt2', 'pt3', 'po3', 'ld', 'le2', 'palh3']

/**
 * True when the whole HeaterMeter configuration is known. Forms must not be
 * shown before that: missing values would be written back as zeros.
 */
export const configReady = () => CONFIG_KEYS.every((k) => k in live.config)

let configRetry: ReturnType<typeof setTimeout> | undefined

export async function refreshConfig() {
  clearTimeout(configRetry)
  try {
    live.config = await get<DeviceConfig>('/config')
    // still handshaking (e.g. after a reboot): look again soon
    if (!configReady()) configRetry = setTimeout(refreshConfig, 1000)
  } catch {
    /* ignore */
  }
}

export async function refreshInfo() {
  try {
    live.info = await get<Info>('/info')
  } catch {
    /* ignore */
  }
}

export function startLive() {
  setUnauthorizedHandler(() => {
    live.loginOpen = true
    void refreshInfo()
  })
  connect()
  void refreshConfig()
  void refreshInfo()
  setInterval(refreshInfo, 15000)
  // Re-sync config periodically (another client may change it)
  setInterval(refreshConfig, 30000)
}
