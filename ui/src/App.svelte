<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import { open as pickFolder } from '@tauri-apps/plugin-dialog'
  import { app, type View } from './lib/store.svelte.ts'
  import { plural, size } from './lib/api.ts'
  import { steer } from './lib/pad.ts'
  import Icon from './lib/Icon.svelte'
  import Sheet from './lib/Sheet.svelte'
  import Side from './lib/Side.svelte'
  import Fighters from './views/Fighters.svelte'
  import FighterPage from './views/FighterPage.svelte'
  import Library from './views/Library.svelte'
  import Browse from './views/Browse.svelte'
  import Installs from './views/Installs.svelte'
  import Checks from './views/Checks.svelte'
  import Presets from './views/Presets.svelte'

  const win = getCurrentWindow()
  const tabs: [View, string][] = [['fighters', 'Fighters'], ['library', 'Library'], ['browse', 'Browse'], ['installs', 'Installs'], ['checks', 'Checks'], ['presets', 'Presets']]
  let over = $state(false)
  let cancel = $state<HTMLButtonElement>()
  let yes = $state<HTMLButtonElement>()

  $effect(() => {
    app.start()
    const off = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === 'enter' || e.payload.type === 'over') over = true
      else { over = false; if (e.payload.type === 'drop') app.add(e.payload.paths) }
    })
    const stop = steer()
    return () => { off.then((f) => f()); stop() }
  })
  $effect(() => {
    if (!app.ask) return
    const prior = document.activeElement
    const target = app.ask.bad ? cancel : yes
    target?.focus()
    return () => { if (prior instanceof HTMLElement && prior.isConnected) prior.focus() }
  })

  const typing = (t: EventTarget | null) => t instanceof HTMLInputElement && !['checkbox', 'range'].includes(t.type) || t instanceof HTMLTextAreaElement
  function key(e: KeyboardEvent) {
    const c = e.ctrlKey || e.metaKey
    if (e.key === 'Escape') {
      if (app.ask) app.ask.answer(false)
      else if (app.side) app.side = null
      else if (app.sheet) app.sheet = null
      else if (typing(e.target)) (e.target as HTMLElement).blur()
      else if (app.fighter) app.fighter = null
      return
    }
    if (app.ask) {
      if (e.key === 'Tab') {
        e.preventDefault()
        ;(document.activeElement === yes ? cancel : yes)?.focus()
      }
      return
    }
    if (c && e.key >= '1' && e.key <= '6') { e.preventDefault(); app.go(tabs[+e.key - 1][0]) }
    else if (c && e.key === 'f') { e.preventDefault(); document.querySelector<HTMLInputElement>('[data-find]')?.focus() }
    else if (e.key === 'F5') { e.preventDefault(); app.load() }
    else if (typing(e.target)) return
    else if (c && e.key === 'z') { e.preventDefault(); app.undo() }
    else if (c && (e.key === 'y' || (e.shiftKey && e.key === 'Z'))) { e.preventDefault(); app.redo() }
  }
  function paste(e: ClipboardEvent) {
    if (typing(e.target) || app.ask) return
    const t = e.clipboardData?.getData('text') ?? ''
    if (/gamebanana\.com|^WSPACK1:/i.test(t)) app.add(t.trim().split(/\s+/))
  }
  async function find() {
    const p = await pickFolder({ directory: true, title: 'The folder OpenSmash.exe is in' })
    if (typeof p === 'string' && (await app.run('useGame', { path: p })) !== undefined) { app.open = true; await app.load() }
  }
  const down = $derived(app.jobs.filter((j) => j.stage === 'download'))
  const speed = $derived(down.reduce((a, j) => a + j.speed, 0))
</script>

<svelte:window onkeydown={key} onpaste={paste} oncontextmenu={(e) => e.preventDefault()} />

