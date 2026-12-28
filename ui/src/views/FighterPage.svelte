<script lang="ts">
  import { app } from '../lib/store.svelte.ts'
  import { call, pic, slotName, type Board, type SlotMod } from '../lib/api.ts'
  import { fixed, move as put, stays } from '../lib/move.ts'
  import Icon from '../lib/Icon.svelte'
  import Switch from '../lib/Switch.svelte'
  import Verdict from '../lib/Verdict.svelte'
  import Viewer from '../lib/ModelPreview.svelte'

  let { id }: { id: string } = $props()
  const who = $derived(app.names.get(id)!)
  let board = $state.raw<Board | null>(null)
  let at = $state(-1)
  let solid = $state(localStorage.getItem('solid') === '1')
  let drag = $state<{ slot: number; mod: string; x: number; y: number; live: boolean; over: number | null } | null>(null)

  let loadError = $state('')
  let retry = $state(0)
  $effect(() => {
    app.snap
    retry
    let current = true
    loadError = ''
    call<Board>('board', { fighter: id }).then((b) => {
      if (!current) return
      board = b
      if (!b.slots.some((s) => s.slot === at)) {
        at = b.slots.find((s) => s.mods.some((m) => m.skin && m.on))?.slot ?? b.slots[0]?.slot ?? -1
      }
    }, (error) => { if (current) loadError = String(error) })
    return () => { current = false }
  })

  const skins = (s: { mods: SlotMod[] }) => s.mods.filter((m) => m.skin)
  /** The skin that shows in this slot: the strongest that is on. */
  const shows = (s: { mods: SlotMod[] }) => skins(s).find((m) => m.on) ?? null
  const now = $derived(board?.slots.find((s) => s.slot === at) ?? board?.slots[0])
  const top = $derived(now ? shows(now) : null)
  const topMod = $derived(top ? app.byId.get(top.mod) ?? null : null)
  /** What to picture in a slot: the skin that shows. An added fighter has only its mod's, turned off or not. */
  const seen = (s: { mods: SlotMod[] }) => { const w = shows(s) ?? (who.base ? skins(s)[0] : null); return w ? app.byId.get(w.mod) ?? null : null }
  const look = $derived(now ? seen(now) : null)
  const maker = $derived(who.base ? app.on.find((m) => m.adds?.id === id) ?? app.mods.find((m) => m.adds?.id === id) : null)
  const built = $derived(app.added.filter((a) => a.base === id && a.id !== id))
  const rest = $derived.by(() => {
    if (!board) return []
    const ids = new Set([...board.whole.map((w) => w.mod), ...board.slots.flatMap((s) => s.mods.filter((m) => !m.skin).map((m) => m.mod))])
    for (const s of board.slots) for (const m of s.mods) if (m.skin) ids.delete(m.mod)
    return [...ids].map((i) => app.byId.get(i)).filter((m) => !!m)
  })
  const art = $derived(look ? pic.mod(look, id, at, '3,5,1', 1100) : pic.game(id, at, '3,5,1', 1100))
  const targets = $derived(board ? [...new Set([...board.slots.map((s) => s.slot).filter((s) => who.base || s < 60), ...(app.snap?.indexed && board.next !== null ? [board.next] : [])])] : [])

  async function moveTo(mod: string, from: number, to: number) {
    const there = board?.slots.find((s) => s.slot === to)
    const other = there ? shows(there) : null
    if (await put(mod, board!.base, from, to, other?.mod ?? null)) at = to
  }
  function grab(e: PointerEvent, slot: number, mod: string | undefined) {
    if (e.button !== 0 || !e.isPrimary) return
    at = slot
    if (!mod) return
    const el = e.currentTarget as HTMLElement
    const x0 = e.clientX, y0 = e.clientY
    const go = (v: PointerEvent) => {
      const live = drag?.live || Math.hypot(v.clientX - x0, v.clientY - y0) > 7
      if (live && fixed(app.byId.get(mod))) { stop(); app.toast(stays(app.byId.get(mod)!)); return }
      const hit = (document.elementFromPoint(v.clientX, v.clientY) as HTMLElement | null)?.closest<HTMLElement>('[data-slot]')
      drag = { slot, mod, x: v.clientX, y: v.clientY, live, over: live && hit ? +hit.dataset.slot! : null }
    }
    const end = (v: PointerEvent) => {
      const d = drag
      stop()
      if (v.type === 'pointerup' && d?.live && d.over !== null && d.over !== slot) moveTo(mod, slot, d.over)
    }
    const esc = (k: KeyboardEvent) => { if (k.key === 'Escape') { k.stopPropagation(); stop() } }
    const stop = () => { drag = null; el.removeEventListener('pointermove', go); el.removeEventListener('pointerup', end); el.removeEventListener('pointercancel', end); el.removeEventListener('lostpointercapture', end); window.removeEventListener('keydown', esc, true) }
    el.setPointerCapture(e.pointerId)
    el.addEventListener('pointermove', go)
    el.addEventListener('pointerup', end)
    el.addEventListener('pointercancel', end)
    el.addEventListener('lostpointercapture', end)
    window.addEventListener('keydown', esc, true)
  }
  const flip = (v: boolean) => { solid = v; localStorage.setItem('solid', v ? '1' : '0') }
  const step = (d: number) => { const i = app.roster.findIndex((f) => f.id === id); app.fighter = app.roster[(i + d + app.roster.length) % app.roster.length].id }
