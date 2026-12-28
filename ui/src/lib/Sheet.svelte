<script lang="ts">
  import { app } from './store.svelte.ts'
  import { ago, call, pic, plural, size, slotName, type Edit, type FighterUse, type Mod, type PartUse } from './api.ts'
  import { because } from './api.ts'
  import Icon from './Icon.svelte'
  import Switch from './Switch.svelte'
  import Verdict from './Verdict.svelte'
  import Viewer from './ModelPreview.svelte'

  let { m }: { m: Mod } = $props()
  let src = $state.raw<{ fighters: FighterUse[]; parts: PartUse[]; edit: Edit } | null>(null)
  let to = $state<Record<string, number | null>>({})
  let off = $state<string[]>([])
  let odd = $state<Record<string, string>>({})
  let busy = $state(false)
  let naming = $state(false)
  let name = $state('')
  let shown = $state(0)
  let solid = $state(false)

  $effect(() => {
    m.stamp
    call<{ fighters: FighterUse[]; parts: PartUse[]; edit: Edit }>('source', { mod: m.id }).then((s) => {
      src = s
      to = Object.fromEntries(s.fighters.flatMap((f) => (f.skinSlots.length ? f.skinSlots : f.slots).map((c) => { const v = s.edit.moves.find((x) => x.fighter === f.id && x.from === c); return [`${f.id}:${c}`, v ? v.to : c] })))
      off = [...s.edit.off]
    }, () => {})
  })
  const first = $derived(m.fighters.find((f) => f.skinSlots.length))
  type Pic = { src: string; full: string; alt: string }
  const pics = $derived<Pic[]>([
    ...Array.from({ length: m.previews }, (_, i) => ({ src: pic.preview(m, i, 900), full: '', alt: `Picture ${i + 1} from the mod` })),
    ...(first && m.parts.some((p) => p.id === 'portrait') ? first.skinSlots.slice(0, 8).map((c) => ({ src: pic.mod(m, first.id, c, '3,5,1', 900), full: '', alt: `Portrait for ${slotName(c)}` })) : []),
    ...(m.image && !m.previews ? [{ src: m.image, full: '', alt: 'Picture from its GameBanana page' }] : []),
    ...(m.test?.shots ?? []).map((s) => ({ src: pic.shot(s, 900, m.test!.when), full: '', alt: 'From its test launch' })),
  ])
  const built = $derived<Edit>({
    moves: Object.entries(to).filter(([k, v]) => v !== +k.split(':')[1]).map(([k, v]) => ({ fighter: k.split(':')[0], from: +k.split(':')[1], to: v })),
    off: [...off].sort(),
  })
  const flat = (e: Edit) => JSON.stringify([[...e.moves].sort((a, b) => (a.fighter + a.from).localeCompare(b.fighter + b.from)), [...e.off].sort()])
  const changed = $derived(!!src && flat(built) !== flat(src.edit))
  /** The other mod's skin in a slot. */
  const taken = $derived.by(() => {
    const t = new Map<string, string>()
    for (const o of app.on) if (o.id !== m.id) for (const f of o.fighters) for (const c of f.skinSlots) t.set(`${f.id}:${c}`, o.title)
    return t
  })
  const choices = (f: FighterUse) => {
    const mine = new Set(f.skinSlots)
    let extra = 8
    while (taken.has(`${f.id}:${extra}`)) extra++
    return [...new Set([...Array(8).keys(), extra, ...mine, ...Object.entries(to).filter(([k, v]) => k.startsWith(f.id + ':') && v !== null).map(([, v]) => v!)])].sort((a, b) => a - b)
  }
  const doubled = $derived(new Set(Object.entries(to).filter(([k, v], i, a) => v !== null && a.some(([k2, v2], j) => i !== j && v2 === v && k2.split(':')[0] === k.split(':')[0])).map(([k]) => k)))
  async function pick(f: string, from: number, v: string) {
    const k = `${f}:${from}`
    to[k] = v === '' ? null : +v
    odd[k] = (v !== '' && (await call<string | null>('unlike', { fighter: f, from, to: +v }).catch(() => null))) || ''
  }
  async function apply(e: Edit, done: string) {
    busy = true
    const notes = await app.run<string[]>('edit', { mod: m.id, edit: e }, done)
    notes?.forEach((n) => app.toast(n))
    busy = false
  }
  async function rename() { naming = false; if (name.trim() && name.trim() !== m.title) await app.run('rename', { mod: m.id, title: name.trim() }) }
  const fixes: Record<string, string> = { unnest: 'Put its folders right', 'fix-config': 'Repair its config', 'fix-info': 'Repair its info file', 'match-portraits': 'Match portraits to the slot', reinstall: 'Download it again', 'turn-off': 'Turn it off' }
  async function fix(id: string) {
    if (id === 'reinstall') { if (m.gb && m.fileId) await app.run('addFile', { id: m.gb, file: m.fileId, updates: [m.id] }, undefined); else if (m.gb) app.add([`https://gamebanana.com/mods/${m.gb}`]); else app.toast('It didn\'t come from GameBanana, so it has to be downloaded by hand', 'bad'); return }
    const r = await app.run<string>('fix', { fix: id, mods: [m.id], arg: null })
    if (r) app.toast(r, 'good', true)
  }
  const testing = $derived(app.testing.now.includes(m.id) || app.testing.next.includes(m.id))
  const online = $derived({ safe: ['ok', 'Changes looks and sound only'], match: ['note', 'Changes more than looks and sound'], unsafe: ['warn', 'Changes how the game plays'] }[m.online.level] as [string, string])
