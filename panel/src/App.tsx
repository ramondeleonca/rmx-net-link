import { useEffect, useRef, useState, type ComponentProps, type CSSProperties, type MouseEvent, type PointerEvent } from 'react'
import { Body, SLICE, WHEEL } from './Body'
import { tick } from './haptics'
import { Knob } from './Knob'
import { prefs } from './prefs'
import { Advanced, SettingsBar, Tick, useSettingsBar } from './Settings'
import { gridBeat, meters, send, set, showSecret, useStation, type Controls, type Station } from './station'

const ZONES = ['1/8', '1/4', '1/2', '1/1', '2/1']
const HIT_KEYS = ['q', 'w', 'e', 'r']
/** A held Nudge button repeats, after a pause that keeps a tap a single step. */
const REPEAT_AFTER = 400
const REPEAT_EVERY = 90
const FARTHEST_NUDGE = 100
/** iPhones let no page go full screen, except one opened from the Home Screen. Only Apple has `standalone`. */
const NEEDS_HOME_SCREEN = !document.fullscreenEnabled && (navigator as { standalone?: boolean }).standalone === false
/** The loudness that lights each step of a meter, in dB below full scale. */
const METER_STEPS = [-30, -24, -18, -15, -12, -9, -6, -3, -1, 0]

const EFFECTS = [['Isolator', 182], ['Cut /Add', 231], ['Trans /Roll', 343], ['Gate /Drive', 392]] as const
const BANDS = [['low', 'Low', 150], ['mid', 'Mid', 310], ['high', 'High', 468]] as const
/** Trans and Roll lengths, as in station/src/isolate.rs. */
const CYCLES = ['1/1', '1/2', '1/4', '1/8']

/** The Scene effects in the Station's order: build-ups, then break-downs. Then what their two knobs do. */
const SCENES = [
  ['BPF echo', 'Echo', 'Pulse'], ['Echo', 'Echo', 'Filter'], ['Noise', 'Volume', 'Pulse'], ['Spiral up', 'Echo', 'Pitch up'], ['Reverb up', 'Length', 'Low cut'],
  ['HPF echo', 'Echo', 'Pulse'], ['LPF echo', 'Echo', 'Pulse'], ['Crush echo', 'Echo', 'Pulse'], ['Spiral down', 'Echo', 'Pitch down'], ['Reverb down', 'Length', 'High cut'],
] as const
const RELEASES = ['Brake', 'Echo', 'Spin']
/** How far the lever travels, and the first part that does nothing, in the units of Body.tsx. */
const TRAVEL = 34
const SLACK = 4
const ECHOES = ['1/8', '1/4', '1/2', '3/4', '1/1']

const hertz = (from: number, to: number, value: number) => {
  const frequency = from * (to / from) ** ((value + 1) / 2)
  return frequency < 1000 ? `${Math.round(frequency)} Hz` : `${(frequency / 1000).toFixed(1)} kHz`
}

/** What a Scene knob does at this value, as in station/src/scene.rs. */
function describeSub(job: string | undefined, value: number) {
  const percent = `${Math.round(Math.abs(value) * 100)}%`
  const semitones = Math.round(7 + value * (value < 0 ? 6 : 5))
  switch (job) {
    case 'Echo': return ECHOES[Math.min(4, Math.floor(((value + 1) / 2) * 5))]
    case 'Pulse': return value ? `${value < 0 ? 'Slow' : 'Fast'} ${percent}` : 'Off'
    case 'Filter': return value ? `${value < 0 ? 'LPF' : 'HPF'} ${percent}` : 'Off'
    case 'Volume': return `${Math.round((value + 1) * 100)}%`
    case 'Pitch up': return `+${semitones}`
    case 'Pitch down': return `−${semitones}`
    case 'Length': return `${(12 ** ((value + 1) / 2)).toFixed(1)} s`
    case 'Low cut': return hertz(20, 5000, value)
    case 'High cut': return hertz(20_000, 200, value)
    default: return `${value < 0 ? '−' : value > 0 ? '+' : ''}${percent}`
  }
}

/** A button's piece of the wheel, cut out of a square around the whole wheel. */
const piece = (angle: number) => {
  const corner = (radius: number, degrees: number) => {
    const turned = ((degrees - 90) * Math.PI) / 180
    return `${50 + radius * Math.cos(turned)}% ${50 + radius * Math.sin(turned)}%`
  }
  const steps = [-13, -6.5, 0, 6.5, 13].map(step => angle + step)
  return `polygon(${[...steps.map(step => corner(50, step)), ...steps.reverse().map(step => corner(30, step))].join()})`
}

