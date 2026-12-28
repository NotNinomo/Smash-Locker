<script lang="ts">
  import { open as pickFiles } from '@tauri-apps/plugin-dialog'
  import { app } from '../lib/store.svelte.ts'
  import { ago, pic, plural, size, slotName, type Candidate, type Edit, type Job } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'

  let batching = $state(false)
  let link = $state('')
  /** What was changed on the review cards, by job and candidate. */
  let mine = $state<Record<string, { on: boolean; slots: Record<string, string> }>>({})
  let files = $state<Record<number, number[]>>({})
  let busy = $state<Record<number, boolean>>({})

  const review = $derived(app.jobs.filter((j) => j.stage === 'review' || j.stage === 'pick'))
  const going = $derived(app.jobs.filter((j) => !['review', 'pick', 'done', 'stopped'].includes(j.stage)))
  const done = $derived([...app.jobs.filter((j) => j.stage === 'done')].reverse())
  const k = (j: Job, c: Candidate) => `${j.id}:${c.key}`
  const own = (j: Job, c: Candidate) => mine[k(j, c)] ?? { on: c.on, slots: Object.fromEntries([
    ...c.edit.moves.map((m) => [`${m.fighter}:${m.from}`, m.to === null ? '' : String(m.to)]),
    ...c.taken.map((t) => [`${t.fighter}:${t.slot}`, String(t.suggest)]),
  ]) }
  const change = (j: Job, c: Candidate, v: Partial<{ on: boolean; slots: Record<string, string> }>) => (mine[k(j, c)] = { ...own(j, c), ...v })
  /** Every skin of a candidate, with the slot it is set to go on. */
  const seats = (j: Job, c: Candidate) => c.plugins.length ? [] : c.fighters.flatMap((f) => f.skinSlots.map((s) => { const at = own(j, c).slots[`${f.id}:${s}`]; return { fighter: f.id, name: f.name, from: s, to: at ?? String(s), by: c.taken.find((t) => t.fighter === f.id && t.slot === s) } }))
  function edit(j: Job, c: Candidate): Edit {
    const visible = seats(j, c)
    const moves = visible.filter((s) => s.to !== String(s.from)).map((s) => ({ fighter: s.fighter, from: s.from, to: s.to === '' ? null : +s.to }))
    return { off: c.edit.off, moves: [...c.edit.moves.filter((m) => !visible.some((n) => n.fighter === m.fighter && n.from === m.from)), ...moves] }
  }
  const used = $derived.by(() => { const t = new Map<string, string>(); for (const m of app.on) for (const f of m.fighters) for (const c of f.skinSlots) t.set(`${f.id}:${c}`, m.title); for (const j of review) for (const c of j.candidates) if (own(j, c).on) for (const s of seats(j, c)) if (s.to && !t.has(`${s.fighter}:${s.to}`)) t.set(`${s.fighter}:${s.to}`, c.title); return t })
  async function install(j: Job) {
    if (busy[j.id]) return
    busy[j.id] = true
    const n = await app.run<string[]>('install', { id: j.id, choices: j.candidates.map((c) => ({ key: c.key, on: own(j, c).on, enable: c.enable, edit: edit(j, c) })) })
    busy[j.id] = false
    if (n) app.toast(n.length === 1 ? `Installed ${j.candidates.find((c) => own(j, c).on)?.title ?? j.title}` : `Installed ${n.length} mods`, 'good', true)
  }
  const ready = $derived(review.filter((j) => j.stage === 'review' && j.candidates.some((c) => own(j, c).on)))
  async function all() {
    if (batching) return
    batching = true
    const ids = ready.map((j) => j.id)
    try {
      for (const id of ids) {
        const job = ready.find((j) => j.id === id)
        if (job) await install(job)
      }
    } finally { batching = false }
  }
  const flip = (j: Job, id: number) => { const v = files[j.id] ?? []; files[j.id] = v.includes(id) ? v.filter((x) => x !== id) : [...v, id] }
  async function choose(folder: boolean) {
    const p = await pickFiles(folder ? { directory: true, multiple: true, title: 'Mod folders' } : { multiple: true, title: 'Mods to install', filters: [{ name: 'Mods', extensions: ['zip', '7z', 'rar', 'wsmodpack'] }] })
    if (p) app.add([p].flat())
  }
  const says: Record<string, string> = { look: 'Looking it up', looking: 'Looking it up', queued: 'Waiting its turn', download: 'Downloading', paused: 'Paused', wait: 'Waiting to unpack', unpack: 'Unpacking', check: 'Checking its files', install: 'Installing', failed: 'Failed' }
  const verdicts = { ok: 'Files look right', warn: 'Something may look off', broken: 'Will not work' }
