// The connection to the Station. Messages are described in docs/PROTOCOL.md.
import { useSyncExternalStore } from 'react'

export type Controls = {
  level: number
  pitch: number
  quantize: boolean
  quantize_hits: boolean
  hold: boolean
  bank: number
  rolled: number | null
  zone: number | null
  nudge: number
  tapped: { tempo: number; time: number } | null
  aligned: number | null
  listen: boolean
  heard: number | null
  isolate: number | null
  low: number
  mid: number
  high: number
  scene: number | null
  amount: number
  sub1: number
  sub2: number
  release_fx: number
  release: number
  overdub: boolean
  fx_input: boolean
  fx_xpad: boolean
  lost: boolean
  names: string[]
  loop: ('playing' | 'muted' | null)[]
}
type Link = { tempo: number; beat: number; time: number; peers: number }
type Insert = { running: boolean; waiting: string | null }
/** The sound card the DJ software plays on, and those that are connected. */
type Cards = { card: string; connected: string[] }
/** The program whose sound the Station takes, and those that use audio. */
type Programs = { program: string; connected: string[] }
type Pairing = { address: string | null; pin: string; code: string | null }
export type Station = {
  connection: 'connecting' | 'unpaired' | 'open'
  wrongPin: boolean
  controls: Controls | null
  link: Link | null
  insert: Insert | null
  cards: Cards | null
  programs: Programs | null
  /** Only on the Station's own computer. */
  pairing: Pairing | null
}
type Message =
  | ({ type: 'controls' } & Controls)
  | ({ type: 'link' } & Link)
  | ({ type: 'insert' } & Insert)
  | ({ type: 'cards' } & Cards)
  | ({ type: 'programs' } & Programs)
  | ({ type: 'pairing' } & Pairing)
  | { type: 'meters'; input: number; output: number }
  | { type: 'page'; version: string }
  | { type: 'unpaired'; wrong?: boolean }
  | { type: 'paired'; secret: string }
  | { type: 'pong'; id: number; time: number }
  | { type: 'error'; message: string }

const SECRET = 'rmx-net-link-secret'
const PING_EVERY = 1000
const SILENT_FOR = 4000
/** What two good clocks may drift apart in ten seconds, in microseconds. */
const CLOCK_DRIFT = 2000

const nothing: Station = { connection: 'connecting', wrongPin: false, controls: null, link: null, insert: null, cards: null, programs: null, pairing: null }
let state = nothing
let socket: WebSocket | undefined
const listeners = new Set<() => void>()

function update(change: Partial<Station>) {
  state = { ...state, ...change }
  listeners.forEach(listener => listener())
}

export const useStation = () =>
  useSyncExternalStore(listener => (listeners.add(listener), () => listeners.delete(listener)), () => state)

export function send(message: { type: string; [field: string]: unknown }) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message))
}
export const set = (change: Partial<Controls>) => send({ type: 'set', ...change })

/** The Master's peaks before and after our sounds. Kept outside React, because they change all the time. */
export let meters = { input: 0, output: 0 }

const micros = () => performance.now() * 1000
let clocks: { trip: number; offset: number }[] = []
/** The page that the Station serves. It changes when the Station is updated. */
let version: string | undefined

/** The position on the Grid right now, in beats. */
export function gridBeat(): number | null {
  const { link, controls } = state
  if (!link || !controls || !clocks.length) return null
  const { offset } = clocks.reduce((a, b) => (a.trip < b.trip ? a : b))
  const now = micros() + offset - controls.nudge * 1000
  const { tempo, beat, time } = controls.tapped ? { ...controls.tapped, beat: 0 } : { ...link, beat: link.beat + (controls.aligned ?? 0) + (controls.heard ?? 0) }
  return beat + ((now - time) * tempo) / 60e6
}

function connect() {
  const current = (socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`))
  const pings = new Map<number, number>()
  let pingId = 0
  // Date, because the other clock can stop while a device sleeps.
  let heard = Date.now()
  let checked = heard
  let answered = false
  const ping = () => {
    pings.set(++pingId, micros())
    send({ type: 'ping', id: pingId })
  }
  const check = () => {
    const now = Date.now()
    const slept = now - checked > SILENT_FOR
    checked = now
    // Wi-Fi can vanish without closing the connection, and can swallow a new one. After a sleep,
    // nothing that was known before can be trusted.
    if ((slept && !document.hidden) || now - heard > SILENT_FOR) return current.close(), lost()
    // While someone types the PIN, nobody sends anything.
    if (answered && state.connection !== 'open') heard = now
  }
  const timer = setInterval(() => {
    check()
    if (socket === current && state.connection === 'open') ping()
  }, PING_EVERY)
  const lost = () => {
    if (socket !== current) return
    socket = undefined
    clearInterval(timer)
    document.removeEventListener('visibilitychange', check)
    clocks = []
    meters = { input: 0, output: 0 }
    update(nothing)
    setTimeout(connect, 1000)
  }
  document.addEventListener('visibilitychange', check)
  current.onclose = lost
  current.onmessage = ({ data }) => {
    heard = Date.now()
    answered = true
    const message: Message = JSON.parse(data)
    switch (message.type) {
      case 'unpaired': {
        const secret = localStorage.getItem(SECRET)
        // A wrong answer while a secret was stored means the Station has a new one.
        if (message.wrong && secret) localStorage.removeItem(SECRET)
        else if (secret) return send({ type: 'pair', secret })
        return update({ connection: 'unpaired', wrongPin: !!message.wrong && !secret })
      }
      case 'paired':
        return localStorage.setItem(SECRET, message.secret)
      case 'pong': {
        const now = micros()
        const sent = pings.get(message.id) ?? now
        pings.delete(message.id)
        const clock = { trip: now - sent, offset: message.time - (sent + now) / 2 }
        // Each is wrong by half its trip at most. If two differ by more, one of the clocks jumped.
        const agrees = clocks.every(old => Math.abs(old.offset - clock.offset) <= (old.trip + clock.trip) / 2 + CLOCK_DRIFT)
        clocks = agrees ? [...clocks.slice(-9), clock] : [clock]
        return
      }
      case 'page':
        // An updated Station may not understand the old page.
        if (version && version !== message.version) location.reload()
        version = message.version
        return
      case 'pairing':
        return update({ pairing: message })
      case 'meters':
        return void (meters = message)
      case 'link':
        return update({ connection: 'open', link: message })
      case 'insert':
        return update({ insert: message })
      case 'cards':
        return update({ cards: message })
      case 'programs':
        return update({ programs: message })
      case 'controls':
        // The beat lights need the Station's clock at once.
        if (!pingId) ping()
        return update({ connection: 'open', controls: message })
      case 'error':
        console.warn(message.message)
    }
  }
}

/** An icon on an iPhone's Home Screen opens the address of that moment, and shares no memory with
 * Safari. With the secret in the address, it opens paired. */
export function showSecret(shown: boolean) {
  const secret = localStorage.getItem(SECRET)
  history.replaceState(null, '', location.pathname + (shown && secret ? `#${secret}` : ''))
}

/** Takes the secret out of the scanned address, so it does not stay visible, and connects. */
export function start() {
  if (location.hash.length > 1) {
    localStorage.setItem(SECRET, location.hash.slice(1))
    history.replaceState(null, '', location.pathname)
  }
  connect()
}
