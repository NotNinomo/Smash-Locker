import { invoke } from '@tauri-apps/api/core'

export type Level = 'broken' | 'warn' | 'note'
export type Finding = { id: string; level: Level; title: string; detail: string; files: string[]; fix: string | null }
export type Issue = Finding & { mods: string[] }
export type FighterUse = { id: string; name: string; slots: number[]; skinSlots: number[]; anySlot: boolean }
/** A fighter a mod adds: it runs on the costumes `slots` of `base`. */
export type Added = { id: string; name: string; base: string; slots: number[] }
export type PartUse = { id: string; label: string; files: number; size: number; slots: number[] }
export type Move = { fighter: string; from: number; to: number | null }
export type Edit = { moves: Move[]; off: string[] }
export type Online = { level: 'safe' | 'match' | 'unsafe'; reasons: string[] }
export type TestNote = { result: string; detail: string; shots: string[]; when: number; seconds: number; left: number }
export type Update = { fileId: number; file: string; size: number; date: number; description: string; ask: boolean }
export type Mod = {
  id: string; title: string; author: string; version: string; description: string; category: string; enabled: boolean; summary: string
  fighters: FighterUse[]; adds: Added | null; parts: PartUse[]; size: number; files: number; plugins: string[]; findings: Finding[]; verdict: 'ok' | 'warn' | 'broken'
  online: Online; test: TestNote | null; testStale: boolean; previews: number; image: string | null; gb: number | null; fileId: number | null
  edit: Edit; edited: boolean; added: number; update: Update | null; stamp: string
}
export type Clash = { mods: string[]; kind: 'costume' | 'files'; fighter: string | null; slots: number[]; what: string; files: string[]; hidden: boolean }
export type Preset = { id: string; name: string; mods: string[]; made: number }
export type Settings = { downloads: number; autoTest: boolean; quickInstall: boolean; hideAdult: boolean; motion: boolean; checkUpdates: boolean }
export type Snapshot = {
  game: { root: string; version: string; built: boolean; arcropolis: boolean; running: boolean; freeBytes: number }
  mods: Mod[]; clashes: Clash[]; issues: Issue[]; undo: string | null; redo: string | null; presets: Preset[]; settings: Settings; indexed: boolean; updatesChecked: number
}
export type SlotMod = { mod: string; on: boolean; skin: boolean; parts: string[] }
export type Board = { id: string; name: string; base: string; slots: { slot: number; mods: SlotMod[] }[]; whole: { mod: string; on: boolean }[]; next: number | null }
export type GbFile = { id: number; name: string; size: number; date: number; description: string; downloads: number; url: string; md5: string; clean: boolean; archived: boolean }
export type Card = {
  id: number; name: string; url: string; author: string; images: { small: string; medium: string; full: string }[]; category: string; root: string
  likes: number; views: number; downloads: number; added: number; updated: number; version: string; adult: boolean; obsolete: boolean
}
export type Detail = Card & { text: string; files: GbFile[]; needs: [string, string][]; ratings: string[] }
export type Category = { id: number; name: string; count: number; fighter: string | null }
export type Taken = { fighter: string; name: string; slot: number; by: string; title: string; suggest: number }
export type Candidate = {
  key: number; title: string; leaf: string; summary: string; fighters: FighterUse[]; parts: PartUse[]; findings: Finding[]; verdict: 'ok' | 'warn' | 'broken'
  online: Online; size: number; previews: number; plugins: string[]; insteadOf: number | null; taken: Taken[]; replaces: string | null; on: boolean; enable: boolean; edit: Edit
}
export type Job = {
  id: number; title: string; image: string | null; author: string; stage: string; got: number; total: number; speed: number; error: string | null
  files: GbFile[]; candidates: Candidate[]; installed: string[]; gb: number | null; file: GbFile | null
}
/** One of the game's, or with `base` and `slots` one a mod adds. */
export type Fighter = { id: string; num: string; name: string; series: string; base?: string; slots?: number[] }

export const call = <T = null>(name: string, args: object = {}): Promise<T> => invoke<T>('api', { name, args })

const HOST = 'http://locker.localhost'
const seg = (...p: (string | number)[]) => p.map((x) => encodeURIComponent(String(x))).join('/')
export const pic = {
  /** The game's own portrait. Kinds: 7 bust, 6 eyes, 3 whole body, 2 stock icon, 1 square. */
  game: (f: string, slot: number, kind: string, w: number) => `${HOST}/${seg('game', f, slot, kind)}?w=${w}`,
  mod: (m: Mod, f: string, slot: number, kind: string, w: number) => `${HOST}/${seg('mod', m.id, f, slot, kind)}?w=${w}&v=${m.stamp}`,
  preview: (m: Mod, n: number, w: number) => `${HOST}/${seg('preview', m.id, n)}?w=${w}&v=${m.stamp}`,
  shot: (name: string, w: number, when: number) => `${HOST}/${seg('shot', name)}?w=${w}&v=${when}`,
  fresh: (job: number, key: number, n: number, w: number) => `${HOST}/${seg('new', job, key, n)}?w=${w}`,
  face: (job: number, key: number, f: string, slot: number, kind: string, w: number) => `${HOST}/${seg('newface', job, key, f, slot, kind)}?w=${w}`,
  model: (m: Mod | null, f: string, slot: number) => (m ? `${HOST}/${seg('model', 'mod', m.id, f, slot)}?v=${m.stamp}` : `${HOST}/${seg('model', 'game', f, slot)}`),
}

/** The picture that shows best what a mod is. */
export function cover(m: Mod, w: number): string | null {
  if (m.previews) return pic.preview(m, 0, w)
  if (m.image) return m.image
  const f = m.fighters.find((x) => x.skinSlots.length) ?? m.fighters[0]
  if (f) return pic.mod(m, f.id, f.skinSlots[0] ?? f.slots[0] ?? 0, '7,1', w)
  if (m.test?.shots.length) return pic.shot(m.test.shots[m.test.shots.length - 1], w, m.test.when)
  return null
}

export const slotName = (n: number) => 'c' + String(n).padStart(2, '0')
export function size(n: number): string {
  if (n >= 1e9) return (n / 1e9).toFixed(1) + ' GB'
  if (n >= 1e6) return (n / 1e6).toFixed(n < 1e7 ? 1 : 0) + ' MB'
  return Math.max(1, Math.round(n / 1e3)) + ' KB'
}
export const count = (n: number) => n.toLocaleString('en')
export const plural = (n: number, one: string, many = one + 's') => `${count(n)} ${n === 1 ? one : many}`
export function ago(t: number): string {
  const s = Date.now() / 1000 - t
  if (s < 90) return 'just now'
  for (const [d, n] of [[31536000, 'year'], [2592000, 'month'], [604800, 'week'], [86400, 'day'], [3600, 'hour'], [60, 'minute']] as const) if (s >= d) return plural(Math.floor(s / d), n) + ' ago'
  return ''
}
/** ["runs its own code", "changes a stage"] as a sentence. */
export const because = (r: string[]) => (r.length ? `It ${r.length > 1 ? r.slice(0, -1).join(', ') + ' and ' + r[r.length - 1] : r[0]}.` : '')
