import { listen } from '@tauri-apps/api/event'
import { call, type Fighter, type Job, type Mod, type Snapshot } from './api.ts'

export type View = 'fighters' | 'library' | 'browse' | 'installs' | 'checks' | 'presets'
type Toast = { id: number; kind: 'good' | 'bad' | 'plain'; text: string; undo?: boolean }
type Ask = { title: string; text: string; yes: string; bad?: boolean; answer: (v: boolean) => void }

class App {
  startupError = $state('')
  ready = $state(false)
  open = $state(true)
  private own = $state.raw<Fighter[]>([])
  snap = $state.raw<Snapshot | null>(null)
  jobs = $state.raw<Job[]>([])
  view = $state<View>('fighters')
  fighterSearch = $state('')
  moddedOnly = $state(false)
  fighter = $state<string | null>(null)
  /** The mod whose sheet is open. */
  sheet = $state<string | null>(null)
  side = $state<'history' | 'settings' | null>(null)
  toasts = $state<Toast[]>([])
  ask = $state.raw<Ask | null>(null)
  testing = $state.raw<{ now: string[]; next: string[]; step: string | null }>({ now: [], next: [], step: null })
  hunt = $state.raw<{ run: number; mods: string[]; text: string; step?: string } | null>(null)
  playing = $state<string | null>(null)
  running = $state(false)
  crash = $state.raw<{ mod: string | null; title: string | null } | null>(null)
  /** What Browse should show when it opens. */
  browse = $state<{ fighter: string | null }>({ fighter: null })

  mods = $derived(this.snap?.mods ?? [])
  byId = $derived(new Map(this.mods.map((m) => [m.id, m])))
  on = $derived(this.mods.filter((m) => m.enabled))
  /** The fighters mods add. Of two mods with the same one, the mod that's on. */
  added = $derived.by(() => {
    const by = new Map<string, Fighter>()
    for (const m of [...this.on, ...this.mods]) if (m.adds && !by.has(m.adds.id)) by.set(m.adds.id, { ...m.adds, num: '', series: this.own.find((f) => f.id === m.adds!.base)?.series ?? '' })
    return [...by.values()]
  })
  /** Everyone, an added fighter right after the one it's built on. */
  roster = $derived([...this.own.flatMap((f) => [f, ...this.added.filter((a) => a.base === f.id)]), ...this.added.filter((a) => !this.own.some((f) => f.id === a.base))])
  names = $derived(new Map(this.roster.map((f) => [f.id, f])))
  /** What would break the game as it is set up now. */
  broken = $derived([...(this.snap?.issues.filter((i) => i.level === 'broken') ?? []), ...this.on.filter((m) => m.verdict === 'broken' || (m.test && !m.testStale && m.test.result !== 'ok'))].length)
  worries = $derived(this.broken + (this.snap?.issues.filter((i) => i.level === 'warn').length ?? 0) + this.on.filter((m) => m.verdict === 'warn').length + (this.snap?.clashes.length ?? 0))
  waiting = $derived(this.jobs.filter((j) => j.stage === 'review' || j.stage === 'pick').length)
  busy = $derived(this.jobs.filter((j) => ['look', 'looking', 'queued', 'download', 'wait', 'unpack', 'check', 'install'].includes(j.stage)))

  private n = 0
  private again = false
  private loading = false

  async start() {
    this.startupError = ''
    const h = await call<{ open: boolean; roster: Fighter[] }>('hello').catch((error) => {
      this.startupError = String(error)
      return null
    })
    if (!h) return
    this.own = h.roster
    this.open = h.open
    listen('changed', () => this.load())
    let received = false
    await listen<Job[]>('queue', (e) => { received = true; this.jobs = e.payload })
    if (h.open) {
      const jobs = await this.run<Job[]>('queue')
      if (!received && jobs) this.jobs = jobs
    }
    listen<string | { kind: string; text: string }>('toast', (e) => { const t = e.payload as any; this.toast(t.text ?? String(t), t.kind === 'bad' ? 'bad' : t.kind === 'good' ? 'good' : 'plain') })
    listen<any>('test', (e) => (this.testing = e.payload))
    listen<any>('tested', (e) => { const t = e.payload; this.toast(t.ok ? `${t.title} passed a test match` : `${t.title} failed its test launch`, t.ok ? 'good' : 'bad') })
    listen<any>('hunt', (e) => (this.hunt = e.payload))
    listen<{ text: string }>('play', (e) => (this.playing = e.payload.text))
    listen<{ running: boolean }>('game', (e) => { this.running = e.payload.running; if (this.running) this.playing = null })
    listen<any>('crash', (e) => (this.crash = e.payload))
    if (h.open) await this.load()
    this.ready = true
  }

