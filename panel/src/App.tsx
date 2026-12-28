import { useEffect, useRef, useState, type ComponentProps, type PointerEvent, type ReactNode } from 'react'
import { Knob } from './Knob'
import { gridBeat, send, set, useStation, type Controls, type Station } from './station'

const ZONES = ['1/8', '1/4', '1/2', '1/1', '2/1']
const HIT_KEYS = ['q', 'w', 'e', 'r']
const NUDGE_STEP = 5

const hit = (button: number) => send({ type: 'hit', button })
const pad = (zone: number | null) => send({ type: 'pad', zone })

/** Acts on touch, because browsers send no click for a second finger while the first one plays. */
function Press({ act, ...rest }: { act: () => void } & Omit<ComponentProps<'button'>, 'onClick' | 'onPointerDown' | 'onKeyDown'>) {
  return (
    <button {...rest} onPointerDown={act}
      onClick={event => event.detail === 0 && act()} // from a keyboard or a screen reader
      onKeyDown={event => event.repeat && event.preventDefault()} />
  )
}

export function App() {
  const station = useStation()
  const { connection, controls } = station
  if (connection === 'unpaired') return <PairThisDevice wrong={station.wrongPin} />
  if (!controls) return <main className="notice"><p role="status">Looking for the Station…</p></main>
  return <Panel station={station} controls={controls} />
}

function Panel({ station, controls }: { station: Station; controls: Controls }) {
  const [busy, setBusy] = useState(false)
  useKeyboard()
  return (
    <main className={busy ? 'panel busy' : 'panel'}>
      <Status station={station} controls={controls} />
      {controls.lost && (
        <div className="lost" role="alert">
          <span>A device disconnected during a roll. It is still playing.</span>
          <Press act={() => send({ type: 'stop' })}>Stop the roll</Press>
          <Press act={() => send({ type: 'keep' })}>Keep it</Press>
        </div>
      )}
      <Later name="Scene FX" className="scene" />
      <Later name="Isolate FX" className="isolate" />
      <section className="xpad" aria-label="X-PAD">
        <div className="buttons">
          <div className="hits">
            {controls.names.map((name, button) => (
              <Press key={button} className="hit" aria-pressed={controls.rolled === button} disabled={!name} act={() => hit(button)}>
                {name || 'Empty'}
              </Press>
            ))}
            <Press className="hit track" aria-pressed={controls.rolled === null} act={() => set({ rolled: null })}>Track</Press>
          </div>
          <div className="switches">
            <label className="bank">
              <span>Bank</span>
              <select value={controls.bank} onChange={event => set({ bank: +event.target.value })}>
                <option value={0}>Drums</option>
                {[1, 2, 3, 4].map(bank => <option key={bank} value={bank}>{bank}</option>)}
              </select>
            </label>
            <Switch on={controls.hold} onChange={hold => set({ hold })}>Hold</Switch>
            <Switch on={controls.quantize} onChange={quantize => set({ quantize })}>Quantize</Switch>
            <Switch on={controls.quantize_hits} onChange={quantize_hits => set({ quantize_hits })}>Quantize hits</Switch>
          </div>
        </div>
        <div className="knobs">
          <Knob name="Level" value={controls.level} min={0} max={1} step={0.01} rest={0.8} onHold={setBusy}
            format={value => `${Math.round(value * 100)}%`} onChange={level => set({ level })} />
          <Knob name="Pitch" value={controls.pitch} min={-12} max={12} step={1} rest={0} onHold={setBusy}
            format={value => `${value > 0 ? '+' : ''}${value}`} onChange={pitch => set({ pitch })} />
        </div>
        <Strip zone={controls.zone} rolls={controls.rolled === null ? 'track' : controls.names[controls.rolled]} />
      </section>
      <Later name="Release FX" className="release" />
      <p className="sideways">Turn your phone sideways to play.</p>
    </main>
  )
}

const Switch = ({ on, onChange, children }: { on: boolean; onChange: (on: boolean) => void; children: ReactNode }) => (
  <Press className="switch" aria-pressed={on} act={() => onChange(!on)}>{children}</Press>
)

/** Holds the place of a section that is not built yet. */
const Later = ({ name, className }: { name: string; className: string }) => (
  <section className={`later ${className}`} aria-label={`${name}, not built yet`}><h2>{name}</h2></section>
)

function Strip({ zone, rolls }: { zone: number | null; rolls: string }) {
  // The newest finger decides. When it lifts, the one before it takes over again.
  const fingers = useRef<{ id: number; zone: number }[]>([])
  const sent = useRef<number | null>(null)
  const follow = () => {
    const zone = fingers.current.at(-1)?.zone ?? null
    if (zone !== sent.current) pad((sent.current = zone))
  }
  const touch = (event: PointerEvent) => {
    if (event.type === 'pointerdown') {
      event.currentTarget.setPointerCapture(event.pointerId)
      fingers.current.push({ id: event.pointerId, zone: 0 })
    }
    const finger = fingers.current.find(finger => finger.id === event.pointerId)
    if (!finger) return
    const { left, width } = event.currentTarget.getBoundingClientRect()
    finger.zone = Math.min(ZONES.length - 1, Math.max(0, Math.floor(((event.clientX - left) / width) * ZONES.length)))
    follow()
  }
  const lift = (event: PointerEvent) => {
    fingers.current = fingers.current.filter(finger => finger.id !== event.pointerId)
    follow()
  }
  // The strip can go away under a finger, for example when the connection drops.
  useEffect(() => () => { if (sent.current !== null) pad(null) }, [])
  return (
    <div className="strip" role="group" aria-label={`X-PAD, rolls ${rolls}. Keys 1 to 5.`}
      onPointerDown={touch} onPointerMove={touch} onPointerUp={lift} onPointerCancel={lift}>
      {ZONES.map((name, i) => <span key={name} className={i === zone ? 'zone on' : 'zone'}>{name}</span>)}
    </div>
  )
}

