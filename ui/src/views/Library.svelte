<script lang="ts">
  import { app } from '../lib/store.svelte.ts'
  import { cover, plural, size, type Mod } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'
  import Switch from '../lib/Switch.svelte'
  import Verdict from '../lib/Verdict.svelte'

  let find = $state('')
  let kind = $state('all')
  let how = $state('all')
  let sort = $state(localStorage.getItem('sort') ?? 'name')
  let big = $state(localStorage.getItem('big') === '1')
  let picked = $state.raw(new Set<string>())
  let last = $state<string | null>(null)

  const has = (m: Mod, ...p: string[]) => m.parts.some((x) => p.includes(x.id))
  const kinds: Record<string, [string, (m: Mod) => boolean]> = {
    all: ['Every kind', () => true],
    skin: ['Skins', (m) => m.fighters.some((f) => f.skinSlots.length)],
    stage: ['Stages', (m) => has(m, 'stage')],
    sound: ['Voice, sound and music', (m) => has(m, 'voice', 'sfx', 'music')],
    menu: ['Menus and portraits', (m) => has(m, 'menu', 'names') || (has(m, 'portrait') && !has(m, 'model'))],
    play: ['Gameplay and animations', (m) => has(m, 'params', 'motion')],
    code: ['With code', (m) => m.plugins.length > 0],
  }
  const states: Record<string, [string, (m: Mod) => boolean]> = {
    all: ['On and off', () => true], on: ['On', (m) => m.enabled], off: ['Off', (m) => !m.enabled],
    bad: ['With problems', (m) => m.verdict !== 'ok'], update: ['With an update', (m) => !!m.update], untested: ['Not tested', (m) => !m.test || m.testStale], edited: ['Changed by me', (m) => m.edited],
  }
  const shown = $derived.by(() => {
    const q = find.toLowerCase().split(/\s+/).filter(Boolean)
    const v = app.mods.filter((m) => kinds[kind][1](m) && states[how][1](m) && q.every((w) => `${m.title} ${m.author} ${m.summary} ${m.category}`.toLowerCase().includes(w)))
    const by: Record<string, (a: Mod, b: Mod) => number> = { name: (a, b) => a.title.localeCompare(b.title), added: (a, b) => b.added - a.added, size: (a, b) => b.size - a.size, fighter: (a, b) => (a.fighters[0]?.name ?? '~').localeCompare(b.fighters[0]?.name ?? '~') || a.title.localeCompare(b.title) }
    return v.sort(by[sort] ?? by.name)
  })
  const chosen = $derived(shown.filter((m) => picked.has(m.id)))
  const updates = $derived(app.mods.filter((m) => m.update))

  function pick(e: MouseEvent, m: Mod) {
    const s = new Set(picked)
    if (e.shiftKey && last) {
      const [a, b] = [shown.findIndex((x) => x.id === last), shown.findIndex((x) => x.id === m.id)].sort((x, y) => x - y)
      for (const x of shown.slice(Math.max(a, 0), b + 1)) s.add(x.id)
    } else if (e.ctrlKey || e.metaKey) s.has(m.id) ? s.delete(m.id) : s.add(m.id)
    else { app.sheet = m.id; picked = new Set([m.id]); last = m.id; return }
    picked = s
    last = m.id
  }
  function key(e: KeyboardEvent) {
    const t = e.target as HTMLElement
    if (t.closest('input, select, textarea, [role=dialog], [aria-modal]')) return
    if (e.key === 'a' && (e.ctrlKey || e.metaKey)) { e.preventDefault(); picked = new Set(shown.map((m) => m.id)) }
    else if (e.key === ' ' && chosen.length && !t.closest('[role=switch], .btn')) { e.preventDefault(); app.toggle(chosen, !chosen.every((m) => m.enabled)) }
    else if (e.key === 'Delete' && chosen.length) app.remove(chosen)
    else if (e.key === 'F2' && chosen.length === 1) app.sheet = chosen[0].id
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const rows = [...document.querySelectorAll<HTMLElement>('.what')]
      const i = rows.indexOf(document.activeElement as HTMLElement)
      e.preventDefault()
      rows[Math.max(0, Math.min(rows.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1)))]?.focus()
    }
  }
  async function updateAll() {
    const easy = updates.filter((m) => !m.update!.ask)
    for (const m of easy) await app.run('addFile', { id: m.gb, file: m.update!.fileId, updates: [m.id] })
    const hard = updates.filter((m) => m.update!.ask)
    if (hard.length) await app.add(hard.map((m) => `https://gamebanana.com/mods/${m.gb}`))
    app.go('installs')
  }
</script>