/** What an Isolate knob does at this value. */
function describe(effect: number | null, value: number) {
  const amount = Math.abs(value)
  const percent = `${Math.round(amount * 100)}%`
  const side = (left: string, right: string) => (value < 0 ? left : right)
  if (value === 0) return '0'
  switch (effect) {
    case 0: return value <= -1 ? 'Off' : `${side('−', '+')}${Math.abs(20 * Math.log10(value < 0 ? (1 + value) ** 2 : 1 + value)).toFixed(1)} dB`
    case 1: return `${side('Cut', 'Add')} ${percent}`
    case 2: return `${side('Trans', 'Roll')} ${CYCLES[Math.min(3, Math.floor(amount * 4))]}`
    case 3: return `${side('Gate', 'Drive')} ${percent}`
    default: return `${side('−', '+')}${percent}`
  }
}

/** A place on the unit, in the units of Body.tsx. */
const at = (x: number, y: number, width: number, height: number) =>
  Object.fromEntries(Object.entries({ left: x, top: y, width, height }).map(([side, n]) => [side, `calc(${n} * var(--u))`]))

const hit = (button: number) => send({ type: 'hit', button })
const pad = (zone: number | null) => send({ type: 'pad', zone })

/** A button that also changes what the four sound buttons do while it is held, as on the hardware. */
type Held = { name: 'delete' | 'mute'; used: boolean } | null

