<script lang="ts">
  import { app } from '../lib/store.svelte.ts'
  import { pic, plural, type Mod } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'


  /** `face` is the mod and slot whose portrait stands for the fighter. */
  type Seat = { mods: Mod[]; slots: Set<number>; on: boolean; bad: boolean; face: [Mod, number] | null }
  const seats = $derived.by(() => {
    const by = new Map<string, Seat>()
    for (const m of app.mods) for (const f of m.fighters) {
      for (const id of new Set([...f.slots.map((c) => app.whose(f.id, c)), ...(f.anySlot || !f.slots.length ? [f.id] : [])])) {
        const s = by.get(id) ?? { mods: [], slots: new Set<number>(), on: false, bad: false, face: null }
        if (!s.mods.includes(m)) s.mods.push(m)
        const skins = f.skinSlots.filter((c) => app.whose(f.id, c) === id)
        if (m.enabled) { s.on = true; skins.forEach((c) => s.slots.add(c)); s.bad ||= m.verdict === 'broken' }
        if (!s.face && skins.length && (m.enabled || m.adds?.id === id) && m.parts.some((p) => p.id === 'portrait')) s.face = [m, skins[0]]
        by.set(id, s)
      }
    }
    return by
  })
  const plain = (t: string) => t.normalize('NFD').replace(/[^a-z0-9]/gi, '').toLowerCase()
  const query = $derived(plain(app.fighterSearch))
  const shown = $derived(app.roster.filter((f) => (!app.moddedOnly || seats.has(f.id)) && (!query || plain(f.name + f.series).includes(query))))

  /** The portrait: a modded one when there is one. */
  function face(id: string): string {
    const f = seats.get(id)?.face
    return f ? pic.mod(f[0], id, f[1], '7,1', 300) : pic.game(id, 0, '7,1', 300)
  }
</script>

<section class="view scroll">
  <div class="top">
    <h1>Pick a fighter</h1>
    <label class="find"><Icon name="search" /><input class="field" data-find type="search" placeholder="Name or series" aria-label="Search fighters by name or series" bind:value={app.fighterSearch} onkeydown={(e) => { if (e.key === 'Enter' && shown[0]) app.fighter = shown[0].id }} /></label>
    <button class="btn" class:lit={app.moddedOnly} aria-pressed={app.moddedOnly} onclick={() => (app.moddedOnly = !app.moddedOnly)}>With mods ({app.roster.filter((f) => seats.has(f.id)).length})</button>
  </div>
  <ul>
    {#each shown as f (f.id)}
      {@const s = seats.get(f.id)}
      <li>
        <button class="tile" class:has={s && (s.on || !f.base)} onclick={() => (app.fighter = f.id)} title={f.base && !s?.on ? `${f.name}: turned off` : s ? `${f.name}: ${plural(s.mods.length, 'mod')}` : f.name}>
          <span class="art"><img src={face(f.id)} alt="" loading="lazy" decoding="async" /></span>
          <span class="name">{f.name}</span>
          {#if s}
            <span class="pegs" aria-hidden="true">{#each f.slots ?? [0, 1, 2, 3, 4, 5, 6, 7] as i}<i class:on={s.slots.has(i)}></i>{/each}{#if !f.slots && [...s.slots].some((c) => c > 7)}<b class="num">+{[...s.slots].filter((c) => c > 7).length}</b>{/if}</span>
            {#if s.bad}<span class="flag"><Icon name="broken" size={16} /></span>{/if}
          {/if}
        </button>
      </li>
    {/each}
  </ul>
  {#if !shown.length}
    <p class="dim" role="status">{app.moddedOnly && !seats.size ? 'No fighters have mods yet.' : 'No fighters match these filters.'}</p>
    <button class="btn" onclick={() => { app.fighterSearch = ''; app.moddedOnly = false }}>Show all fighters</button>
  {/if}
</section>

<style>
  .view { height: 100%; }
  .find { position: relative; }
  .find :global(svg) { position: absolute; left: 10px; top: 9px; color: var(--dust); }
  .find input { width: 230px; padding-left: 36px; }
  .lit { background: var(--chalk); color: var(--floor); border-color: var(--chalk); }
  .lit:hover:not(:disabled) { background: #fff; }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(132px, 1fr)); gap: 8px 6px; padding: 0 12px; }
  .tile { position: relative; display: block; width: 100%; height: 104px; }
  .art { position: absolute; inset: 0; overflow: hidden; background: var(--shelf); transform: skewX(var(--lean)); border-bottom: 3px solid var(--rail); transition: background var(--quick), border-color var(--quick); }
  .art img { position: absolute; left: -9%; bottom: 0; width: 118%; height: 100%; object-fit: cover; object-position: 50% 18%; transform: skewX(calc(var(--lean) * -1)); filter: saturate(0.42) brightness(0.72); transition: filter var(--quick), scale var(--slide); }
  .has .art { background: #57271f; border-color: var(--p1); }
  .has .art img { filter: none; }
  .tile:hover .art { background: #7c2f24; border-color: var(--chalk); }
  .tile:hover img { filter: none; scale: 1.06; }
  .tile:focus-visible { outline: 0; }
  .tile:focus-visible .art { outline: 3px solid var(--p3); outline-offset: 2px; }
  .tile:focus-visible img { filter: none; }
  .art::after { content: ''; position: absolute; inset: 45% 0 0; background: linear-gradient(#17130f00, #17130fe6); }
  .name { position: absolute; left: 7px; right: 14px; bottom: 7px; font: italic 850 20px/0.92 var(--name); text-shadow: 0 1px 3px #000; }
  .has .name { bottom: 15px; }
  .pegs { position: absolute; left: 6px; bottom: 7px; display: flex; gap: 3px; align-items: center; }
  .pegs i { width: 9px; height: 4px; background: #ffffff3d; transform: skewX(var(--lean)); }
  .pegs .on { background: var(--p3); }
  .pegs b { font-size: 12px; line-height: 4px; color: var(--p3); }
  .flag { position: absolute; top: 5px; right: 2px; padding: 3px; background: var(--p1); color: #fff; }
</style>
