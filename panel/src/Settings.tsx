import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { HAS_HAPTICS, SWITCH_TICKS } from './haptics'
import { prefs, setPrefs } from './prefs'
import { send, type Station } from './station'

const NUDGES = [[1, '1 ms'], [5, '5 ms'], [10, '10 ms']] as const
const TRAVELS = [[400, 'Fine'], [220, 'Normal'], [130, 'Fast']] as const
const ON_OFF = [[true, 'On'], [false, 'Off']] as const

/** Set by station/src/window.rs in the Station's own window. */
const IN_APP = 'inStation' in window
/** The unit, and the bar with the gap above it, in the units of Body.tsx. */
const UNIT = 440
const BAR = 58
/** Longer than macOS takes to resize the window. */
const RESIZING = 500

/** Opens and closes the bar. If there is no room for it, the Station's window grows, and elsewhere
 * the unit moves up and shrinks as far as it must. */
export function useSettingsBar() {
  const panel = useRef<HTMLElement>(null)
  const [open, setOpen] = useState(false)
  /** How many pixels the window has grown for the bar. */
  const grown = useRef(0)
  const resizing = useRef(false)

  // In the Station's window the unit fills what the window would be without the bar. Whole pixels,
  // counted from there, stay the same to the last digit, or fine details would shift.
  const fit = () => {
    if (!IN_APP) return makeRoom()
    if (resizing.current) return
    const height = innerHeight - grown.current
    const u = Math.min((innerWidth - 8) / 1000, (height - 6) / UNIT)
    panel.current!.style.setProperty('--u', `${u}px`)
    panel.current!.style.setProperty('--top', `${Math.round((height - UNIT * u) / 2)}px`)
    document.body.style.backgroundSize = `100% ${height}px`
  }
  // Only a transform, so that nothing is laid out again and the move is smooth.
  const makeRoom = () => {
    const { offsetTop, offsetWidth } = panel.current!.querySelector<HTMLElement>('.unit')!
    const { clientHeight } = panel.current!
    const { paddingTop, paddingBottom } = getComputedStyle(panel.current!)
    const top = parseFloat(paddingTop) + 3
    const bottom = clientHeight - parseFloat(paddingBottom) - 3
    const whole = ((UNIT + BAR) * offsetWidth) / 1000
    const shrink = open && whole ? Math.min(1, (bottom - top) / whole) : 1
    const shift = open ? Math.min(0, bottom - whole * shrink - offsetTop) : 0
    panel.current!.style.setProperty('--shrink', `${shrink}`)
    panel.current!.style.setProperty('--shift', `${shift}px`)
  }
  useLayoutEffect(() => {
    fit()
    addEventListener('resize', fit)
    return () => removeEventListener('resize', fit)
  }, [open])

  const toggle = (next: boolean) => {
    if (resizing.current) return
    setOpen(next)
    if (!IN_APP) return
    const { bottom, width } = panel.current!.querySelector('.unit')!.getBoundingClientRect()
    const bar = (BAR * width) / 1000
    if (next ? bottom + bar <= innerHeight : !grown.current) return
    grown.current = next ? Math.round(bar) : 0
    resizing.current = true
    // Not a page: station/src/window.rs changes the window instead.
    location.href = `rmx-net-link:grow/${grown.current}`
    setTimeout(() => { resizing.current = false; fit() }, RESIZING)
  }
  return { panel, open, toggle }
}

/** The bar below the unit. It is always there, so that it can slide, but closed it takes no input. */
export function SettingsBar({ open, onAdvanced, onClose }: { open: boolean; onAdvanced: () => void; onClose: () => void }) {
  const [, redraw] = useState(0)
  const change = (to: Partial<typeof prefs>) => (setPrefs(to), redraw(n => n + 1))
  return (
    <div className="drawer" id="settings" inert={!open}>
      <section className="bar" aria-label="Settings">
        <Choice name="Nudge step" options={NUDGES} value={prefs.nudge} onChange={nudge => change({ nudge })} />
        <Choice name="Knob speed" options={TRAVELS} value={prefs.travel} onChange={travel => change({ travel })} />
        <Choice name="Knob snap" options={ON_OFF} value={prefs.snap} onChange={snap => change({ snap })} />
        {HAS_HAPTICS && <Choice name="Haptics" options={ON_OFF} value={prefs.haptics} onChange={haptics => change({ haptics })} />}
        <div>
          <button className="key" onClick={onAdvanced}>Advanced…</button>
          <button className="key close" aria-label="Close settings" onClick={onClose}>✕</button>
        </div>
      </section>
    </div>
  )
}

function Choice<T>({ name, options, value, onChange }: { name: string; options: readonly (readonly [T, string])[]; value: T; onChange: (value: T) => void }) {
  return (
    <div className="choices" role="group" aria-label={name}>
      <span>{name}</span>
      {options.map(([option, label]) => (
        <button key={label} aria-pressed={option === value} onClick={() => onChange(option)}>{label}<Tick /></button>
      ))}
    </div>
  )
}

function Source({ id, label, chosen, offered, missing, onChange }: { id: string; label: string; chosen?: string; offered?: string[]; missing: string; onChange: (name: string) => void }) {
  return (
    <>
      <label htmlFor={id}>{label}</label>
      <select id={id} value={chosen ?? ''} disabled={!offered?.length} onChange={event => onChange(event.target.value)}>
        {chosen && !offered?.includes(chosen) && <option value={chosen}>{chosen} ({missing})</option>}
        {offered?.map(name => <option key={name}>{name}</option>)}
      </select>
    </>
  )
}

export function Advanced({ programs, cards, insert, onClose }: Pick<Station, 'programs' | 'cards' | 'insert'> & { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    // Programs and cards come and go, so ask again.
    send({ type: 'programs' })
    send({ type: 'cards' })
  }, [])
  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="advanced-title">
      <h2 id="advanced-title">Advanced settings</h2>
      <Source id="program" label="Program" chosen={programs?.program} offered={programs?.connected} missing="not running" onChange={program => send({ type: 'programs', program })} />
      <Source id="card" label="Sound card" chosen={cards?.card} offered={cards?.connected} missing="not connected" onChange={card => send({ type: 'cards', card })} />
      <p>Choose the card that the program plays on. With None, only the Station's own sounds play, on any card you like. A program shows up once it has used audio. Changing either interrupts the effects for a moment.</p>
      <p role="status">{insert?.running ? 'Sound on' : insert?.waiting}</p>
      <button onClick={() => dialog.current?.close()}>Done</button>
    </dialog>
  )
}

/** Lies over a button, so that an iPhone ticks when it is tapped. The button acts as always. */
export function Tick() {
  if (!SWITCH_TICKS || !prefs.haptics) return null
  return <input className="tick" type="checkbox" {...{ switch: '' }} tabIndex={-1} aria-hidden="true" />
}