/** Acts on touch, because browsers send no click for a second finger while the first one plays. */
function Press({ act, children, ...rest }: { act: () => void } & Omit<ComponentProps<'button'>, 'onClick' | 'onPointerDown' | 'onKeyDown'>) {
  return (
    <button {...rest} onPointerDown={act}
      onClick={event => event.detail === 0 && act()} // from a keyboard or a screen reader
      onKeyDown={event => event.repeat && event.preventDefault()}>{children}<Tick /></button>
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
  const { link, insert, pairing } = station
  const [pairingOpen, setPairingOpen] = useState(false)
  const [homeScreenOpen, setHomeScreenOpen] = useState(false)
  const settings = useSettingsBar()
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [choosingBank, setChoosingBank] = useState(false)
  // While Overdub runs, Overdub and Hold act on lifting, unless a sound button was pressed meanwhile.
  const held = useRef<Held>(null)
  const holding = (name: 'delete' | 'mute', act: () => void, lift = act) => ({
    onPointerDown: (event: PointerEvent) => {
      if (!controls.overdub) return act()
      event.currentTarget.setPointerCapture(event.pointerId)
      held.current = { name, used: false }
    },
    onPointerUp: () => {
      if (held.current?.name !== name) return
      if (!held.current.used) lift()
      held.current = null
    },
    onPointerCancel: () => { held.current = null },
    onClick: (event: MouseEvent) => event.detail === 0 && act(),
  })
  const press = (button: number) => {
    if (!held.current) return hit(button)
    held.current.used = true
    send({ type: held.current.name, button })
  }
  useKeyboard(press)
  const chooseBank = (bank: number) => (set({ bank }), setChoosingBank(false))
  const { nudge } = controls
  return (
    <main className="panel" ref={settings.panel}>
      <div className="unit">
        <Body bank={controls.bank} />

        <Meters />
        <p role="status" className={insert?.running ? 'sound' : 'sound waiting'} style={at(42, 84, 172, 30)}>
          {insert?.running ? 'Sound on' : insert?.waiting}
        </p>
        {pairing
          ? <button className="small" style={at(222, 84, 80, 26)} onClick={() => setPairingOpen(true)}>Pair a phone</button>
          : (document.fullscreenEnabled || NEEDS_HOME_SCREEN) && <button className="small" style={at(222, 84, 80, 26)} onClick={NEEDS_HOME_SCREEN ? () => setHomeScreenOpen(true) : fullScreen}>Full screen</button>}

        <Press className="led red" style={at(336, 24, 78, 30)} aria-pressed={controls.quantize} act={() => set({ quantize: !controls.quantize })}>Quantize</Press>
        <Nudge nudge={nudge} way={-1} style={at(336, 62, 37, 28)} />
        <Nudge nudge={nudge} way={1} style={at(377, 62, 37, 28)} />
        <Press className="plain" style={at(336, 93, 78, 18)} aria-label={`Nudge ${nudge} milliseconds. Reset`} act={() => set({ nudge: 0 })}>
          Nudge {nudge > 0 ? '+' : ''}{nudge} ms
        </Press>
        <Tempo tempo={controls.tapped?.tempo ?? link?.tempo} />
        <Beats />
        <Press className="key" style={at(426, 78, 104, 32)} aria-label="Set the first beat of the bar" aria-pressed={controls.aligned !== null} act={() => send({ type: 'bar' })}>Set beat 1</Press>
        <Press className="led red" style={at(538, 20, 62, 26)} aria-pressed={!controls.tapped} act={() => set({ tapped: null })}>
          Link{link && link.peers > 0 ? ` ${link.peers}` : ''}
        </Press>
        <Press className={`led red${controls.listen && (controls.heard === null || controls.tapped) ? ' unsure' : ''}`} style={at(538, 49, 62, 26)} aria-pressed={controls.listen}
          aria-description={controls.heard === null ? 'No beat heard yet' : 'Following the beat it hears'} act={() => set({ listen: !controls.listen })}>Listen</Press>
        <Press className="key round" style={at(551, 78, 36, 36)} aria-pressed={!!controls.tapped} act={() => send({ type: 'tap' })}>Tap</Press>
        <button className="key round gear" style={at(866, 36, 36, 36)} aria-label="Settings" aria-expanded={settings.open} aria-controls="settings"
          onClick={() => settings.toggle(!settings.open)}>
          <svg viewBox="-12 -12 24 24" aria-hidden="true"><circle r="5.600" strokeWidth="3.400" /><circle r="8.800" strokeWidth="3" strokeDasharray="3.456 3.456" /></svg><Tick />
        </button>
        <button className="slide" role="switch" aria-checked={controls.quantize_hits} aria-label="Hits wait for the grid" style={at(910, 22, 76, 64)}
          onClick={() => set({ quantize_hits: !controls.quantize_hits })}>
          <span>Hits</span><i /><span><b>Free</b><b>Grid</b></span><Tick />
        </button>

        <Press className="led amber" style={at(20, 125, 52, 27)} aria-label="Effects on the track" aria-pressed={controls.fx_input} act={() => set({ fx_input: !controls.fx_input })}>Input</Press>
        <Press className="led amber" style={at(20, 206, 52, 27)} aria-label="Effects on the X-PAD" aria-pressed={controls.fx_xpad} act={() => set({ fx_xpad: !controls.fx_xpad })}>X-PAD</Press>
        {EFFECTS.map(([name, x], effect) => (
          <Press key={name} className="led amber" style={at(x, 125, 46, 27)} aria-pressed={controls.isolate === effect}
            act={() => set({ isolate: controls.isolate === effect ? null : effect })}>{name}</Press>
        ))}
        {BANDS.map(([band, name, x]) => (
          <Knob key={band} bare name={name} value={controls[band]} min={-1} max={1} step={0.01} style={at(x - 37, 147, 74, 74)}
            format={value => describe(controls.isolate, value)} onChange={value => set({ [band]: value })} />
        ))}

        <Wheel controls={controls} />
        {(['sub1', 'sub2'] as const).map((sub, i) => {
          const job = SCENES[controls.scene ?? -1]?.[i + 1]
          return <Knob key={sub} name={job ?? `Sub ${i + 1}`} value={controls[sub]} min={-1} max={1} step={0.01} style={at(i ? 879 : 574, 327, 72, 100)}
            format={value => describeSub(job, value)} onChange={value => set({ [sub]: value })} />
        })}

        <Press className="key" style={at(40, 262, 46, 42)} aria-label="Choose a bank" aria-pressed={choosingBank} act={() => setChoosingBank(!choosingBank)}>{null}</Press>
        {choosingBank
          ? ['Drums', 'Bank 1', 'Bank 2', 'Bank 3', 'Bank 4'].map((name, bank) => (
            <Press key={name} className="led green choice" style={at(116 + 74 * bank, 262, 66, 42)} aria-pressed={controls.bank === bank} act={() => chooseBank(bank)}>{name}</Press>
          ))
          : <>
            <Press className="led green" style={at(116, 262, 66, 42)} aria-pressed={controls.rolled === null} act={() => set({ rolled: null })}>Roll</Press>
            {controls.names.map((name, button) => (
              <Press key={button} className={`led green hit ${controls.loop[button] ?? ''}`} style={at(190 + 74 * button, 262, 66, 42)} aria-pressed={controls.rolled === button}
                aria-description={controls.loop[button] ? `In the loop, ${controls.loop[button]}` : undefined} disabled={!name} act={() => press(button)}><span>{name || 'Empty'}</span></Press>
            ))}
          </>}
        <button className={`led green${controls.overdub && !controls.loop.some(Boolean) ? ' ready' : ''}`} style={at(506, 262, 50, 42)} aria-label="Overdub"
          aria-pressed={controls.overdub} {...holding('delete', () => set({ overdub: !controls.overdub }), () => set({ overdub: false }))}><Tick /></button>

        <Knob name="Level" value={controls.level} min={0} max={1} step={0.01} style={at(30, 312, 64, 106)}
          format={value => `${Math.round(value * 100)}%`} onChange={level => set({ level })} />
        <Knob name="Pitch" value={controls.pitch} min={-12} max={12} step={1} style={at(118, 312, 64, 106)}
          format={value => `${value > 0 ? '+' : ''}${value}`} onChange={pitch => set({ pitch })} />
        <Strip zone={controls.zone} rolls={controls.rolled === null ? 'the track' : controls.names[controls.rolled]} />
        <button className="hold" style={at(503, 342, 56, 56)} aria-pressed={controls.hold} {...holding('mute', () => set({ hold: !controls.hold }))}>Hold<Tick /></button>

        {RELEASES.map((name, i) => (
          <Press key={name} className="kind" style={at(909 + 26 * i, 112, 26, 36)} aria-pressed={controls.release_fx === i} act={() => set({ release_fx: i })}>{name}</Press>
        ))}
        <Lever depth={controls.release} name={RELEASES[controls.release_fx]} />
      </div>
      <SettingsBar open={settings.open} onAdvanced={() => setAdvancedOpen(true)} onClose={() => settings.toggle(false)} />
      {controls.lost && (
        <div className="lost" role="alert">
          <span>A device disconnected while holding {controls.release ? 'the Release lever' : 'a roll'}. It is still on.</span>
          <Press act={() => send({ type: 'stop' })}>Stop it</Press>
          <Press act={() => send({ type: 'keep' })}>Keep it</Press>
        </div>
      )}
      <p className="sideways">Turn your phone sideways to play.</p>
      {advancedOpen && <Advanced programs={station.programs} cards={station.cards} insert={insert} onClose={() => setAdvancedOpen(false)} />}
      {homeScreenOpen && <HomeScreen onClose={() => setHomeScreenOpen(false)} />}
      {pairing && pairingOpen && <PairAPhone pairing={pairing} onClose={() => setPairingOpen(false)} />}
    </main>
  )
}

/** Moves the grid by one step, and goes on while it is held. */
function Nudge({ nudge, way, style }: { nudge: number; way: 1 | -1; style: CSSProperties }) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const stop = () => clearTimeout(timer.current)
  useEffect(() => stop, [])
  const step = (from: number) => {
    const next = Math.max(-FARTHEST_NUDGE, Math.min(FARTHEST_NUDGE, from + way * prefs.nudge))
    set({ nudge: next })
    return next
  }
  return (
    <button className="key" style={style} aria-label={way < 0 ? 'Nudge the grid earlier' : 'Nudge the grid later'}
      onPointerDown={event => {
        event.currentTarget.setPointerCapture(event.pointerId)
        stop()
        // Counts by itself, because the Station's answer may come later than the next step.
        let at = step(nudge)
        const again = () => { at = step(at); timer.current = setTimeout(again, REPEAT_EVERY) }
        timer.current = setTimeout(again, REPEAT_AFTER)
      }}
      onPointerUp={stop} onPointerCancel={stop} onLostPointerCapture={stop}
      onClick={event => event.detail === 0 && step(nudge)}>{way < 0 ? '−' : '+'}<Tick /></button>
  )
}

