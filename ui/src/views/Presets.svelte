<script lang="ts">
  import { save } from '@tauri-apps/plugin-dialog'
  import { app } from '../lib/store.svelte.ts'
  import { cover, plural, type Preset } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'

  let name = $state('')
  let code = $state('')
  let made = $state.raw<{ name: string; code: string; local: number } | null>(null)
  const now = $derived(app.on.map((m) => m.id).sort().join('|'))
  const same = (p: Preset) => [...p.mods].sort().join('|') === now

  async function add() { const n = name.trim(); if (!n) return; if ((await app.run('presetSave', { name: n, id: null })) !== undefined) { name = ''; app.toast(`Saved ${n}`, 'good') } }
  async function use(p: Preset) {
    const gone = await app.run<number>('presetUse', { id: p.id }, `${p.name} is on`)
    if (gone) app.toast(`${plural(gone, 'mod')} in it ${gone === 1 ? "isn't" : "aren't"} installed any more`)
  }
  async function share(title: string, mods: string[]) {
    const r = await app.run<{ code: string; local: number }>('share', { name: title, mods })
    if (!r) return
    made = { name: title, ...r }
    try { await navigator.clipboard.writeText(r.code); app.toast('The share code is copied', 'good') } catch { /* the box shows it */ }
  }
  async function file(title: string, mods: string[]) {
    const p = await save({ defaultPath: `${title}.wsmodpack`, filters: [{ name: 'Mod pack', extensions: ['wsmodpack'] }] })
    if (p && (await app.run('savePack', { path: p, name: title, mods })) !== undefined) app.toast('Saved the pack file', 'good')
  }
</script>

<section class="view scroll">
  <div class="top">
    <h1>Presets</h1>
    <form onsubmit={(e) => { e.preventDefault(); add() }}><input class="field" placeholder="Name for what's on now" aria-label="Preset name" bind:value={name} /><button class="btn main" disabled={!name.trim() || !app.on.length}>Save the {plural(app.on.length, 'mod')} that are on</button></form>
  </div>

  {#if app.snap?.presets.length}
    <ul>
      {#each app.snap.presets as p (p.id)}
        {@const mods = p.mods.map((i) => app.byId.get(i)).filter((m) => !!m)}
        <li class:on={same(p)}>
          <span class="faces" aria-hidden="true">{#each mods.slice(0, 5) as m}{@const c = cover(m, 200)}<i>{#if c}<img src={c} alt="" loading="lazy" />{/if}</i>{/each}</span>
          <div class="text"><h2>{p.name}</h2><p class="dim">{plural(p.mods.length, 'mod')}{mods.length < p.mods.length ? `, ${p.mods.length - mods.length} not installed any more` : ''}: {mods.slice(0, 4).map((m) => m.title).join(', ')}{mods.length > 4 ? ' and more' : ''}</p></div>
          <div class="acts">
            {#if same(p)}<b class="is"><Icon name="ok" size={16} />On now</b>{:else}<button class="btn main" onclick={() => use(p)}>Switch to it</button>{/if}
            {#if !same(p)}<button class="btn small" title="Makes it what's on now" onclick={() => app.run('presetSave', { name: p.name, id: p.id }).then(() => app.toast(`${p.name} is what's on now`, 'good'))}>Update</button>{/if}
            <button class="btn small" onclick={() => share(p.name, p.mods)}>Share</button>
            <button class="btn bare small" aria-label={`Delete ${p.name}`} onclick={async () => { if (await app.confirm(`Delete ${p.name}?`, 'Only the preset goes. The mods in it stay installed.', 'Delete it')) app.run('presetDrop', { id: p.id }) }}><Icon name="bin" size={16} /></button>
          </div>
        </li>
      {/each}
    </ul>
  {:else}<p class="dim lone">A preset remembers which mods are on, so you can keep one set for playing online and another for messing around, and switch in a click.</p>{/if}

  <div class="two">
    <div>
      <h2>Share your mods</h2>
      <p class="dim">A code others can paste here or into OpenSmash's own mod manager. It lists the mods, and each one downloads from GameBanana.</p>
      <div class="acts left"><button class="btn" disabled={!app.on.length} onclick={() => share('My mods', app.on.map((m) => m.id))}>Copy a code for what's on</button><button class="btn" disabled={!app.on.length} onclick={() => file('My mods', app.on.map((m) => m.id))}>Save as a file</button></div>
      {#if made}<textarea class="field read" readonly rows="4" aria-label="Share code" onclick={(e) => e.currentTarget.select()}>{made.code}</textarea>{#if made.local}<p class="tell">{plural(made.local, 'mod')} didn't come from GameBanana, so {made.local === 1 ? "it's" : "they're"} listed but can't be downloaded from the code.</p>{/if}{/if}
    </div>
    <div>
      <h2>Use someone's code</h2>
      <p class="dim">Mods you already have are skipped.</p>
      <textarea class="field" rows="4" placeholder="WSPACK1:" aria-label="A share code to use" bind:value={code}></textarea>
      <button class="btn" disabled={!/^\s*WSPACK1:/.test(code)} onclick={() => { app.add([code.trim()]); code = '' }}>Get its mods</button>
    </div>
  </div>
</section>

<style>
  .view { height: 100%; }
  form { display: flex; gap: 8px; }
  form input { width: 240px; }
  li { display: flex; align-items: center; gap: 18px; margin-bottom: 8px; padding: 14px 16px; background: var(--bench); border-left: 4px solid var(--rail); }
  li.on { border-color: var(--p4); }
  .faces { display: flex; padding-left: 6px; }
  .faces i { width: 54px; height: 58px; overflow: hidden; background: var(--shelf); transform: skewX(var(--lean)); border-right: 2px solid var(--bench); }
  .faces img { width: 150%; max-width: none; height: 100%; margin-left: -25%; object-fit: cover; object-position: 50% 20%; transform: skewX(calc(var(--lean) * -1)); }
  .text { flex: 1; min-width: 0; }
  .text p { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .acts { display: flex; align-items: center; gap: 8px; }
  .left { flex-wrap: wrap; }
  .is { display: flex; align-items: center; gap: 6px; color: #7fdc9c; margin-right: 8px; }
  .lone { max-width: 62ch; font-size: 16px; }
  .two { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 16px 44px; margin-top: 36px; padding-top: 26px; border-top: 1px solid var(--shelf); }
  .two h2 { margin-bottom: 6px; }
  .two p { margin-bottom: 14px; max-width: 58ch; }
  textarea { display: block; width: 100%; margin: 12px 0; padding: 10px 12px; resize: vertical; font: 13px/1.45 Consolas, monospace; }
  .tell { color: var(--p3); }
</style>
