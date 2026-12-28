<script lang="ts">
  import { onDestroy } from 'svelte'
  import { app } from '../lib/store.svelte.ts'
  import { ago, call, count, pic, size, type Card, type Category, type Detail } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'

  let text = $state('')
  let sort = $state('')
  let cat = $state<number | null>(null)
  let cats = $state.raw<Category[]>([])
  let fighters = $state.raw<Category[]>([])
  let cards = $state.raw<Card[]>([])
  let total = $state(0)
  let page = $state(1)
  let last = $state(false)
  let busy = $state(false)
  let wrong = $state('')
  let open = $state.raw<Detail | null>(null)
  let opening = $state<number | null>(null)
  let shown = $state(0)
  let paths = $state<Record<number, string[] | null>>({})
  let turn = 0
  let end = $state<HTMLDivElement>()
  let list = $state<HTMLElement>()

  const mine = $derived(new Map(app.mods.filter((m) => m.gb).map((m) => [m.gb!, m])))
  const going = $derived(new Set(app.jobs.filter((j) => j.gb && !['done', 'failed', 'stopped'].includes(j.stage)).map((j) => j.gb!)))

  async function load(more = false) {
    if (more && (busy || last)) return
    const t = ++turn
    busy = true
    wrong = ''
    if (!more) { page = 1; last = false }
    try {
      const r = await call<{ mods: Card[]; total: number; last: boolean }>('browse', { query: { text, category: cat, sort, page: more ? page + 1 : 1, adult: !app.snap?.settings.hideAdult } })
      if (t !== turn) return
      if (more) page++
      const seen = new Set(more ? cards.map((c) => c.id) : [])
      const fresh = r.mods.filter((m) => {
        if (seen.has(m.id)) return false
        seen.add(m.id)
        return true
      })
      cards = more ? [...cards, ...fresh] : fresh
      total = r.total
      last = r.last
      if (!more) list?.scrollTo(0, 0)
    } catch (e) { if (t === turn) { wrong = String(e); if (!more) cards = [] } } finally { if (t === turn) busy = false }
  }
  $effect(() => {
    Promise.all([call<Category[]>('categories', { of: null }), call<Category[]>('categories', { of: 3330 })]).then(([a, b]) => {
      cats = a.filter((c) => c.count > 0)
      fighters = b.filter((c) => c.count > 0)
      if (app.browse.fighter) { cat = fighters.find((c) => c.fighter === app.browse.fighter)?.id ?? null; app.browse.fighter = null }
      load()
    }, () => load())
  })
  $effect(() => {
    if (!end) return
    const o = new IntersectionObserver((e) => { if (e[0].isIntersecting && cards.length) load(true) }, { root: list, rootMargin: '700px' })
    o.observe(end)
    return () => o.disconnect()
  })
  let wait: ReturnType<typeof setTimeout>
  onDestroy(() => { clearTimeout(wait); turn++; opening = null })
  const typed = () => { turn++; busy = true; clearTimeout(wait); wait = setTimeout(() => load(), 420) }

  async function look(c: Card) {
    opening = c.id
    try {
      const detail = await call<Detail>('detail', { id: c.id })
      if (opening !== c.id) return
      open = detail
      shown = 0
      paths = {}
    } catch (e) { if (opening === c.id) app.toast(String(e), 'bad') }
    finally { if (opening === c.id) opening = null }
  }
  const quick = async (c: Card) => { if ((await app.run<number>('add', { things: [`https://gamebanana.com/mods/${c.id}`] })) !== undefined) app.toast(`${c.name} is on its way`) }
  async function peek(id: number) { if (id in paths) { delete paths[id]; return } paths[id] = null; try { paths[id] = await call<string[]>('paths', { file: id }) } catch { paths[id] = ["The list of files isn't available"] } }
  const live = $derived(open?.files.filter((f) => !f.archived) ?? [])
</script>