function Wheel({ controls }: { controls: Controls }) {
  const { scene, amount } = controls
  const color = scene === null ? '' : scene < 5 ? ' red' : ' blue'
  return (
    <>
      {SCENES.map(([name], i) => {
        const up = i < 5
        const turn = up ? (i - 2) * SLICE : (7 - i) * SLICE
        return (
          <Press key={name} className={up ? 'scene red' : 'scene blue'} aria-pressed={scene === i} act={() => set({ scene: scene === i ? null : i })}
            style={{ ...at(WHEEL.x - 156, WHEEL.y - 156, 312, 312), clipPath: piece(up ? turn : turn + 180) }}>
            <span style={{ transform: `translate(-50%, -50%) rotate(${turn}deg) translateY(calc(${up ? -125 : 125} * var(--u)))` }}>
              {name.split(' ').map(word => <b key={word}>{word}</b>)}
            </span>
          </Press>
        )
      })}
      <div className={`glow${color}`} style={{ ...at(WHEEL.x - 62, WHEEL.y - 62, 124, 124), '--amount': amount } as CSSProperties} aria-hidden="true" />
      <Knob bare fromLeft name="Scene amount" value={amount} min={0} max={1} step={0.01} style={at(WHEEL.x - 44, WHEEL.y - 44, 88, 88)}
        format={value => (value ? `${Math.round(value * 100)}%` : 'Off')} onChange={amount => set({ amount })} />
    </>
  )
}

