import { useRef, useState, type CSSProperties, type PointerEvent } from 'react'
import { softTick, tick } from './haptics'
import { prefs } from './prefs'

const SWEEP = 270
const DOUBLE_TAP = 350
/** After this many pixels a drag keeps its direction. A thumb moves in an arc, and its drift to the
 * side must not count. */
const DECIDED = 8
/** A turning knob ticks softly this often: every 5%, or every step if those are bigger. */
const NOTCH = 0.05
/** Half the way the finger moves while the knob stays in its center, as a part of the full range. */
const DETENT = 0.05
/** Closer to the center than this, the knob jumps into it. */
const PULL = 0.025

/** The finger's way from the center to the knob's, both from -0.5 to 0.5. No value gets lost. */
function snap(way: number) {
  if (!prefs.snap) return way
  const turned = Math.sign(way) * Math.max(0, Math.abs(way) - DETENT) * (0.5 / (0.5 - DETENT))
  return Math.abs(turned) < PULL ? 0 : Math.max(-0.5, Math.min(0.5, turned))
}
const unsnap = (turned: number) => !prefs.snap ? turned : turned && turned * ((0.5 - DETENT) / 0.5) + Math.sign(turned) * DETENT

type Props = {
  name: string
  value: number
  min: number
  max: number
  step: number
  format: (value: number) => string
  onChange: (value: number) => void
  style: CSSProperties
  /** Rests at its left end, for a knob that says how much. */
  fromLeft?: boolean
  /** Only the dial, for a knob whose name is printed on the unit. */
  bare?: boolean
}

/** Drag up or right for more, down or left for less, from anywhere on it, relative to the current value. It snaps into its center,
 * and a double tap returns it to where it rests. */
export function Knob({ name, value, min, max, step, format, onChange, style, bare, fromLeft }: Props) {
  const drag = useRef<{ id: number; x: number; y: number; along?: 'x' | 'y'; from: number; value: number; turned: boolean } | null>(null)
  const lastTap = useRef(-DOUBLE_TAP)
  const [held, setHeld] = useState<number | null>(null)
  const shown = held ?? value
  const center = (min + max) / 2
  const rest = fromLeft ? min : center
  const turn = (value: number) => (value - center) / (max - min)

  const change = (next: number) => {
    const rounded = Math.min(max, Math.max(min, center + Math.round((next - center) / step) * step))
    if (drag.current) {
      const before = drag.current.value
      if (rounded === before) return
      drag.current.value = rounded
      drag.current.turned = true
      setHeld(rounded)
      const notch = (value: number) => Math.round(value / Math.max(NOTCH, step))
      if (rounded === rest) tick()
      else if (notch(rounded) !== notch(before)) softTick()
    }
    onChange(rounded)
  }
  const down = (event: PointerEvent) => {
    if (drag.current) return
    event.currentTarget.setPointerCapture(event.pointerId)
    const again = event.timeStamp - lastTap.current < DOUBLE_TAP
    lastTap.current = event.timeStamp
    drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY, from: fromLeft ? turn(again ? rest : value) : again ? 0 : unsnap(turn(value)), value, turned: false }
    setHeld(value)
    if (again) change(rest)
  }
  const move = (event: PointerEvent) => {
    if (drag.current?.id !== event.pointerId) return
    const right = event.clientX - drag.current.x
    const up = drag.current.y - event.clientY
    const along = drag.current.along ?? (Math.abs(right) > Math.abs(up) ? 'x' : 'y')
    if (Math.hypot(right, up) > DECIDED) drag.current.along = along
    const way = (along === 'x' ? right : up) / prefs.travel
    // A resting finger trembles, and must not undo a double tap or push a value.
    const to = drag.current.from + way
    if (way) change(center + (fromLeft ? to : snap(to)) * (max - min))
  }
  const up = (event: PointerEvent) => {
    if (drag.current?.id !== event.pointerId) return
    // Two turns in a row are not a double tap.
    if (drag.current.turned) lastTap.current = -DOUBLE_TAP
    drag.current = null
    setHeld(null)
  }

  return (
    <div
      className={`knob${bare ? ' bare' : ''}${held === null ? '' : ' held'}`}
      style={style}
      role="slider"
      tabIndex={0}
      aria-label={name}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={shown}
      aria-valuetext={format(shown)}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
      onKeyDown={event => {
        const steps = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1, PageUp: 10, PageDown: -10 }[event.key]
        if (!steps) return
        event.preventDefault()
        change(value + steps * step)
      }}
    >
      {!bare && <span className="label">{name}</span>}
      <span className="dial"><i style={{ rotate: `${turn(shown) * SWEEP}deg` }} /></span>
      {(!bare || held !== null) && <span className="value">{format(shown)}</span>}
    </div>
  )
}
