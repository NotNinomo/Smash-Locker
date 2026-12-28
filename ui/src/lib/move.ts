import { app } from './store.svelte.ts'
import { slotName, type Mod } from './api.ts'

/** Code looks for its files by number, so a mod that has any stays where it is. */
export const fixed = (m: Mod | null | undefined) => !!m?.plugins.length
export const stays = (m: Mod) => `${m.title} has its own code, which only works in the slots it came with`

/** Puts a skin on another costume, swapping with the one there. Asks first when the two costumes are built differently. */
export async function move(mod: string, fighter: string, from: number, to: number, swap: string | null): Promise<boolean> {
  const m = app.byId.get(mod)
  if (fixed(m)) { app.toast(stays(m!)); return false }
  const there = swap ? app.byId.get(swap) : null
  if (there && fixed(there)) {
    if (!(await app.confirm(`${there.title} can't move`, `It has its own code, so the two can't swap. ${m?.title} can go on ${slotName(to)} as well, and one of them shows.`, 'Put it there too'))) return false
    swap = null
  }
  const who = app.names.get(fighter)?.name ?? fighter
  const odd = await app.run<string | null>('unlike', { fighter, from, to })
  if (odd === undefined) return false
  if (odd && !(await app.confirm(`${slotName(to)} is built differently`, odd, 'Move it anyway'))) return false
  const other = swap ? app.byId.get(swap)?.title : null
  const notes = await app.run<string[]>('place', { mod, fighter, from, to, swap: swap ? [swap, to] : null }, swap === mod ? `Swapped ${slotName(from)} and ${slotName(to)}` : other ? `Swapped ${m?.title} and ${other}` : `${m?.title} is on ${who} ${slotName(to)} now`)
  notes?.forEach((n) => app.toast(n))
  return notes !== undefined
}