/** Springs back when the finger lifts, and the Station then leaves nothing but the clean track. */
function Lever({ depth, name }: { depth: number; name: string }) {
  const from = useRef<{ id: number; y: number } | null>(null)
  const sent = useRef(0)
  const pull = (depth: number) => {
    if (depth === sent.current) return
    if (!sent.current) tick()
    send({ type: 'release', depth: (sent.current = depth) })
  }
  const letGo = () => {
    from.current = null
    // Also ends a pull that a lost device left behind.
    if (sent.current || depth) sent.current = 0, send({ type: 'release', depth: 0 })
  }
  // The lever can go away under a finger, for example when the connection drops.
  useEffect(() => () => pull(0), [])
  return (
    <div className="lever" style={{ ...at(916, 156, 66, 70), '--depth': depth } as CSSProperties} role="button" tabIndex={0} aria-pressed={depth > 0}
      aria-label={`Release, ${name}. Hold Space.`}
      onPointerDown={event => {
        if (from.current) return
        event.currentTarget.setPointerCapture(event.pointerId)
        from.current = { id: event.pointerId, y: event.clientY }
      }}
      onPointerMove={event => {
        if (from.current?.id !== event.pointerId) return
        const way = (event.clientY - from.current.y) / (event.currentTarget.clientHeight / 70) - SLACK
        // Once pulled, it stays pulled until the finger lifts.
        if (way > 0 || sent.current) pull(Math.round(Math.min(1, Math.max(0.01, way / TRAVEL)) * 100) / 100)
      }}
      onPointerUp={event => from.current?.id === event.pointerId && letGo()}
      onPointerCancel={event => from.current?.id === event.pointerId && letGo()}
      onKeyDown={event => event.key === ' ' && !event.repeat && pull(1)}
      onKeyUp={event => event.key === ' ' && letGo()}
      onBlur={() => sent.current && letGo()}>
      <u /><span><i /></span>
    </div>
  )
}

function Strip({ zone, rolls }: { zone: number | null; rolls: string }) {
  // The newest finger decides. When it lifts, the one before it takes over again.
  const fingers = useRef<{ id: number; zone: number }[]>([])
  const sent = useRef<number | null>(null)
  const follow = () => {
    const zone = fingers.current.at(-1)?.zone ?? null
    if (zone === sent.current) return
    if (zone !== null) tick()
    pad((sent.current = zone))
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
    <div className="strip" style={at(206, 326, 272, 88)} role="group" aria-label={`X-PAD, rolls ${rolls}. Keys 1 to 5.`}
      onPointerDown={touch} onPointerMove={touch} onPointerUp={lift} onPointerCancel={lift}>
      {ZONES.map((name, i) => <span key={name} className={i === zone ? 'zone on' : 'zone'}><b>{name}</b><Tick /></span>)}
    </div>
  )
}

async function fullScreen() {
  if (document.fullscreenElement) return document.exitFullscreen()
  await document.documentElement.requestFullscreen()
  // Not every browser can lock, and the panel works without it.
  await (screen.orientation as { lock?: (to: string) => Promise<void> }).lock?.('landscape').catch(() => {})
}

/** Runs on every frame, outside React, for lights that follow the music. */
function useFrames(draw: (lights: HTMLElement) => void) {
  const lights = useRef<HTMLDivElement>(null)
  useEffect(() => {
    let frame = 0
    const next = () => {
      if (lights.current) draw(lights.current)
      frame = requestAnimationFrame(next)
    }
    next()
    return () => cancelAnimationFrame(frame)
  }, [])
  return lights
}
const light = (row: Element, lit: (i: number) => boolean) => [...row.children].forEach((led, i) => led.classList.toggle('on', lit(i)))

