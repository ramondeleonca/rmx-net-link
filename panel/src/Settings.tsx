import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { prefs, setPrefs } from './prefs'
import { send, type Station } from './station'

const NUDGES = [[1, '1 ms'], [5, '5 ms'], [10, '10 ms']] as const
const TRAVELS = [[400, 'Fine'], [220, 'Normal'], [130, 'Fast']] as const
const SNAPS = [[true, 'On'], [false, 'Off']] as const

/** Set by station/src/window.rs in the Station's own window. */
const IN_APP = 'inStation' in window
/** The bar and the gap above it, in the units of Body.tsx. */
const BAR = 58
/** Longer than macOS takes to resize the window. */
const RESIZING = 500

/** Opens and closes the bar without moving the unit. If the Station's window has no room for the
 * bar, it grows. */
export function useSettingsBar() {
  const panel = useRef<HTMLElement>(null)
  const [open, setOpen] = useState(false)
  /** How many pixels the window has grown for the bar. */
  const grown = useRef(0)
  const resizing = useRef(false)

  // In the Station's window the unit fills what the window would be without the bar. Whole pixels,
  // counted from there, stay the same to the last digit, or fine details would shift.
  const fit = () => {
    if (resizing.current) return
    const height = innerHeight - grown.current
    const u = Math.min((innerWidth - 8) / 1000, (height - 6) / 440)
    panel.current!.style.setProperty('--u', `${u}px`)
    panel.current!.style.setProperty('--top', `${Math.round((height - 440 * u) / 2)}px`)
    document.body.style.backgroundSize = `100% ${height}px`
  }
  useLayoutEffect(() => {
    if (!IN_APP) return
    fit()
    addEventListener('resize', fit)
    return () => removeEventListener('resize', fit)
  }, [])

  const toggle = (next: boolean) => {
    if (resizing.current) return
    setOpen(next)
    const { bottom, width } = panel.current!.querySelector('.unit')!.getBoundingClientRect()
    const bar = (BAR * width) / 1000
    if (!IN_APP || (next ? bottom + bar <= innerHeight : !grown.current)) return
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
        <Choice name="Knob snap" options={SNAPS} value={prefs.snap} onChange={snap => change({ snap })} />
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
        <button key={label} aria-pressed={option === value} onClick={() => onChange(option)}>{label}</button>
      ))}
    </div>
  )
}

export function Advanced({ cards, insert, onClose }: Pick<Station, 'cards' | 'insert'> & { onClose: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    dialog.current?.showModal()
    // Cards come and go, so ask again.
    send({ type: 'cards' })
  }, [])
  const missing = cards && !cards.connected.includes(cards.card)
  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="advanced-title">
      <h2 id="advanced-title">Advanced settings</h2>
      <label htmlFor="card">Sound card</label>
      <select id="card" value={cards?.card ?? ''} disabled={!cards?.connected.length} onChange={event => send({ type: 'cards', card: event.target.value })}>
        {missing && <option value={cards.card}>{cards.card} (not connected)</option>}
        {cards?.connected.map(card => <option key={card}>{card}</option>)}
      </select>
      <p>Choose the one Rekordbox plays on. Changing it interrupts the effects for a moment.</p>
      <p role="status">{insert?.running ? 'Sound on' : insert?.waiting}</p>
      <button onClick={() => dialog.current?.close()}>Done</button>
    </dialog>
  )
}
