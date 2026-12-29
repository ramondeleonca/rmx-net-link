// How the controls feel. Each device keeps its own, because a finger on a phone is not a mouse.

export const prefs: { nudge: number; travel: number; snap: boolean; haptics: boolean } = {
  /** Milliseconds for each step. */
  nudge: 5,
  /** How many pixels a finger moves for a knob's full range. */
  travel: 220,
  snap: true,
  haptics: true,
  ...JSON.parse(localStorage.getItem('rmx-net-link-prefs') ?? '{}'),
}

export function setPrefs(change: Partial<typeof prefs>) {
  Object.assign(prefs, change)
  localStorage.setItem('rmx-net-link-prefs', JSON.stringify(prefs))
}