function Beats() {
  const lights = useFrames(row => {
    const beat = gridBeat()
    const now = beat === null ? -1 : ((Math.floor(beat) % 4) + 4) % 4
    light(row, i => i === now)
  })
  return <div className="beats" style={at(426, 62, 104, 10)} ref={lights} aria-hidden="true"><i /><i /><i /><i /></div>
}

function Meters() {
  const shown = useRef([0, 0])
  const lights = useFrames(({ children: [input, output] }) => {
    // A peak falls back slowly, so the eye can catch it.
    shown.current = [meters.input, meters.output].map((peak, i) => Math.max(peak, shown.current[i] * 0.94))
    ;[input, output].forEach((row, r) => light(row.lastElementChild!, i => 20 * Math.log10(shown.current[r]) >= METER_STEPS[i] - 0.01))
  })
  const leds = METER_STEPS.map(step => <i key={step} />)
  return (
    <div className="meters" style={at(42, 26, 262, 52)} ref={lights} aria-hidden="true">
      <div><b>Input</b><span>{leds}</span></div>
      <div><b>Output</b><span>{leds}</span></div>
      <div className="scale"><b>dB</b><span>{METER_STEPS.map(step => <u key={step}>{step || 'over'}</u>)}</span></div>
    </div>
  )
}

/** Which of a digit's seven bars are lit: top, two right, bottom, two left, middle. */
const DIGITS: Record<string, string> = { 0: '1111110', 1: '0110000', 2: '1101101', 3: '1111001', 4: '0110011', 5: '1011011', 6: '1011111', 7: '1110000', 8: '1111111', 9: '1111011' }
const BARS = ['M3 1H13L11 4H5Z', 'M14 2V13L12.500 14.500L11 12V5Z', 'M14 16V27L11 24V17L12.500 15Z', 'M3 28H13L11 25H5Z', 'M2 16V27L5 24V17L3.500 15Z', 'M2 2V13L3.500 14.500L5 12V5Z', 'M4 14.500L5.500 13H10.500L12 14.500L10.500 16H5.500Z']

function Tempo({ tempo }: { tempo?: number }) {
  const digits = tempo?.toFixed(1).replace('.', '').padStart(4) ?? '    '
  return (
    <div className="tempo" style={at(426, 20, 104, 36)} role="img" aria-label={`Tempo ${tempo?.toFixed(1) ?? 'unknown'}`}>
      <svg viewBox="0 0 74 29">
        {[...digits].map((digit, d) => (
          <g key={d} transform={`translate(${d * 18 + (d === 3 ? 3 : 1.500)} 0) skewX(-5)`}>
            {BARS.map((bar, i) => <path key={bar} d={bar} className={DIGITS[digit]?.[i] === '1' ? 'on' : ''} />)}
          </g>
        ))}
        <circle cx="53" cy="27.200" r="1.700" className={tempo ? 'on' : ''} />
      </svg>
      <span>BPM</span>
    </div>
  )
}

/** Q W E R play the buttons and 1 to 5 the X-PAD, for playing on the computer. */
function useKeyboard(press: (button: number) => void) {
  useEffect(() => {
    let held: string | null = null
    const down = (event: KeyboardEvent) => {
      if (event.repeat || event.metaKey || event.ctrlKey || event.altKey || event.target instanceof HTMLSelectElement) return
      const button = HIT_KEYS.indexOf(event.key)
      if (button >= 0) press(button)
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

function HomeScreen({ onClose }: { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    showSecret(true)
    return () => showSecret(false)
  }, [])
  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="home-title">
      <h2 id="home-title">Full screen on an iPhone</h2>
      <p>An iPhone shows a page full screen only from the Home Screen. Do this once, and keep this message open meanwhile:</p>
      <ol>
        <li>In Safari, tap <b>Share</b>. It may be behind the <b>⋯</b> button.</li>
        <li>Choose <b>Add to Home Screen</b>, then <b>Add</b>.</li>
        <li>Open rmx-net-link from the Home Screen. It is already paired.</li>
      </ol>
      <button autoFocus onClick={() => dialog.current?.close()}>Done</button>
    </dialog>
  )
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