<div class="frame" inert={!!app.ask}>
  <header data-tauri-drag-region>
    <p class="mark" data-tauri-drag-region>Smash Locker</p>
    <nav aria-label="Main">
      {#each tabs as [id, name] (id)}
        {@const n = id === 'installs' ? app.busy.length + app.waiting : id === 'checks' ? app.worries : 0}
        <button class:here={app.view === id} aria-current={app.view === id ? 'page' : undefined} onclick={() => app.go(id)}><span>{name}{#if n}<em class="num" class:bad={id === 'checks' && app.broken > 0}>{n}</em>{/if}</span></button>
      {/each}
    </nav>
    <div class="tools">
      <button class="tool" title={app.snap?.undo ? `Undo: ${app.snap.undo}` : 'Nothing to undo'} aria-label="Undo" disabled={!app.snap?.undo} onclick={() => app.undo()}><Icon name="undo" /></button>
      <button class="tool" title={app.snap?.redo ? `Do again: ${app.snap.redo}` : 'Nothing to do again'} aria-label="Redo" disabled={!app.snap?.redo} onclick={() => app.redo()}><Icon name="redo" /></button>
      <button class="tool" title="History" aria-label="History" onclick={() => (app.side = app.side === 'history' ? null : 'history')}><Icon name="list" /></button>
      <button class="tool" title="Settings" aria-label="Settings" onclick={() => (app.side = app.side === 'settings' ? null : 'settings')}><Icon name="cog" /></button>
      <i></i>
      <button class="tool" aria-label="Minimise" onclick={() => win.minimize()}><Icon name="min" /></button>
      <button class="tool" aria-label="Maximise" onclick={() => win.toggleMaximize()}><Icon name="max" size={15} /></button>
      <button class="tool shut" aria-label="Close" onclick={() => win.close()}><Icon name="close" /></button>
    </div>
  </header>

  <main>
    {#if app.startupError}
      <div class="blank" role="alert"><h1>Couldn’t open Smash Locker</h1><p>{app.startupError}</p><button class="btn main" onclick={() => app.start()}>Try again</button></div>
    {:else if !app.ready}
      <div class="blank"><p class="dim">Opening your locker</p></div>
    {:else if !app.open}
      <div class="blank">
        <h1>Where is OpenSmash?</h1>
        <p class="dim">It isn't in any of the usual places. Pick the folder that has OpenSmash.exe in it.</p>
        <button class="btn main" onclick={find}><Icon name="folder" />Pick the folder</button>
      </div>
    {:else if app.view === 'fighters' && app.fighter && app.names.has(app.fighter)}
      {#key app.fighter}<FighterPage id={app.fighter} />{/key}
    {:else if app.view === 'fighters'}<Fighters />
    {:else if app.view === 'library'}<Library />
    {:else if app.view === 'browse'}<Browse />
    {:else if app.view === 'installs'}<Installs />
    {:else if app.view === 'checks'}<Checks />
    {:else}<Presets />{/if}
    {#if app.sheet && app.byId.get(app.sheet)}{#key app.sheet}<Sheet m={app.byId.get(app.sheet)!} />{/key}{/if}
    {#if app.side}<Side />{/if}
  </main>

  <footer>
    <div class="state">
      {#if app.crash}
        <span class="bad"><Icon name="broken" /></span>
        <p><b>The game crashed.</b> {app.crash.title ? `It happened inside ${app.crash.title}.` : 'The report names no mod.'}</p>
        {#if app.crash.mod && app.byId.get(app.crash.mod)}<button class="btn small" onclick={() => { app.toggle([app.byId.get(app.crash!.mod!)!], false); app.crash = null }}>Turn it off</button>
        {:else}<button class="btn small" onclick={() => { app.go('checks'); app.crash = null }}>Find the cause</button>{/if}
        <button class="btn bare small" onclick={() => (app.crash = null)}>Dismiss</button>
      {:else if app.playing}<p><b>{app.playing}</b></p>
      {:else if app.busy.length}
        <button class="line" onclick={() => app.go('installs')}><b>{plural(app.busy.length, 'install')} going</b> <span class="dim num">{speed ? `${size(speed)}/s` : ''}</span></button>
      {:else if app.testing.now.length}
        <button class="line" onclick={() => app.go('checks')}><b>Test launching {app.byId.get(app.testing.now[0])?.title ?? app.testing.now[0]}</b> <span class="dim">{[app.testing.step, app.testing.next.length ? `${app.testing.next.length} after it` : ''].filter(Boolean).join(', ')}</span></button>
      {:else if app.snap}
        <p><b>{plural(app.on.length, 'mod')} on</b> <span class="dim">of {app.mods.length}</span></p>
        {#if app.broken}<button class="line bad" onclick={() => app.go('checks')}><Icon name="broken" size={16} />{plural(app.broken, 'problem')} can crash the game</button>
        {:else if app.worries}<button class="line warn" onclick={() => app.go('checks')}><Icon name="warn" size={16} />{plural(app.worries, 'thing')} to look at</button>{/if}
      {/if}
    </div>
    <button class="btn bare" disabled={app.running || app.checking || !!app.playing || !app.snap} title="Plays the game untouched. Your mods stay as they are for next time" onclick={() => app.play(true)}>Play without mods</button>
    <button class="go" disabled={app.running || app.checking || !!app.playing || !app.snap} onclick={() => app.play()}><span>{app.running ? 'Game is open' : app.playing ? 'Starting' : app.checking ? 'Checking' : 'Play'}</span></button>
  </footer>
</div>

{#if over}<div class="drop"><h1>Drop to install</h1><p>Archives, folders or several at once</p></div>{/if}

{#if app.ask}
  <div class="veil" role="presentation" onclick={() => app.ask?.answer(false)}>
    <div class="ask" role="alertdialog" aria-modal="true" aria-labelledby="ask" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
      <h2 id="ask">{app.ask.title}</h2>
      <p>{app.ask.text}</p>
      <div><button class="btn" bind:this={cancel} onclick={() => app.ask?.answer(false)}>Cancel</button><button class="btn" class:main={!app.ask.bad} class:risk={app.ask.bad} bind:this={yes} onclick={() => app.ask?.answer(true)}>{app.ask.yes}</button></div>
    </div>
  </div>
{/if}

<div class="toasts" role="status" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class="toast {t.kind}">
      <Icon name={t.kind === 'bad' ? 'warn' : t.kind === 'good' ? 'ok' : 'note'} />
      <p>{t.text}</p>
      {#if t.undo}<button class="btn bare small" onclick={() => { app.drop(t.id); app.undo() }}>Undo</button>{/if}
      <button class="tool" aria-label="Dismiss" onclick={() => app.drop(t.id)}><Icon name="close" size={14} /></button>
    </div>
  {/each}
</div>

<style>
  .frame { height: 100%; display: grid; grid-template-rows: 52px minmax(0, 1fr) 66px; }
  header { display: flex; align-items: stretch; background: var(--bench); border-bottom: 1px solid #000; }
  .mark { display: flex; align-items: center; padding: 0 26px 2px 20px; font: italic 900 27px/1 var(--name); white-space: nowrap; }
  nav { display: flex; }
  nav button { position: relative; padding: 0 17px; font-weight: 600; color: var(--dust); transition: color var(--quick); }
  nav button span { position: relative; display: flex; align-items: center; gap: 7px; }
  nav button::before { content: ''; position: absolute; inset: 9px 2px; background: transparent; transform: skewX(var(--lean)); transition: background var(--quick); }
  nav button:hover { color: var(--chalk); }
  nav .here { color: var(--floor); }
  nav .here:hover { color: var(--floor); }
  nav .here::before { background: var(--chalk); }
  nav em { font-style: normal; font-size: 12.500px; line-height: 18px; min-width: 18px; text-align: center; padding: 0 5px; background: var(--p3); color: #201503; border-radius: 2px; }
  nav em.bad { background: var(--p1); color: #fff; }
  .tools { margin-left: auto; display: flex; align-items: stretch; }
  .tools i { width: 1px; margin: 15px 6px; background: var(--rail); }
  .tool { display: grid; place-items: center; min-width: 40px; color: var(--dust); }
  .tool:hover:not(:disabled) { color: var(--chalk); background: var(--shelf); }
  .shut:hover:not(:disabled) { background: var(--p1); color: #fff; }
  main { position: relative; min-height: 0; overflow: hidden; }
  .blank { height: 100%; display: flex; flex-direction: column; align-items: flex-start; justify-content: center; gap: 14px; padding: 0 12%; }

  footer { display: flex; align-items: stretch; gap: 6px; padding-left: 20px; background: var(--bench); border-top: 1px solid #000; overflow: hidden; }
  .state { display: flex; align-items: center; gap: 14px; margin-right: auto; min-width: 0; }
  .state p, .line { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .line { display: inline-flex; align-items: center; gap: 8px; min-height: 36px; padding: 0 10px; margin: 0 -10px; border-radius: 3px; }
  .line:hover { background: var(--shelf); }
  .bad { color: #ff8274; }
  .warn { color: var(--p3); }
  footer .btn { align-self: center; }
  .go { position: relative; min-width: 236px; margin-right: -14px; padding: 0 44px 0 40px; background: var(--p1); color: #fff; transform: skewX(var(--lean)); transition: background var(--quick), min-width var(--slide); }
  .go span { display: block; transform: skewX(calc(var(--lean) * -1)); font: italic 900 38px/1 var(--name); text-align: center; white-space: nowrap; }
  .go:hover:not(:disabled) { background: #f6483a; min-width: 256px; }
  .go:active:not(:disabled) { background: #c42c20; }
  .go:disabled { background: #4b2621; opacity: 1; color: #d9b5ae; }
  .go:focus-visible { outline-offset: -6px; }

  .drop { position: fixed; inset: 0; z-index: 50; display: flex; flex-direction: column; justify-content: center; gap: 8px; padding-left: 12%; background: #b9291ee8; pointer-events: none; }
  .drop h1 { font-size: 92px; }
  .drop p { font-size: 19px; }
  .veil { position: fixed; inset: 0; z-index: 60; display: grid; place-items: center; background: #0b0907cc; }
  .ask { width: min(480px, 90vw); padding: 24px; background: var(--bench); border: 1px solid var(--rail); border-top: 4px solid var(--p1); border-radius: 3px; animation: rise var(--slide); }
  .ask p { margin: 10px 0 22px; color: var(--dust); }
  .ask div { display: flex; justify-content: flex-end; gap: 10px; }
  .risk { border-color: var(--p1); color: #ff9c90; }
  .toasts { position: fixed; z-index: 55; left: 20px; bottom: 82px; display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .toast { display: flex; align-items: center; gap: 11px; max-width: 560px; padding: 9px 8px 9px 14px; background: #362c23; border-left: 4px solid var(--dust); border-radius: 2px; animation: rise var(--slide); }
  .toast.good { border-color: var(--p4); }
  .toast.bad { border-color: var(--p1); }
  .toast .tool { min-width: 28px; height: 28px; }
  @keyframes rise { from { transform: translateY(12px); opacity: 0; } }
  @media (max-width: 1120px) { .mark { display: none; } nav { padding-left: 8px; } nav button { padding: 0 13px; } }
</style>
