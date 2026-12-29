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
type Pairing = { address: string | null; pin: string; code: string | null }
export type Station = {
  connection: 'connecting' | 'unpaired' | 'open'
  wrongPin: boolean
  controls: Controls | null
  link: Link | null
  insert: Insert | null
  /** Only on the Station's own computer. */
  pairing: Pairing | null
}
type Message =
  | ({ type: 'controls' } & Controls)
  | ({ type: 'link' } & Link)
  | ({ type: 'insert' } & Insert)
  | ({ type: 'pairing' } & Pairing)
  | { type: 'meters'; input: number; output: number }
  | { type: 'unpaired'; wrong?: boolean }
  | { type: 'paired'; secret: string }
  | { type: 'pong'; id: number; time: number }
  | { type: 'error'; message: string }

const SECRET = 'rmx-net-link-secret'
const PING_EVERY = 1000
const SILENT_FOR = 4000

const nothing: Station = { connection: 'connecting', wrongPin: false, controls: null, link: null, insert: null, pairing: null }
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

/** The position on the Grid right now, in beats. */
export function gridBeat(): number | null {
  const { link, controls } = state
  if (!link || !controls || !clocks.length) return null
  const { offset } = clocks.reduce((a, b) => (a.trip < b.trip ? a : b))
  const now = micros() + offset - controls.nudge * 1000
  const { tempo, beat, time } = controls.tapped ? { ...controls.tapped, beat: 0 } : link
  return beat + ((now - time) * tempo) / 60e6
}

function connect() {
  const current = (socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/ws`))
  const pings = new Map<number, number>()
  let pingId = 0
  let heard = performance.now()
  const timer = setInterval(() => {
    // Wi-Fi can vanish without closing the connection.
    if (performance.now() - heard > SILENT_FOR) return current.close(), lost()
    if (state.connection !== 'open') return void (heard = performance.now())
    pings.set(++pingId, micros())
    send({ type: 'ping', id: pingId })
  }, PING_EVERY)
  const lost = () => {
    if (socket !== current) return
    socket = undefined
    clearInterval(timer)
    clocks = []
    meters = { input: 0, output: 0 }
    update(nothing)
    setTimeout(connect, 1000)
  }
  current.onclose = lost
  current.onmessage = ({ data }) => {
    heard = performance.now()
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
        clocks = [...clocks.slice(-9), { trip: now - sent, offset: message.time - (sent + now) / 2 }]
        return
      }
      case 'pairing':
        return update({ pairing: message })
      case 'meters':
        return void (meters = message)
      case 'link':
        return update({ connection: 'open', link: message })
      case 'insert':
        return update({ insert: message })
      case 'controls':
        return update({ connection: 'open', controls: message })
      case 'error':
        console.warn(message.message)
    }
  }
}

/** Takes the secret out of the scanned address, so it does not stay visible, and connects. */
export function start() {
  if (location.hash.length > 1) {
    localStorage.setItem(SECRET, location.hash.slice(1))
    history.replaceState(null, '', location.pathname)
  }
  connect()
}