function Status({ station, controls }: { station: Station; controls: Controls }) {
  const { link, insert, pairing } = station
  const [pairingOpen, setPairingOpen] = useState(false)
  const tempo = controls.tapped?.tempo ?? link?.tempo
  return (
    <header>
      <Beats />
      <output className="tempo" aria-label="Tempo">{tempo?.toFixed(1) ?? '--'}</output>
      <Press act={() => send({ type: 'tap' })}>Tap</Press>
      <Press aria-pressed={!controls.tapped} act={() => set({ tapped: null })}>
        Link{link && link.peers > 0 ? ` ${link.peers}` : ''}
      </Press>
      <div className="nudge" role="group" aria-label="Nudge the grid">
        <Press aria-label="Earlier" act={() => set({ nudge: controls.nudge - NUDGE_STEP })}>−</Press>
        <Press aria-label="Reset nudge" act={() => set({ nudge: 0 })}>{controls.nudge > 0 ? '+' : ''}{controls.nudge} ms</Press>
        <Press aria-label="Later" act={() => set({ nudge: controls.nudge + NUDGE_STEP })}>+</Press>
      </div>
      <p role="status" className={insert?.running ? 'sound' : 'sound waiting'}>{insert?.running ? 'Sound on' : insert?.waiting}</p>
      {pairing
        ? <button onClick={() => setPairingOpen(true)}>Pair a phone</button>
        : document.fullscreenEnabled && <button onClick={fullScreen}>Full screen</button>}
      {pairing && pairingOpen && <PairAPhone pairing={pairing} onClose={() => setPairingOpen(false)} />}
    </header>
  )
}

async function fullScreen() {
  if (document.fullscreenElement) return document.exitFullscreen()
  await document.documentElement.requestFullscreen()
  // Not every browser can lock, and the panel works without it.
  await (screen.orientation as { lock?: (to: string) => Promise<void> }).lock?.('landscape').catch(() => {})
}

/** Drawn outside React, because it follows the music. */
function Beats() {
  const lights = useRef<HTMLDivElement>(null)
  useEffect(() => {
    let frame = 0
    const draw = () => {
      const beat = gridBeat()
      const now = beat === null ? -1 : ((Math.floor(beat) % 4) + 4) % 4
      ;[...(lights.current?.children ?? [])].forEach((light, i) => light.classList.toggle('on', i === now))
      frame = requestAnimationFrame(draw)
    }
    draw()
    return () => cancelAnimationFrame(frame)
  }, [])
  return <div className="beats" ref={lights} aria-hidden="true"><i /><i /><i /><i /></div>
}

/** Q W E R play the buttons and 1 to 5 the X-PAD, for playing on the computer. */
function useKeyboard() {
  useEffect(() => {
    let held: string | null = null
    const down = (event: KeyboardEvent) => {
      if (event.repeat || event.metaKey || event.ctrlKey || event.altKey || event.target instanceof HTMLSelectElement) return
      const button = HIT_KEYS.indexOf(event.key)
      if (button >= 0) hit(button)
      const zone = '12345'.indexOf(event.key)
      if (zone >= 0) pad(zone), (held = event.key)
    }
    const lift = (key: string | null) => {
      if (held && (key === null || key === held)) pad(null), (held = null)
    }
    const up = (event: KeyboardEvent) => lift(event.key)
    const leave = () => lift(null)
    addEventListener('keydown', down)
    addEventListener('keyup', up)
    addEventListener('blur', leave)
    return () => {
      leave()
      removeEventListener('keydown', down)
      removeEventListener('keyup', up)
      removeEventListener('blur', leave)
    }
  }, [])
}

function PairAPhone({ pairing, onClose }: { pairing: NonNullable<Station['pairing']>; onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => dialog.current?.showModal(), [])
  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="pair-title">
      <h2 id="pair-title">Pair a phone or tablet</h2>
      {pairing.address && pairing.code ? (
        <>
          <img alt="Code to scan with the phone's camera" src={`data:image/svg+xml,${encodeURIComponent(pairing.code)}`} />
          <p>Scan this on the same Wi-Fi. No camera? Open <b>{pairing.address}</b> and type <b className="pin">{pairing.pin}</b>.</p>
        </>
      ) : <p>This computer is not on a network. Connect it to the phone's Wi-Fi, then reload this page.</p>}
      <button autoFocus onClick={() => dialog.current?.close()}>Done</button>
    </dialog>
  )
}

function PairThisDevice({ wrong }: { wrong: boolean }) {
  const [pin, setPin] = useState('')
  const [waiting, setWaiting] = useState(false)
  useEffect(() => { if (wrong) setPin('') }, [wrong])
  return (
    <main className="notice">
      <form onSubmit={event => {
        event.preventDefault()
        send({ type: 'pair', pin })
        setPin('')
        setWaiting(true)
        setTimeout(() => setWaiting(false), 1200)
      }}>
        <h1>Pair with the Station</h1>
        <label htmlFor="pin">On the computer, choose “Pair a phone”. Scan the code, or type the PIN here.</label>
        <input id="pin" inputMode="numeric" autoComplete="off" pattern="[0-9]{6}" maxLength={6} required value={pin}
          onChange={event => setPin(event.target.value)} />
        <button disabled={waiting}>{waiting ? 'Checking…' : 'Pair'}</button>
        <p role="alert">{wrong && !waiting && 'That PIN is wrong. It changes each time the Station starts.'}</p>
      </form>
    </main>
  )
}
