/** A controller moves the focus: d-pad or stick to the nearest control that way, A presses, B goes back. */
export function steer(): () => void {
  let raf = 0
  const held = new Map<string, number>()
  const press = (id: string, down: boolean, now: number) => {
    if (!down) { held.delete(id); return false }
    const at = held.get(id)
    if (at === undefined) { held.set(id, now + 380); return true }
    if (now > at && id.startsWith('go')) { held.set(id, now + 110); return true }
    return false
  }
  const move = (dx: number, dy: number) => {
    const from = document.activeElement as HTMLElement | null
    const top = document.querySelector('[aria-modal]') ?? document
    const all = [...top.querySelectorAll<HTMLElement>('button:not(:disabled), input, select, a[href], [tabindex="0"]')].filter((e) => e.offsetParent)
    if (!from || from === document.body || !all.includes(from)) { (document.querySelector('main button') as HTMLElement | null)?.focus(); return }
    const a = from.getBoundingClientRect()
    let best: HTMLElement | null = null
    let least = Infinity
    for (const e of all) {
      if (e === from) continue
      const b = e.getBoundingClientRect()
      const x = b.left + b.width / 2 - (a.left + a.width / 2)
      const y = b.top + b.height / 2 - (a.top + a.height / 2)
      const along = x * dx + y * dy
      if (along < 6) continue
      const d = along + Math.abs(x * dy + y * dx) * 2.6
      if (d < least) { least = d; best = e }
    }
    best?.focus()
    best?.scrollIntoView({ block: 'nearest' })
  }
  const tick = (now: number) => {
    const p = navigator.getGamepads?.().find((g) => g?.connected)
    if (p && document.hasFocus()) {
      const [x, y] = p.axes
      const b = (i: number) => p.buttons[i]?.pressed
      if (press('go-u', b(12) || y < -0.6, now)) move(0, -1)
      if (press('go-d', b(13) || y > 0.6, now)) move(0, 1)
      if (press('go-l', b(14) || x < -0.6, now)) move(-1, 0)
      if (press('go-r', b(15) || x > 0.6, now)) move(1, 0)
      if (press('a', b(0), now)) (document.activeElement as HTMLElement | null)?.click()
      if (press('b', b(1), now)) window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    }
    raf = requestAnimationFrame(tick)
  }
  raf = requestAnimationFrame(tick)
  return () => cancelAnimationFrame(raf)
}