<svelte:window onkeydown={key} />
<section class="view scroll">
  <div class="top">
    <h1>Library</h1>
    {#if updates.length}<button class="btn main" onclick={updateAll}>Update {plural(updates.length, 'mod')}</button>{/if}
    <label class="find"><Icon name="search" /><input class="field" data-find type="search" placeholder="Name, author or fighter" bind:value={find} /></label>
    <select class="field" aria-label="Kind" bind:value={kind}>{#each Object.entries(kinds) as [k, [n]]}<option value={k}>{n}</option>{/each}</select>
    <select class="field" aria-label="State" bind:value={how}>{#each Object.entries(states) as [k, [n]]}<option value={k}>{n}</option>{/each}</select>
    <select class="field" aria-label="Order" bind:value={sort} onchange={() => localStorage.setItem('sort', sort)}><option value="name">By name</option><option value="fighter">By fighter</option><option value="added">Newest first</option><option value="size">Biggest first</option></select>
    <button class="btn" aria-label={big ? 'Show as a list' : 'Show as pictures'} title={big ? 'Show as a list' : 'Show as pictures'} onclick={() => { big = !big; localStorage.setItem('big', big ? '1' : '0') }}><Icon name={big ? 'list' : 'grid'} /></button>
  </div>

  {#if chosen.length > 1}
    <div class="many"><b>{chosen.length} picked</b>
      <button class="btn small" onclick={() => app.toggle(chosen, true)}>Turn on</button><button class="btn small" onclick={() => app.toggle(chosen, false)}>Turn off</button>
      <button class="btn small" onclick={() => app.run('test', { mods: chosen.map((m) => m.id) })}>Test launch</button><button class="btn small" onclick={() => app.remove(chosen)}>Remove</button>
      <button class="btn bare small" onclick={() => (picked = new Set())}>Cancel</button></div>
  {/if}

  <ul class:big>
    {#each shown as m (m.id)}
      {@const c = cover(m, big ? 520 : 200)}
      <li class:off={!m.enabled} class:picked={picked.has(m.id)}>
        <Switch on={m.enabled} label={`${m.title} on or off`} change={(v) => app.toggle(picked.has(m.id) && chosen.length > 1 ? chosen : [m], v)} />
        <button class="what" onclick={(e) => pick(e, m)}>
          <span class="pic">{#if c}<img src={c} alt="" loading="lazy" decoding="async" />{/if}</span>
          <span class="text"><b>{m.title}</b><span class="dim">{m.summary}{m.author ? `, by ${m.author}` : ''}</span></span>
          <span class="tags">{#if m.update}<em>Update</em>{/if}{#if m.edited}<em class="mine">Changed</em>{/if}</span>
          <span class="v"><Verdict {m} /></span>
          <span class="size dim num">{size(m.size)}</span>
        </button>
      </li>
    {/each}
  </ul>
  {#if !app.mods.length}
    <div class="none"><h2>No mods yet</h2><p class="dim">Drop archives or folders anywhere on this window, or copy a GameBanana link and press Ctrl+V.</p><button class="btn main" onclick={() => app.go('browse')}>Browse GameBanana</button></div>
  {:else if !shown.length}<p class="dim">None of your {app.mods.length} mods match.</p>{/if}
</section>

<style>
  .view { height: 100%; }
  .find { position: relative; }
  .find :global(svg) { position: absolute; left: 10px; top: 9px; color: var(--dust); }
  .find input { width: 220px; padding-left: 36px; }
  .many { position: sticky; top: -26px; z-index: 5; display: flex; align-items: center; gap: 8px; margin: 0 -10px 10px; padding: 9px 10px 9px 14px; background: #3a2f25; }
  .many b { margin-right: 8px; }
  li { display: flex; align-items: center; gap: 14px; margin: 0 -10px; padding: 0 10px; border-top: 1px solid var(--shelf); }
  li:hover { background: var(--bench); }
  .picked, .picked:hover { background: #33291f; }
  .what { flex: 1; min-width: 0; display: flex; align-items: center; gap: 14px; padding: 7px 0; }
  .pic { flex: none; width: 92px; height: 54px; overflow: hidden; background: var(--shelf); transform: skewX(var(--lean)); }
  .pic img { width: 116%; max-width: none; height: 100%; margin-left: -8%; object-fit: cover; object-position: 50% 25%; transform: skewX(calc(var(--lean) * -1)); }
  .text { flex: 1; min-width: 0; }
  .text b, .text span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .text b { font-weight: 650; font-size: 16px; }
  .text span { font-size: 14px; }
  .off .pic, .off .text { opacity: 0.5; }
  .v { width: 190px; display: flex; }
  .size { width: 66px; text-align: right; font-size: 14px; }
  em { font-style: normal; font-size: 13px; font-weight: 600; padding: 2px 8px; background: var(--p2); color: #04182c; }
  em.mine { background: var(--rail); color: var(--chalk); }
  .tags { display: flex; gap: 6px; }
  .none { display: flex; flex-direction: column; align-items: flex-start; gap: 10px; padding: 40px 0; }

  .big { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 18px 16px; }
  .big li { position: relative; display: block; margin: 0; padding: 0; border: 0; background: var(--bench); }
  .big li:hover { background: var(--shelf); }
  .big .picked { outline: 3px solid var(--chalk); }
  .big li > :global(.switch) { position: absolute; z-index: 2; top: 10px; left: 12px; }
  .big .what { flex-direction: column; align-items: stretch; gap: 0; width: 100%; padding: 0; }
  .big .pic { width: 100%; height: 150px; transform: none; }
  .big .pic img { width: 100%; margin: 0; transform: none; }
  .big .text { padding: 10px 12px 2px; }
  .big .v { width: auto; padding: 4px 12px 12px; }
  .big .size { display: none; }
  .big .tags { position: absolute; top: 10px; right: 10px; }
  @media (max-width: 1100px) { ul:not(.big) .size { display: none; } }
</style>
