import { useRef, useState, type PointerEvent } from 'react'

const PIXELS_FOR_FULL_RANGE = 220
const SWEEP = 270

type Props = {
  name: string
  value: number
  min: number
  max: number
  step: number
  rest: number
  format: (value: number) => string
  onChange: (value: number) => void
  onHold: (held: boolean) => void
}

/** Drag up or down from anywhere on it, relative to the current value. Double tap returns it to rest. */
export function Knob({ name, value, min, max, step, rest, format, onChange, onHold }: Props) {
  const drag = useRef<{ y: number; from: number; value: number } | null>(null)
  const lastTap = useRef(0)
  const [held, setHeld] = useState<number | null>(null)
  const shown = held ?? value

  const change = (next: number) => {
    const snapped = Math.min(max, Math.max(min, Math.round(next / step) * step))
    if (drag.current) {
      if (snapped === drag.current.value) return
      drag.current.value = snapped
      setHeld(snapped)
    }
    onChange(snapped)
  }
  const down = (event: PointerEvent) => {
    if (drag.current) return
    event.currentTarget.setPointerCapture(event.pointerId)
    const again = event.timeStamp - lastTap.current < 300
    lastTap.current = event.timeStamp
    drag.current = { y: event.clientY, from: again ? rest : value, value }
    setHeld(value)
    onHold(true)
    if (again) change(rest)
  }
  const move = (event: PointerEvent) => {
    if (!drag.current) return
    change(drag.current.from + ((drag.current.y - event.clientY) / PIXELS_FOR_FULL_RANGE) * (max - min))
  }
  const up = () => {
    if (!drag.current) return
    drag.current = null
    setHeld(null)
    onHold(false)
  }

  return (
    <div
      className={held === null ? 'knob' : 'knob held'}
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
      <span className="face">
        <span className="dial" style={{ rotate: `${((shown - min) / (max - min) - 0.5) * SWEEP}deg` }} />
      </span>
      <span className="value">{format(shown)}</span>
      <span className="label">{name}</span>
    </div>
  )
}