</script>

<section class="page">
  <div class="stage">
    <div class="band" aria-hidden="true"></div>
    {#if !now}<span></span>
    {:else if solid}<div class="solid"><Viewer src={pic.model(look, id, at)} label={`${who.name}, ${topMod?.title ?? 'the original costume'}, in 3D`} /></div>
    {:else}{#key art}<img src={art} alt={`${who.name}, ${topMod?.title ?? 'the original costume'}`} />{/key}{/if}
    <div class="head">
      <button class="btn bare small" onclick={() => (app.fighter = null)}><Icon name="left" size={16} />All fighters</button>
      <span><button class="btn bare small" aria-label="Previous fighter" onclick={() => step(-1)}><Icon name="left" size={16} /></button><button class="btn bare small" aria-label="Next fighter" onclick={() => step(1)}><Icon name="right" size={16} /></button></span>
    </div>
    <div class="who">
      <h1>{who.name}</h1>
      <div class="look" role="group" aria-label="Preview">
        <button class:on={!solid} aria-pressed={!solid} onclick={() => flip(false)}>Portrait</button><button class:on={solid} aria-pressed={solid} onclick={() => flip(true)}>3D model</button>
      </div>
    </div>
  </div>

  <div class="side scroll">
    {#if loadError}
      <p role="alert">{loadError}</p><button class="btn" onclick={() => retry++}>Reload costumes</button>
    {:else if !board}
      <p role="status" class="dim">Loading costumes…</p>
    {:else}
      <h2>Costumes</h2>
      {#if maker}<p class="dim hint">Added by <button class="link" onclick={() => (app.sheet = maker.id)}>{maker.title}</button> and built on <button class="link" onclick={() => (app.fighter = who.base!)}>{app.names.get(who.base!)?.name ?? who.base}</button>. Its code needs these slots, so its costumes can't be moved.</p>
      {:else}<p class="dim hint">Drag a skin onto another slot to move it. Drop it on another skin to swap them.</p>{/if}
      <ul class="slots">
        {#each board.slots as s (s.slot)}
          {@const w = shows(s)}
          {@const m = w ? app.byId.get(w.mod) : null}
          {@const p = seen(s)}
          <li data-slot={s.slot}>
            <button class="slot" class:mod={m} class:fixed={fixed(m)} class:here={at === s.slot} class:over={drag?.over === s.slot && drag.slot !== s.slot} class:lifted={drag?.live && drag.slot === s.slot} aria-pressed={at === s.slot} onpointerdown={(e) => grab(e, s.slot, w?.mod)} onclick={() => (at = s.slot)}>
              <span class="art"><img src={p ? pic.mod(p, id, s.slot, '7,1', 300) : pic.game(id, s.slot, '7,1', 300)} alt="" draggable="false" loading="lazy" /></span>
              <span class="code num">{slotName(s.slot)}</span>
              {#if skins(s).filter((x) => x.on).length > 1}<span class="clash" title="More than one skin wants this slot"><Icon name="warn" size={15} /></span>{/if}
              <span class="label">{m?.title ?? (s.slot > 7 ? 'Turned off' : 'Original')}</span>
            </button>
          </li>
        {/each}
        {#if board.next !== null}<li data-slot={app.snap?.indexed ? board.next : undefined}><div class="slot new" class:over={drag?.over === board.next}><span class="art"><Icon name="plus" size={24} /></span><span class="code num">{slotName(board.next)}</span><span class="label">{app.snap?.indexed ? 'Drop here for an extra slot' : 'Getting extra slots ready'}</span></div></li>{/if}
      </ul>

      {#if now}
        <div class="now">
          <h2>{slotName(at)}{#if !skins(now).length}<small>{at > 7 ? 'Nothing here' : "The game's own costume"}</small>{/if}</h2>
          {#each skins(now) as x, i (x.mod)}
            {@const m = app.byId.get(x.mod)}
            {#if m}
              <div class="row" class:off={!x.on}>
                <Switch on={x.on} label={`${m.title} on or off`} change={(v) => app.toggle([m], v)} />
                <button class="what" onclick={() => (app.sheet = m.id)}><b>{m.title}</b><span class="dim">{m.author ? `by ${m.author}` : m.summary}</span></button>
                {#if x.on && top?.mod !== x.mod}<button class="btn small" onclick={() => app.run('win', { winner: x.mod, loser: top!.mod }, `${m.title} shows in ${slotName(at)} now`)}>Show this one</button>
                {:else if x.on}<Verdict {m} />{/if}
                {#if fixed(m)}<span class="dim stays" title={stays(m)}>Can't move</span>
                {:else}<select class="field" aria-label={`Move ${m.title} to another slot`} value="" onchange={(e) => { const v = +e.currentTarget.value; e.currentTarget.value = ''; moveTo(x.mod, at, v) }}>
                  <option value="" disabled hidden>Move to</option>
                  {#each targets.filter((t) => t !== at) as t}{@const o = board.slots.find((q) => q.slot === t)}{@const p = o ? shows(o) : null}<option value={t}>{slotName(t)}{p ? fixed(app.byId.get(p.mod)) ? ` (with ${app.byId.get(p.mod)!.title})` : ` (swap with ${app.byId.get(p.mod)?.title ?? 'its skin'})` : t === board.next ? ' (extra slot)' : ''}</option>{/each}
                </select>{/if}
                <button class="btn small" onclick={() => (app.sheet = m.id)}><Icon name="edit" size={15} />Edit</button>
              </div>
            {/if}
          {/each}
          {#if !skins(now).length}<button class="btn" onclick={() => { app.browse.fighter = id; app.go('browse') }}><Icon name="search" size={16} />Find {who.name} skins</button>{/if}
        </div>
      {/if}

      {#if built.length}
        <h2 class="also">Built on {who.name}</h2>
        {#each built as a (a.id)}<button class="btn" onclick={() => (app.fighter = a.id)}>{a.name}<Icon name="right" size={16} /></button>{/each}
      {/if}
      {#if rest.length}
        <h2 class="also">Also changes {who.name}</h2>
        {#each rest as m (m.id)}
          <div class="row" class:off={!m.enabled}>
            <Switch on={m.enabled} label={`${m.title} on or off`} change={(v) => app.toggle([m], v)} />
            <button class="what" onclick={() => (app.sheet = m.id)}><b>{m.title}</b><span class="dim">{m.summary}</span></button>
            <Verdict {m} />
          </div>
        {/each}
      {/if}
    {/if}
  </div>
</section>
{#if drag?.live}{@const m = app.byId.get(drag.mod)}<div class="ghost" style:left="{drag.x}px" style:top="{drag.y}px"><img src={m ? pic.mod(m, id, drag.slot, '7,1', 300) : ''} alt="" /></div>{/if}

<style>
  .page { height: 100%; display: grid; grid-template-columns: minmax(340px, 43%) minmax(0, 1fr); }
  .stage { position: relative; overflow: hidden; background: #2a130e; }
  .band { position: absolute; inset: -10% 14% -10% -30%; background: #8e2519; transform: skewX(var(--lean)); }
  .stage > img { position: absolute; inset: 4% 0 0; width: 100%; height: 92%; object-fit: contain; object-position: 50% 40%; filter: drop-shadow(14px 12px 0 #0000004d); animation: step 260ms cubic-bezier(0.16, 1, 0.3, 1); }
  .solid { position: absolute; inset: 24px 0 64px; }
  @keyframes step { from { transform: translateX(-26px); opacity: 0; } }
  .head { position: absolute; inset: 12px 12px auto; display: flex; justify-content: space-between; }
  .head .btn { color: var(--chalk); }
  .head .btn:hover { background: #0000004d; }
  .who { position: absolute; left: 24px; right: 24px; bottom: 20px; }
  .who h1 { font-size: clamp(56px, 7.4vw, 108px); line-height: 0.8; margin-bottom: 14px; text-shadow: 3px 3px 0 #17130f; }
  .look { display: inline-flex; background: var(--floor); border-radius: 3px; padding: 3px; }
  .look button { padding: 5px 14px; border-radius: 2px; font-weight: 600; color: var(--dust); }
  .look button:hover { color: var(--chalk); }
  .look .on { background: var(--chalk); color: var(--floor); }
  .look .on:hover { color: var(--floor); }

  .side { padding: 26px 30px 40px; }
  .hint { margin: 6px 0 14px; }
  .slots { display: grid; grid-template-columns: repeat(auto-fill, minmax(142px, 1fr)); gap: 12px 8px; padding: 0 9px; }
  .slot { position: relative; display: block; width: 100%; touch-action: none; }
  .slot .art { position: relative; display: grid; place-items: center; height: 92px; overflow: hidden; background: var(--shelf); border: 2px solid transparent; transform: skewX(var(--lean)); transition: background var(--quick), border-color var(--quick), transform var(--quick); }
  .slot .art img { position: absolute; width: 116%; left: -8%; height: 100%; object-fit: cover; object-position: 50% 16%; transform: skewX(calc(var(--lean) * -1)); pointer-events: none; }
  .slot:not(.mod) img { filter: saturate(0.5) brightness(0.7); }
  .mod .art { background: #6d291f; cursor: grab; }
  .fixed .art { cursor: pointer; }
  .stays { width: 104px; font-size: 14px; }
  .link { color: var(--chalk); text-decoration: underline; text-underline-offset: 3px; }
  .slot:hover .art { border-color: #8d7e70; }
  .here .art, .here:hover .art { border-color: var(--chalk); }
  .slot:focus-visible { outline: 0; }
  .slot:focus-visible .art { outline: 3px solid var(--p3); outline-offset: 2px; }
  .over .art { background: var(--p1); border-color: var(--p3); transform: skewX(var(--lean)) scale(1.05); }
  .lifted { opacity: 0.35; }
  .code { position: absolute; left: 0; top: 0; padding: 2px 8px 3px 9px; background: var(--floor); font: italic 800 17px/1 var(--name); }
  .here .code { background: var(--chalk); color: var(--floor); }
  .clash { position: absolute; top: 4px; right: 2px; padding: 3px; background: var(--p3); color: #201503; }
  .label { display: block; margin: 6px 6px 0 -4px; font-size: 13.500px; line-height: 1.25; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--dust); }
  .mod .label, .here .label { color: var(--chalk); }
  .new .art { background: none; border: 2px dashed var(--rail); color: var(--dust); }
  .new .label { white-space: normal; }
  .now { margin: 26px -14px 0; padding: 16px 14px 14px; background: var(--bench); border-top: 3px solid var(--chalk); }
  .now h2 { display: flex; align-items: baseline; gap: 12px; margin-bottom: 12px; }
  .now small { font: 400 15px var(--text); color: var(--dust); }
  .also { margin: 30px 0 8px; }
  .row { display: flex; align-items: center; gap: 12px; padding: 9px 0; }
  .row + .row { border-top: 1px solid var(--shelf); }
  .what { flex: 1; min-width: 90px; }
  .what b, .what span { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .what b { font-weight: 650; }
  .what span { font-size: 14px; }
  .what:hover b { text-decoration: underline; text-underline-offset: 3px; }
  .off .what { opacity: 0.55; }
  .row select { width: 104px; min-height: 30px; font-size: 14px; }
  .ghost { position: fixed; z-index: 70; width: 150px; height: 100px; margin: -50px 0 0 -75px; overflow: hidden; background: var(--p1); transform: skewX(var(--lean)) rotate(-3deg) scale(1.06); pointer-events: none; box-shadow: 0 18px 30px #000a; }
  .ghost img { width: 116%; margin-left: -8%; height: 100%; object-fit: cover; object-position: 50% 16%; transform: skewX(calc(var(--lean) * -1)); }
</style>