</script>

<section class="view scroll">
  <div class="top">
    <h1>Installs</h1>
    <form onsubmit={(e) => { e.preventDefault(); if (link.trim()) { app.add(link.trim().split(/\s+/)); link = '' } }}><input class="field" data-find placeholder="GameBanana links or a share code" aria-label="GameBanana links or a share code" bind:value={link} /><button class="btn" disabled={!link.trim()}>Add</button></form>
    <button class="btn" onclick={() => choose(false)}><Icon name="plus" size={16} />Archives</button>
    <button class="btn" onclick={() => choose(true)}><Icon name="folder" size={16} />Folders</button>
  </div>

  {#if !app.jobs.length}
    <div class="none"><h2>Drop mods anywhere on this window</h2><p class="dim">Add ZIP, 7Z or RAR archives, folders, or paste GameBanana links. Each mod is checked separately.</p></div>
  {/if}

  {#if review.length}
    <div class="part"><h2>Needs a choice</h2>{#if ready.length > 1}<button class="btn main" disabled={batching || Object.values(busy).some(Boolean)} onclick={all}>{batching ? 'Installing…' : `Install all ${ready.length}`}</button>{/if}</div>
    {#each review as j (j.id)}
      <article>
        <header><h3>{j.title}</h3>{#if j.author}<span class="dim">by {j.author}</span>{/if}<button class="btn bare small" onclick={() => app.run('act', { id: j.id, what: 'drop' })}>Don't install</button></header>
        {#if j.error}<p class="tell bad">{j.error}</p>{/if}
        {#if j.stage === 'pick'}
          <p class="dim">Its page has {j.files.length} files. Pick what you want.</p>
          {#each j.files as f (f.id)}<label class="file"><input type="checkbox" checked={(files[j.id] ?? []).includes(f.id)} onchange={() => flip(j, f.id)} /><span><b>{f.description || f.name}</b><span class="dim num">{f.name}, {size(f.size)}, {ago(f.date)}</span></span></label>{/each}
          <button class="btn main act" disabled={!files[j.id]?.length} onclick={() => app.run('pick', { id: j.id, files: files[j.id] })}>Download {files[j.id]?.length ? plural(files[j.id].length, 'file') : ''}</button>
        {:else}
          <ul>
            {#each j.candidates as c (c.key)}
              {@const o = own(j, c)}
              {@const f = c.fighters.find((x) => x.skinSlots.length)}
              <li class:off={!o.on}>
                <label class="face"><input type="checkbox" checked={o.on} aria-label={`Install ${c.title}`} onchange={(e) => change(j, c, { on: e.currentTarget.checked })} /><img src={f ? pic.face(j.id, c.key, f.id, f.skinSlots[0], '7,1', 360) : c.previews ? pic.fresh(j.id, c.key, 0, 360) : j.image ?? ''} alt="" class:gone={!f && !c.previews && !j.image} /></label>
                <div>
                  <b>{c.title}</b>
                  <p class="dim">{c.summary}, {size(c.size)}{c.replaces ? '. Takes the place of the one you have' : ''}{c.insteadOf !== null ? `. Another version of ${j.candidates.find((x) => x.key === c.insteadOf)?.title}` : ''}</p>
                  <p class="v {c.verdict}"><Icon name={c.verdict === 'ok' ? 'ok' : c.verdict} size={15} />{verdicts[c.verdict]}</p>
                  {#each c.findings.filter((x) => x.level !== 'note') as x (x.id)}<p class="tell" class:bad={x.level === 'broken'}><b>{x.title}.</b> {x.detail}</p>{/each}
                  {#if o.on}{#each seats(j, c) as s (s.fighter + s.from)}
                    <div class="seat"><img src={pic.game(s.fighter, 0, '2', 64)} alt="" width="26" height="26" /><span>{s.name} {slotName(s.from)}</span><Icon name="right" size={14} />
                      <select class="field" aria-label={`Slot for ${s.name} ${slotName(s.from)}`} value={s.to} onchange={(e) => change(j, c, { slots: { ...o.slots, [`${s.fighter}:${s.from}`]: e.currentTarget.value } })}>
                        {#each [...new Set([0, 1, 2, 3, 4, 5, 6, 7, s.from, +(s.to || s.from), +(s.by?.suggest ?? 8), 8])].sort((a, b) => a - b) as t}{@const who = used.get(`${s.fighter}:${t}`)}<option value={String(t)}>{slotName(t)}{who && who !== c.title ? `, has ${who}` : t > 7 ? ' (extra slot)' : t === s.from ? ' (as made)' : ''}</option>{/each}
                        <option value="">Leave out</option>
                      </select>
                      {#if s.by && s.to === String(s.by.suggest)}<span class="dim">{slotName(s.from)} has {s.by.title}</span>{/if}
                    </div>
                  {/each}{/if}
                </div>
              </li>
            {/each}
          </ul>
          <button class="btn main act" disabled={batching || busy[j.id] || !j.candidates.some((c) => own(j, c).on)} onclick={() => install(j)}>{busy[j.id] ? 'Installing' : j.candidates.filter((c) => own(j, c).on).every((c) => c.verdict === 'broken') ? 'Install anyway, turned off' : `Install ${j.candidates.length > 1 ? j.candidates.filter((c) => own(j, c).on).length : ''}`}</button>
        {/if}
      </article>
    {/each}
  {/if}

  {#if going.length}
    <div class="part"><h2>Queue</h2></div>
    {#each going as j (j.id)}
      <div class="job" class:failed={j.stage === 'failed'}>
        <div class="bar" class:run={!j.total && !['failed', 'paused', 'queued'].includes(j.stage)} style:--at={j.total ? Math.min(1, j.got / j.total) : 0}></div>
        <b>{j.title}</b>
        <span class="dim num">{#if j.error}{j.error}{:else}{says[j.stage] ?? j.stage}{#if j.stage === 'download' && j.total}{' '}{size(j.got)} of {size(j.total)}{j.speed ? `, ${size(j.speed)}/s` : ''}{/if}{/if}</span>
        {#if j.stage === 'download' || j.stage === 'queued'}<button class="btn bare small" aria-label="Pause" title="Pause" onclick={() => app.run('act', { id: j.id, what: 'pause' })}><Icon name="pause" size={16} /></button>{/if}
        {#if j.stage === 'paused'}<button class="btn bare small" aria-label="Resume download" title="Resume download" onclick={() => app.run('act', { id: j.id, what: 'resume' })}><Icon name="play" size={16} /></button>{/if}
        {#if j.stage === 'failed'}<button class="btn small" onclick={() => app.run('act', { id: j.id, what: 'retry' })}><Icon name="turn" size={15} />Try again</button>{/if}
        <button class="btn bare small" disabled={j.stage === 'install'} aria-label={`Cancel ${j.title}`} title={j.stage === 'install' ? 'Finishing installation' : 'Cancel'} onclick={() => app.run('act', { id: j.id, what: 'cancel' })}><Icon name="close" size={16} /></button>
      </div>
    {/each}
  {/if}

  {#if done.length}
    <div class="part"><h2>Done</h2><button class="btn bare small" onclick={() => app.run('clearDone')}>Clear</button></div>
    {#each done as j (j.id)}
      {#each j.installed as id (id)}{@const m = app.byId.get(id)}<div class="job"><Icon name="ok" /><b>{m?.title ?? id}</b><span class="dim">{app.testing.now.includes(id) ? 'Testing' : app.testing.next.includes(id) ? 'Waiting for test' : m?.testStale ? 'Changed since last test' : m?.test ? (m.test.result !== 'ok' ? 'Test failed' : m.test.left ? 'Partly tested' : 'Test passed') : m?.summary ?? 'Removed'}</span>{#if m}<button class="btn small" onclick={() => (app.sheet = id)}>Open</button>{/if}</div>{/each}
    {/each}
  {/if}
</section>

<style>
  .view { height: 100%; }
  form { display: flex; gap: 6px; }
  form input { width: 270px; }
  .none { max-width: 620px; padding: 40px 0; }
  .none p { margin-top: 10px; font-size: 16px; }
  .part { display: flex; align-items: center; gap: 14px; margin: 26px 0 10px; }
  .part:first-of-type { margin-top: 0; }
  article { margin-bottom: 14px; padding: 16px 18px 18px; background: var(--bench); border-left: 4px solid var(--p3); }
  article header { display: flex; align-items: baseline; gap: 10px; margin-bottom: 8px; }
  article header .btn { margin-left: auto; }
  h3 { font-size: 26px; }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(430px, 1fr)); gap: 6px 26px; }
  li { display: grid; grid-template-columns: 150px minmax(0, 1fr); gap: 18px; padding: 12px 0; border-top: 1px solid var(--shelf); align-items: start; }
  .face { position: relative; display: block; height: 100px; margin-left: 8px; overflow: hidden; background: #57271f; transform: skewX(var(--lean)); cursor: pointer; }
  .face img { width: 116%; max-width: none; height: 100%; margin-left: -8%; object-fit: cover; object-position: 50% 16%; transform: skewX(calc(var(--lean) * -1)); }
  .gone { visibility: hidden; }
  .face input { position: absolute; z-index: 1; left: 10px; top: 8px; transform: skewX(calc(var(--lean) * -1)); }
  input[type='checkbox'] { width: 20px; height: 20px; accent-color: var(--p1); }
  .off { opacity: 0.6; }
  .off .face { background: var(--shelf); }
  li b { font-weight: 650; }
  li p { font-size: 14px; }
  .v { display: flex; align-items: center; gap: 6px; margin-top: 3px; color: var(--dust); }
  .v.warn, .tell { color: var(--p3); }
  .v.broken, .tell.bad { color: #ff8274; }
  .tell { margin-top: 5px; }
  .seat { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-top: 8px; font-size: 14px; }
  .seat select { width: 170px; min-height: 30px; font-size: 14px; }
  .act { margin-top: 12px; }
  .file { display: flex; align-items: center; gap: 12px; padding: 8px 0; cursor: pointer; }
  .file b, .file span span { display: block; }
  .job { position: relative; display: flex; align-items: center; gap: 12px; min-height: 48px; margin: 0 -10px; padding: 4px 10px; border-top: 1px solid var(--shelf); }
  .job b { font-weight: 650; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 120px; }
  .job span { flex: 1; font-size: 14px; }
  .job > :global(svg) { color: #7fdc9c; }
  .failed span { color: #ff8274; }
  .bar { position: absolute; inset: auto 10px 0; height: 3px; overflow: hidden; }
  .bar::before { content: ''; position: absolute; inset: 0; background: var(--p1); transform-origin: 0 0; transform: scaleX(var(--at)); transition: transform 160ms linear; }
  .run::before { transform: none; width: 26%; animation: to 1.100s ease-in-out infinite alternate; }
  @keyframes to { to { left: 74%; } from { left: 0; } }
</style>
