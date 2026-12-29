// A short tick under the finger.

import { prefs } from './prefs'

const TOUCH = navigator.maxTouchPoints > 0
/** Android. Firefox has no vibration there, or pretends to. */
const VIBRATES = TOUCH && 'vibrate' in navigator
/** iPhones let no page vibrate, but tick by themselves when a finger taps a real switch. */
export const SWITCH_TICKS = TOUCH && !VIBRATES && 'switch' in HTMLInputElement.prototype
export const HAS_HAPTICS = VIBRATES || SWITCH_TICKS

let last = 0

export function tick() {
  if (!VIBRATES || !prefs.haptics) return
  last = performance.now()
  navigator.vibrate(15)
}

/** For a value on the move. Browsers can't set the strength, but a shorter tick feels softer. */
export function softTick() {
  // Closer together they blur into a buzz, and each would cut off the one before.
  if (performance.now() - last < 35 || !VIBRATES || !prefs.haptics) return
  last = performance.now()
  navigator.vibrate(3)
}

document.addEventListener('pointerdown', event => {
  if ((event.target as Element).closest('button:not(:disabled)')) tick()
}, true)