  async load() {
    if (this.loading) { this.again = true; return }
    this.loading = true
    try {
      do {
        this.again = false
        const s = await call<Snapshot>('snapshot')
        this.snap = s
        this.running = s.game.running
        document.documentElement.dataset.motion = s.settings.motion ? 'on' : 'off'
        if (this.fighter && !this.names.has(this.fighter)) this.fighter = null
        if (this.sheet && !s.mods.some((m) => m.id === this.sheet)) this.sheet = null
      } while (this.again)
    } catch (e) { this.toast(String(e), 'bad') } finally { this.loading = false }
  }

  toast(text: string, kind: Toast['kind'] = 'plain', undo = false) {
    const id = ++this.n
    this.toasts = [...this.toasts.slice(-2), { id, kind, text: text.charAt(0).toUpperCase() + text.slice(1), undo }]
    setTimeout(() => this.drop(id), kind === 'bad' ? 9000 : undo ? 6500 : 4200)
  }
  drop(id: number) { this.toasts = this.toasts.filter((t) => t.id !== id) }

  /** Runs a command and says so when it fails. `done` is said when it works, with an undo. */
  async run<T = null>(name: string, args: object = {}, done?: string): Promise<T | undefined> {
    try {
      const r = await call<T>(name, args)
      if (done) this.toast(done, 'good', true)
      return r
    } catch (e) { this.toast(String(e), 'bad') }
  }

  confirm(title: string, text: string, yes: string, bad = false): Promise<boolean> {
    if (this.ask) return Promise.resolve(false)
    return new Promise((ok) => { this.ask = { title, text, yes, bad, answer: (v) => { this.ask = null; ok(v) } } })
  }

  async toggle(mods: Mod[], on: boolean) {
    // (shown at once; the disk catches up)
    const ids = new Set(mods.map((m) => m.id))
    if (this.snap) this.snap = { ...this.snap, mods: this.snap.mods.map((m) => (ids.has(m.id) ? { ...m, enabled: on } : m)) }
    if ((await this.run('toggle', { mods: [...ids], on })) === undefined) await this.load()
  }

  async remove(mods: Mod[]) {
    if (!mods.length) return
    const what = mods.length === 1 ? mods[0].title : `${mods.length} mods`
    if (await this.run('remove', { mods: mods.map((m) => m.id) }, `Removed ${what}`) !== undefined && mods.some((m) => m.id === this.sheet)) this.sheet = null
  }

  async undo() { const t = await this.run<string>('undo'); if (t) this.toast(`Undid: ${t}`) }
  async redo() { const t = await this.run<string>('redo'); if (t) this.toast(`Did again: ${t}`) }

  async add(things: string[]) {
    const n = await this.run<number>('add', { things })
    if (n === undefined) return
    if (!n) { this.toast('Nothing there to install. Use a mod archive, a folder, a GameBanana link or a share code', 'bad'); return }
    this.view = 'installs'
    this.fighter = null
  }

  checking = $state(false)
  private launchTimer?: ReturnType<typeof setTimeout>

  async play(vanilla = false) {
    if (this.running || this.playing || this.checking || this.ask) return
    this.checking = true
    clearTimeout(this.launchTimer)
    try { await this.launch(vanilla) } finally { this.checking = false }
  }

  private async launch(vanilla: boolean) {
    if (!vanilla) {
      const bad = await this.run<{ title: string; mods: string[] }[]>('preflight')
      if (bad === undefined) return
      if (bad.length) {
        const who = [...new Set(bad.flatMap((b) => b.mods.map((m) => this.byId.get(m)?.title ?? m)))]
        const go = await this.confirm(bad.length === 1 ? bad[0].title : `${bad.length} things can crash the game`, `${who.length ? who.slice(0, 4).join(', ') + '. ' : ''}You can fix this in Checks, or play anyway.`, 'Play anyway', true)
        if (!go) { this.view = 'checks'; this.fighter = null; return }
      }
    }
    if (this.running) return
    this.playing = 'Getting ready'
    if ((await this.run('play', { vanilla })) === undefined) this.playing = null
    else this.launchTimer = setTimeout(() => (this.playing = null), 45000)
  }

  /** Who a costume belongs to: an added fighter's are among those of the one it's built on. */
  whose(fighter: string, slot: number): string { return this.added.find((a) => a.base === fighter && a.slots!.includes(slot))?.id ?? fighter }

  go(v: View) { this.view = v; this.fighter = null; this.sheet = null }
}

export const app = new App()