</script>

<div class="sheet" role="dialog" aria-label={m.title}>
  <div class="bar">
    <Switch on={m.enabled} label={`${m.title} on or off`} change={(v) => app.toggle([m], v)} />
    <span class="dim">{m.enabled ? 'On' : 'Off'}</span>
    <button class="btn bare small shut" aria-label="Close" onclick={() => (app.sheet = null)}><Icon name="close" size={16} /></button>
  </div>
  <div class="scroll body">
    <div class="show">
      {#if solid && first}<Viewer src={pic.model(m, first.id, first.skinSlots[0])} label={`${m.title} in 3D`} />
      {:else if pics.length}<img src={pics[Math.min(shown, pics.length - 1)].src} alt={pics[Math.min(shown, pics.length - 1)].alt} />
      {:else}<p class="dim">It has no pictures{m.fighters.length ? '' : `. ${m.summary}`}.</p>{/if}
    </div>
    {#if pics.length > 1 || first}
      <div class="strip">
        {#if first}<button class="cube" class:on={solid} aria-pressed={solid} onclick={() => (solid = !solid)}>3D</button>{/if}
        {#each pics as p, i}<button class:on={!solid && shown === i} aria-label={p.alt} aria-pressed={!solid && shown === i} onclick={() => { solid = false; shown = i }}><img src={p.src} alt="" loading="lazy" /></button>{/each}
      </div>
    {/if}

    {#if naming}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="field name" bind:value={name} autofocus aria-label="Name" onblur={rename} onkeydown={(e) => { if (e.key === 'Enter') rename(); if (e.key === 'Escape') { e.stopPropagation(); naming = false } }} />
    {:else}
      <h2>{m.title}<button class="pen" aria-label="Rename" title="Rename" onclick={() => { name = m.title; naming = true }}><Icon name="edit" size={16} /></button></h2>
    {/if}
    <p class="dim">{[m.author && `by ${m.author}`, m.version, size(m.size), m.added && `added ${ago(m.added)}`].filter(Boolean).join(', ')}</p>
    <p class="sum">{m.summary}</p>

    <section>
      <div class="line"><Verdict {m} long /><button class="btn small" disabled={testing} title="Starts the game out of sight with only this mod on and plays a match with it" onclick={() => app.run('test', { mods: [m.id] })}><Icon name="play" size={14} fill />{testing ? 'Testing' : m.test ? 'Test again' : 'Test launch'}</button></div>
      {#if m.test}<p class="dim small">{m.testStale ? 'It has changed since its last test launch. ' : ''}{m.test.result === 'ok' ? `The game ran fine with it, ${ago(m.test.when)}.${m.test.detail ? ` ${m.test.detail}` : ''}${m.test.left ? ` ${plural(m.test.left, 'more costume')} in it ${m.test.left === 1 ? "wasn't" : "weren't"} played.` : ''}` : `${m.test.detail} (${ago(m.test.when)})`}</p>{/if}
      {#each m.findings as f (f.id)}
        <div class="find {f.level}">
          <Icon name={f.level} size={17} />
          <div><b>{f.title}</b><p>{f.detail}</p>
            <span>{#if f.fix && fixes[f.fix]}<button class="btn small" onclick={() => fix(f.fix!)}>{fixes[f.fix]}</button>{/if}{#if f.level !== 'broken'}<button class="btn bare small" onclick={() => app.run('hush', { mod: m.id, id: f.id, on: true })}>It's fine</button>{/if}</span></div>
        </div>
      {/each}
      <p class="online {online[0]}"><Icon name={online[0] as any} size={16} /><span><b>{online[1]}</b>{#if m.online.reasons.length} <span class="dim">{because(m.online.reasons)}</span>{/if} <span class="dim">Online, the other players need it too.</span></span></p>
    </section>

    {#if m.update}
      <section class="up"><div class="line"><b>There's a newer version</b><button class="btn small main" onclick={async () => { if (m.update!.ask) app.add([`https://gamebanana.com/mods/${m.gb}`]); else { await app.run('addFile', { id: m.gb, file: m.update!.fileId, updates: [m.id] }); app.go('installs') } }}>{m.update.ask ? 'Pick the file' : 'Update'}</button></div><p class="dim small">{m.update.file}, {size(m.update.size)}, {ago(m.update.date)}. Your slot and part choices carry over.</p></section>
    {/if}

    {#if src && src.fighters.some((f) => f.slots.length) && !m.plugins.length}
      <section>
        <h3>Costume slots</h3>
        {#each src.fighters.filter((f) => f.slots.length) as f (f.id)}
          {#each f.skinSlots.length ? f.skinSlots : f.slots as c (c)}
            {@const k = `${f.id}:${c}`}
            {@const v = to[k]}
            <div class="slot">
              <img src={pic.game(f.id, 0, '2', 64)} alt="" width="30" height="30" />
              <span class="from">{f.name} <b class="num">{slotName(c)}</b></span>
              <Icon name="right" size={15} />
              <select class="field" value={v === null ? '' : String(v)} aria-label={`Slot for ${f.name} ${slotName(c)}`} onchange={(e) => pick(f.id, c, e.currentTarget.value)}>
                {#each choices(f) as t}<option value={String(t)}>{slotName(t)}{t === c ? ' (as made)' : t > 7 ? ' (extra slot)' : ''}{taken.has(`${f.id}:${t}`) ? `, has ${taken.get(`${f.id}:${t}`)}` : ''}</option>{/each}
                <option value="">Leave out</option>
              </select>
            </div>
            {#if doubled.has(k)}<p class="tell">Two of its skins would share this slot. Give each its own.</p>
            {:else if odd[k]}<p class="tell">{odd[k]}</p>
            {:else if v !== null && v !== undefined && taken.has(`${f.id}:${v}`)}<p class="tell">{taken.get(`${f.id}:${v}`)} is on that slot too. Only one of them shows.</p>{/if}
          {/each}
        {/each}
      </section>
    {/if}

    {#if src && src.parts.length > 1 && !m.plugins.length}
      <section>
        <h3>Parts to use</h3>
        <ul>
          {#each src.parts as p (p.id)}
            <li><label><input type="checkbox" checked={!off.includes(p.id)} disabled={!off.includes(p.id) && off.length === src.parts.length - 1} onchange={(e) => (off = e.currentTarget.checked ? off.filter((x) => x !== p.id) : [...off, p.id])} /><span>{p.label}</span><span class="dim num">{plural(p.files, 'file')}, {size(p.size)}</span></label></li>
          {/each}
        </ul>
      </section>
    {/if}
    {#if m.plugins.length}<section><h3>Slots and parts</h3><p class="dim">This mod has its own code, which expects its files where they are. Moving them would break it.</p></section>{/if}

    {#if m.description}<section><h3>From the author</h3><p class="desc read">{m.description}</p></section>{/if}
    <div class="ends">
      <button class="btn small" onclick={() => app.run('folder', { mod: m.id })}><Icon name="folder" size={16} />Open folder</button>
      {#if m.gb}<button class="btn small" onclick={() => app.run('link', { url: `https://gamebanana.com/mods/${m.gb}` })}><Icon name="link" size={16} />GameBanana page</button>{/if}
      <button class="btn small" onclick={() => app.remove([m])}><Icon name="bin" size={16} />Remove</button>
    </div>
  </div>
  {#if changed || m.edited}
    <div class="save">
      {#if changed}<button class="btn main" disabled={busy || doubled.size > 0} onclick={() => apply(built, `Changed ${m.title}`)}>{busy ? 'Changing' : 'Apply changes'}</button><button class="btn bare" onclick={() => { to = Object.fromEntries(Object.keys(to).map((k) => { const v = src!.edit.moves.find((x) => `${x.fighter}:${x.from}` === k); return [k, v ? v.to : +k.split(':')[1]] })); off = [...src!.edit.off]; odd = {} }}>Cancel</button>
      {:else}<p class="dim">You've changed this mod. The author's files are kept.</p><button class="btn small" disabled={busy} onclick={() => apply({ moves: [], off: [] }, `${m.title} is as its author made it`)}>Put it back</button>{/if}
    </div>
  {/if}
</div>

<style>
  .sheet { position: absolute; z-index: 20; inset: 0 0 0 auto; width: min(468px, 100%); display: flex; flex-direction: column; background: var(--bench); border-left: 1px solid #000; box-shadow: -24px 0 40px #0008; animation: in var(--slide); }
  @keyframes in { from { transform: translateX(60px); opacity: 0; } }
  .bar { display: flex; align-items: center; gap: 10px; padding: 12px 12px 12px 22px; }
  .shut { margin-left: auto; }
  .body { flex: 1; padding: 0 22px 26px; }
  .show { display: grid; place-items: center; height: 262px; margin: 0 -22px; background: #110e0b; overflow: hidden; }
  .show img { width: 100%; height: 262px; object-fit: contain; }
  .strip { display: flex; gap: 6px; padding: 8px 0 0; overflow-x: auto; }
  .strip button { flex: none; width: 62px; height: 44px; overflow: hidden; background: #110e0b; border: 2px solid transparent; }
  .strip img { width: 100%; height: 100%; object-fit: cover; }
  .strip button:hover { border-color: #8d7e70; }
  .strip .on { border-color: var(--chalk); }
  .cube { font: italic 850 22px/1 var(--name); text-align: center; }
  h2 { margin: 18px 0 5px; }
  .pen { margin-left: 8px; padding: 4px; vertical-align: 2px; color: var(--dust); }
  .pen:hover { color: var(--chalk); }
  .name { width: 100%; margin: 16px 0 6px; font-weight: 650; }
  .sum { margin-top: 6px; }
  section { margin-top: 18px; padding-top: 16px; border-top: 1px solid var(--shelf); }
  h3 { margin-bottom: 10px; }
  .line { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .small { font-size: 14px; }
  p.small { margin-top: 6px; }
  .find { display: flex; gap: 10px; margin-top: 12px; padding: 10px 12px; background: var(--shelf); border-left: 3px solid var(--dust); }
  .find p { margin-top: 2px; font-size: 14px; color: var(--dust); }
  .find span { display: flex; gap: 6px; margin-top: 8px; }
  .find span:empty { display: none; }
  .find.broken { border-color: var(--p1); }
  .find.broken > :global(svg) { color: #ff8274; }
  .find.warn { border-color: var(--p3); }
  .find.warn > :global(svg) { color: var(--p3); }
  .online { display: flex; gap: 8px; margin-top: 12px; font-size: 14px; }
  .online > :global(svg) { margin-top: 2px; }
  .online.ok > :global(svg) { color: #7fdc9c; }
  .online.warn > :global(svg) { color: var(--p3); }
  .online.broken > :global(svg) { color: #ff8274; }
  .online b { font-weight: 600; }
  .slot { display: flex; align-items: center; gap: 9px; padding: 4px 0; }
  .slot > :global(svg) { color: var(--dust); }
  .from { flex: 1; min-width: 0; }
  .slot select { width: 206px; }
  .tell { margin: 2px 0 8px 39px; font-size: 14px; color: var(--p3); }
  li label { display: flex; align-items: center; gap: 10px; min-height: 34px; cursor: pointer; }
  li label:hover span:first-of-type { text-decoration: underline; text-underline-offset: 3px; }
  li .dim { margin-left: auto; font-size: 14px; }
  input[type='checkbox'] { width: 18px; height: 18px; accent-color: var(--p1); }
  .desc { white-space: pre-wrap; color: var(--dust); overflow-wrap: anywhere; }
  .ends { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 24px; }
  .save { display: flex; align-items: center; gap: 10px; padding: 12px 22px; background: var(--shelf); border-top: 1px solid var(--rail); }
  .save p { margin-right: auto; font-size: 14px; }
</style>