<section class="wrap">
  <aside class="scroll" aria-label="Categories">
    <button class:on={cat === null} onclick={() => { cat = null; load() }}>Everything</button>
    {#each cats as c (c.id)}<button class:on={cat === c.id} onclick={() => { cat = c.id; load() }}><span>{c.name}</span><small class="num">{count(c.count)}</small></button>{/each}
    {#if fighters.length}<h3>Skins by fighter</h3>{/if}
    {#each fighters as c (c.id)}<button class:on={cat === c.id} onclick={() => { cat = c.id; load() }}>{#if c.fighter}<img src={pic.game(c.fighter, 0, '2', 64)} alt="" width="24" height="24" loading="lazy" />{:else}<i></i>{/if}<span>{c.name}</span><small class="num">{count(c.count)}</small></button>{/each}
  </aside>

  <div class="view scroll" bind:this={list}>
    <div class="top">
      <h1>Browse</h1>
      <label class="find"><Icon name="search" /><input class="field" data-find type="search" placeholder="Search GameBanana, or paste a link" bind:value={text} oninput={typed} onkeydown={(e) => { if (e.key === 'Enter') { clearTimeout(wait); if (/gamebanana\.com/i.test(text)) { busy = false; app.add([text]); text = '' } else load() } }} /></label>
      <select class="field" aria-label="Order" bind:value={sort} onchange={() => load()}><option value="">{text ? 'Best match' : 'Most downloaded'}</option>{#if text}<option value="downloads">Most downloaded</option>{/if}<option value="likes">Most liked</option><option value="new">Newest</option><option value="updated">Just updated</option></select>
    </div>
    {#if wrong}<p class="wrong"><Icon name="warn" />{wrong} <button class="btn small" onclick={() => load()}>Try again</button></p>{/if}
    <ul class:busy={busy && !cards.length}>
      {#each cards as c (c.id)}
        {@const have = mine.get(c.id)}
        <li>
          <button class="card" onclick={() => look(c)} aria-label={`${c.name} by ${c.author}`}>
            <span class="pic" class:hide={c.adult && app.snap?.settings.hideAdult}>{#if c.images[0]}<img src={c.images[0].medium} alt="" loading="lazy" decoding="async" />{/if}{#if opening === c.id}<em>Opening</em>{/if}</span>
            <b>{c.name}</b>
            <span class="dim">{c.author}{c.category ? `, ${c.category}` : ''}</span>
            <span class="dim num facts">{#if c.downloads}<Icon name="down" size={14} />{count(c.downloads)}{/if}{#if c.likes}<span>{count(c.likes)} likes</span>{/if}<span>{ago(c.updated || c.added)}</span></span>
          </button>
          {#if have}<span class="have"><Icon name="ok" size={14} />Installed</span>
          {:else}<button class="btn main get" disabled={going.has(c.id)} onclick={() => quick(c)}>{going.has(c.id) ? 'Installing' : 'Install'}</button>{/if}
        </li>
      {/each}
    </ul>
    {#if !busy && !cards.length && !wrong}<p class="dim">Nothing found{text ? ` for "${text}"` : ''}.</p>{/if}
    {#if busy}<p class="dim more">Asking GameBanana</p>{/if}
    <div bind:this={end}></div>
  </div>

  {#if open}
    <div class="detail" role="dialog" aria-label={open.name}>
      <button class="btn bare small shut" aria-label="Close" onclick={() => (open = null)}><Icon name="close" size={16} /></button>
      <div class="scroll body">
        <div class="show">{#if open.images[shown]}<img src={open.images[shown].full} alt={`Picture ${shown + 1} of ${open.name}`} />{/if}</div>
        {#if open.images.length > 1}<div class="strip">{#each open.images as im, i}<button class:on={i === shown} aria-label={`Picture ${i + 1}`} onclick={() => (shown = i)}><img src={im.small} alt="" loading="lazy" /></button>{/each}</div>{/if}
        <h2>{open.name}</h2>
        <p class="dim">by {open.author}, {count(open.downloads)} downloads, {count(open.likes)} likes, updated {ago(open.updated || open.added)}</p>
        {#if open.ratings.length}<p class="tell">Marked by its author: {open.ratings.join(', ')}</p>{/if}
        {#if open.needs.length}<div class="needs"><b>It needs these too</b>{#each open.needs as [n, u]}<p>{n} {#if /gamebanana\.com\/mods\/\d+/.test(u)}<button class="btn small" onclick={() => app.add([u])}>Install it as well</button>{/if}</p>{/each}</div>{/if}
        <h3>{live.length === 1 ? 'File' : 'Files'}</h3>
        {#each live as f (f.id)}
          <div class="file">
            <div><b>{f.description || f.name}</b><p class="dim num">{f.name}, {size(f.size)}, {ago(f.date)}</p></div>
            <button class="btn bare small" aria-expanded={f.id in paths} onclick={() => peek(f.id)}>{f.id in paths ? 'Hide list' : 'Look inside'}</button>
            <button class="btn small main" disabled={!f.clean} title={f.clean ? '' : "GameBanana's virus scan didn't pass this file"} onclick={() => app.run('addFile', { id: open!.id, file: f.id, updates: mine.get(open!.id) && live.length === 1 ? [mine.get(open!.id)!.id] : [] }).then(() => app.toast(`${open!.name} is on its way`))}>{f.clean ? 'Install' : 'Not safe'}</button>
            {#if f.id in paths}<pre class="read">{paths[f.id]?.slice(0, 400).join('\n') ?? 'Reading the list'}{(paths[f.id]?.length ?? 0) > 400 ? `\nand ${paths[f.id]!.length - 400} more` : ''}</pre>{/if}
          </div>
        {/each}
        {#if !live.length}<p class="dim">This page has no files to download.</p>{/if}
        {#if open.text}<h3>About it</h3><p class="desc read">{open.text}</p>{/if}
        <button class="btn small page" onclick={() => app.run('link', { url: `https://gamebanana.com/mods/${open!.id}` })}><Icon name="link" size={16} />Open its GameBanana page</button>
      </div>
    </div>
  {/if}
</section>

<style>
  .wrap { height: 100%; display: grid; grid-template-columns: 218px minmax(0, 1fr); position: relative; }
  aside { padding: 18px 8px 30px; background: var(--bench); border-right: 1px solid #000; }
  aside button { display: flex; align-items: center; gap: 9px; width: 100%; min-height: 32px; padding: 3px 10px; border-radius: 3px; }
  aside button span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  aside i { width: 24px; }
  aside small { margin-left: auto; font-size: 13px; color: var(--dust); }
  aside button:hover { background: var(--shelf); }
  aside .on, aside .on:hover { background: var(--chalk); color: var(--floor); }
  aside .on small { color: #5d5043; }
  aside h3 { margin: 20px 10px 8px; }
  .view { height: 100%; }
  .find { position: relative; }
  .find :global(svg) { position: absolute; left: 10px; top: 9px; color: var(--dust); }
  .find input { width: 300px; padding-left: 36px; }
  .wrong { display: flex; align-items: center; gap: 10px; margin-bottom: 16px; color: var(--p3); }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(232px, 1fr)); gap: 26px 16px; }
  li { position: relative; }
  .card { display: block; width: 100%; }
  .card b, .card > span:not(.pic) { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card b { margin-top: 9px; font-weight: 650; font-size: 16px; }
  .card > span { font-size: 14px; }
  .pic { position: relative; display: block; aspect-ratio: 16 / 9.4; overflow: hidden; background: var(--shelf); border-bottom: 3px solid var(--rail); transition: border-color var(--quick); }
  .pic img { width: 100%; height: 100%; object-fit: cover; transition: scale var(--slide); }
  .card:hover .pic { border-color: var(--p1); }
  .card:hover img { scale: 1.04; }
  .hide img { filter: blur(26px); }
  .pic em { position: absolute; inset: auto auto 8px 8px; padding: 2px 8px; font-style: normal; background: var(--floor); }
  .facts { display: flex !important; align-items: center; gap: 5px; }
  .facts span:not(:first-child) { margin-left: 8px; }
  .get { position: absolute; top: 10px; right: 10px; opacity: 0; transition: opacity var(--quick); min-height: 32px; }
  li:hover .get, .get:focus-visible, .get:disabled { opacity: 1; }
  .have { position: absolute; top: 10px; right: 10px; display: flex; align-items: center; gap: 6px; padding: 3px 10px; font-size: 14px; font-weight: 600; background: var(--floor); color: #7fdc9c; }
  .more { padding: 24px 0; }
  .detail { position: absolute; z-index: 15; inset: 0 0 0 auto; width: min(560px, 100%); background: var(--bench); border-left: 1px solid #000; box-shadow: -24px 0 40px #0008; animation: in var(--slide); }
  @keyframes in { from { transform: translateX(60px); opacity: 0; } }
  .shut { position: absolute; z-index: 2; top: 10px; right: 14px; background: var(--floor); }
  .body { height: 100%; padding: 0 24px 30px; }
  .show { margin: 0 -24px; height: 316px; background: #110e0b; }
  .show img { width: 100%; height: 100%; object-fit: contain; }
  .strip { display: flex; gap: 6px; padding-top: 8px; overflow-x: auto; }
  .strip button { flex: none; width: 74px; height: 46px; border: 2px solid transparent; overflow: hidden; }
  .strip .on { border-color: var(--chalk); }
  .strip img { width: 100%; height: 100%; object-fit: cover; }
  .detail h2 { margin: 18px 0 5px; }
  .detail h3 { margin: 24px 0 4px; }
  .tell { margin-top: 8px; color: var(--p3); }
  .needs { margin-top: 14px; padding: 12px 14px; background: var(--shelf); border-left: 3px solid var(--p3); }
  .needs p { display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-top: 6px; }
  .file { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 10px 0; border-bottom: 1px solid var(--shelf); }
  .file div { flex: 1; min-width: 200px; }
  .file b { font-weight: 600; }
  .file p { font-size: 14px; overflow-wrap: anywhere; }
  pre { width: 100%; max-height: 240px; margin: 4px 0 0; padding: 10px 12px; overflow: auto; background: var(--floor); font: 12.500px/1.5 Consolas, monospace; color: var(--dust); }
  .desc { white-space: pre-wrap; overflow-wrap: anywhere; color: var(--dust); }
  .page { margin-top: 20px; }
</style>
