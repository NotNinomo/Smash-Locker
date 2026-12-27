<script lang="ts">
  import { app } from './store.svelte.ts'
  import { ago, call, size, type Settings } from './api.ts'
  import Icon from './Icon.svelte'
  import Switch from './Switch.svelte'

  let past = $state.raw<{ steps: { id: number; label: string; when: number; done: boolean }[]; bytes: number } | null>(null)
  $effect(() => { app.snap; if (app.side === 'history') call<typeof past>('history').then((h) => (past = h), () => {}) })
  const set = (v: Partial<Settings>) => app.run('settings', { settings: { ...app.snap!.settings, ...v } })
  const flips: [keyof Settings, string, string][] = [
    ['autoTest', 'Test launch new mods', 'Starts the game out of sight for about half a minute, with only the new mod on, and plays a match with it. Waits while you are playing.'],
    ['quickInstall', 'Install without asking when nothing is in the way', 'You are still asked when a slot is taken, a pack has choices, or a check fails.'],
    ['checkUpdates', 'Look for mod updates', 'Asks GameBanana every six hours while the app is open.'],
    ['hideAdult', 'Hide mods with adult content', 'In Browse.'],
    ['motion', 'Animations', ''],
  ]
</script>

<div class="side" role="dialog" aria-label={app.side === 'history' ? 'History' : 'Settings'}>
  <div class="bar"><h2>{app.side === 'history' ? 'History' : 'Settings'}</h2><button class="btn bare small" aria-label="Close" onclick={() => (app.side = null)}><Icon name="close" size={16} /></button></div>
  <div class="scroll body">
    {#if app.side === 'history'}
      {#if past?.steps.length}
        <p class="dim">Click a step to go back to how things were right after it.</p>
        <ol>
          {#each [...past.steps].reverse() as s (s.id)}
            <li><button class:undone={!s.done} onclick={() => app.run('goTo', { id: s.id })}><b>{s.label}</b><span class="dim">{ago(s.when)}{s.done ? '' : ', undone'}</span></button></li>
          {/each}
          <li><button onclick={() => app.run('goTo', { id: 0 })}><b>Before all of it</b></button></li>
        </ol>
        <div class="keep"><p class="dim">Old versions and removed mods take {size(past.bytes)}.</p><button class="btn small" onclick={async () => { if (await app.confirm('Clear the history?', `Removed mods and old versions are deleted for good, and undo starts over from now. This frees ${size(past!.bytes)}.`, 'Clear it', true)) app.run('clearHistory') }}>Clear history</button></div>
      {:else}<p class="dim">Everything you do to your mods is kept here so you can undo it.</p>{/if}
    {:else if app.snap}
      {#each flips as [k, name, more] (k)}
        <div class="set"><div><b>{name}</b>{#if more}<p class="dim">{more}</p>{/if}</div><Switch on={app.snap.settings[k] as boolean} label={name} change={(v) => set({ [k]: v })} /></div>
      {/each}
      <div class="set"><div><b>Downloads at once</b></div><select class="field" aria-label="Downloads at once" value={String(app.snap.settings.downloads)} onchange={(e) => set({ downloads: +e.currentTarget.value })}>{#each [1, 2, 3, 4, 5, 6] as n}<option value={String(n)}>{n}</option>{/each}</select></div>
      <h3>The game</h3>
      <p class="dim read">Smash Ultimate {app.snap.game.version}, in {app.snap.game.root}</p>
      <p class="dim">{size(app.snap.game.freeBytes)} free on that drive.</p>
      <div class="row"><button class="btn small" onclick={() => app.run('folder', { mod: null })}><Icon name="folder" size={16} />Mods folder</button><button class="btn small" onclick={() => app.run('launcher')}>Open OpenSmash's launcher</button></div>
      <h3>Keys</h3>
      <dl>
        {#each [['Ctrl 1 to 6', 'Switch screen'], ['Ctrl F', 'Search'], ['Ctrl V', 'Install a copied link or share code'], ['Ctrl Z, Ctrl Y', 'Undo, do again'], ['Space', 'Turn the picked mods on or off'], ['Ctrl A, Shift click', 'Pick several'], ['F2, Delete', 'Rename, remove'], ['Esc', 'Back']] as [k, v]}<dt>{k}</dt><dd class="dim">{v}</dd>{/each}
      </dl>
      <p class="dim">A controller works too: move with the stick, A to press, B to go back.</p>
    {/if}
  </div>
</div>

<style>
  .side { position: absolute; z-index: 30; inset: 0 0 0 auto; width: min(420px, 100%); display: flex; flex-direction: column; background: var(--bench); border-left: 1px solid #000; box-shadow: -24px 0 40px #0008; animation: in var(--slide); }
  @keyframes in { from { transform: translateX(60px); opacity: 0; } }
  .bar { display: flex; align-items: center; justify-content: space-between; padding: 18px 12px 12px 22px; }
  .body { flex: 1; padding: 0 22px 26px; }
  ol { margin: 12px -10px; }
  ol button { display: flex; justify-content: space-between; gap: 12px; width: 100%; padding: 8px 10px; }
  ol button:hover { background: var(--shelf); }
  ol b { font-weight: 600; }
  ol span { flex: none; font-size: 14px; }
  .undone b { color: #8d7e70; text-decoration: line-through; }
  .keep { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding-top: 14px; border-top: 1px solid var(--shelf); font-size: 14px; }
  .set { display: flex; justify-content: space-between; align-items: flex-start; gap: 18px; padding: 12px 0; border-bottom: 1px solid var(--shelf); }
  .set p { font-size: 14px; }
  .set b { font-weight: 600; }
  h3 { margin: 26px 0 8px; }
  .row { display: flex; gap: 8px; margin-top: 12px; }
  dl { display: grid; grid-template-columns: auto 1fr; gap: 5px 18px; margin: 0 0 12px; font-size: 14px; }
  dt { font-weight: 600; }
  dd { margin: 0; }
</style>
