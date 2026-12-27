<script lang="ts">
  import { app } from '../lib/store.svelte.ts'
  import { ago, call, pic, plural, slotName, type Clash, type Issue } from '../lib/api.ts'
  import { because } from '../lib/api.ts'
  import Icon from '../lib/Icon.svelte'
  import Verdict from '../lib/Verdict.svelte'

  let found = $state.raw<{ result: string; mods: string[]; detail?: string; runs: number; missed?: number } | null>(null)
  let hunting = $state(false)
  const title = (id: string) => app.byId.get(id)?.title ?? id

  type Row = Issue & { own: boolean }
  const rows = $derived<Row[]>([
    ...(app.snap?.issues.map((i) => ({ ...i, own: false })) ?? []),
    ...app.on.flatMap((m) => m.findings.filter((f) => f.level !== 'note').map((f) => ({ ...f, mods: [m.id], own: true }))),
    ...app.on.filter((m) => m.test && !m.testStale && m.test.result !== 'ok').map((m) => ({ id: 'test', level: 'broken' as const, title: 'It failed its test launch', detail: m.test!.detail, files: [], fix: 'turn-off', mods: [m.id], own: true })),
  ])
  const bad = $derived(rows.filter((r) => r.level === 'broken'))
  const off = $derived(rows.filter((r) => r.level === 'warn'))
  const notes = $derived(rows.filter((r) => r.level === 'note'))
  const untested = $derived(app.on.filter((m) => !m.test || m.testStale))
  const unsafe = $derived(app.on.filter((m) => m.online.level !== 'safe'))
  const fixes: Record<string, string> = { unnest: 'Put its folders right', 'fix-config': 'Repair its config', 'fix-info': 'Repair its info file', 'match-portraits': 'Match portraits to the slot', reinstall: 'Download it again', 'turn-off': 'Turn it off', 'close-gap': 'Close the gap', 'reset-arcropolis': 'Reset the loader settings' }

  async function fix(r: Row, arg: string | null = null) {
    if (r.fix === 'reinstall') { app.sheet = r.mods[0]; return }
    const t = await app.run<string>('fix', { fix: r.fix, mods: r.mods, arg })
    if (t) app.toast(t, 'good', r.fix !== 'reset-arcropolis')
  }
  async function hunt() {
    hunting = true
    found = null
    app.hunt = null
    try { found = await call('hunt') } catch (e) { if (String(e) !== 'Stopped') found = { result: 'error', mods: [], detail: String(e), runs: 0 } } finally { hunting = false; app.hunt = null }
  }
  const face = (c: Clash, id: string) => { const m = app.byId.get(id); return m && c.fighter ? pic.mod(m, c.fighter, c.slots[0] ?? 0, '7,1', 300) : null }
</script>

{#snippet list(name: string, v: Row[], level: string)}
  {#if v.length}
    <h2 class="part">{name}</h2>
    <ul>
      {#each v as r (r.id + r.mods.join())}
        <li class={level}>
          <Icon name={r.level} size={20} />
          <div>
            <b>{r.title}</b>
            <p class="who">{#each r.mods.slice(0, 6) as id, i}{i ? ', ' : ''}<button onclick={() => (app.sheet = id)}>{title(id)}</button>{/each}{r.mods.length > 6 ? ` and ${r.mods.length - 6} more` : ''}</p>
            <p class="dim">{r.detail}</p>
          </div>
          <div class="acts">
            {#if r.fix === 'keep-one'}{#each r.mods as id}<button class="btn small" onclick={() => fix(r, id)}>Keep {title(id)}</button>{/each}
            {:else if r.fix && fixes[r.fix]}<button class="btn small" onclick={() => fix(r)}>{fixes[r.fix]}</button>{/if}
            {#if r.own && r.fix !== 'turn-off'}<button class="btn bare small" onclick={() => app.toggle([app.byId.get(r.mods[0])!], false)}>Turn it off</button>{/if}
          </div>
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

<section class="view scroll">
  <div class="top">
    <h1>{app.broken ? `${plural(app.broken, 'problem')} can crash the game` : off.length || app.snap?.clashes.length ? 'Nothing looks broken' : 'Everything checks out'}</h1>
    {#if app.testing.now.length || app.testing.next.length}<button class="btn" onclick={() => app.run('testCancel')}>Stop the tests</button>
    {:else}<button class="btn" disabled={!untested.length || app.running || hunting} title="Each mod gets a match of its own, about half a minute each, out of sight" onclick={() => app.run('test', { mods: untested.map((m) => m.id) })}><Icon name="play" size={14} fill />Test launch {untested.length ? `the ${untested.length} not tested` : 'done for all'}</button>{/if}
    {#if hunting}<button class="btn" onclick={() => app.run('huntStop')}>Stop looking</button>
    {:else}<button class="btn" class:main={!!app.crash || bad.some((b) => b.id === 'test')} disabled={app.running || !app.on.length || app.testing.now.length > 0} title="Plays with every mod on. If that breaks, it halves the set until the mod that does it is left" onclick={hunt}>Test them all together</button>{/if}
  </div>
  {#if !app.snap?.indexed}<p class="dim">Still reading the game's own file list. Some checks come in when that's done.</p>{/if}

  {#if hunting}<div class="hunt"><b>{app.hunt?.text ?? 'Getting ready'}</b><p class="dim">{app.hunt ? `Launch ${app.hunt.run}. ${app.hunt.step ?? ''}` : ''}</p>{#if app.hunt && app.hunt.mods.length < app.on.length}<p class="dim">{app.hunt.mods.map(title).join(', ')}</p>{/if}</div>
  {:else if found}
    <div class="hunt" class:good={found.result === 'ok' && !found.missed}>
      {#if found.result === 'ok'}<b>{found.missed ? 'No crash so far' : `All ${app.on.length} work together`}</b><p class="dim">The game got through {plural(found.runs, 'match', 'matches')} with every mod on.{found.missed ? ` Every mod was played, but ${plural(found.missed, 'costume')} ${found.missed === 1 ? "wasn't" : "weren't"}. Test launch those mods on their own to be sure.` : ''}</p>
      {:else if found.result === 'found'}<b>It's {title(found.mods[0])}</b><p class="dim">{found.detail}</p><button class="btn small" onclick={() => { app.toggle([app.byId.get(found!.mods[0])!], false); found = null }}>Turn it off</button>
      {:else if found.result === 'together'}<b>These break it together, not alone</b><p>{found.mods.map(title).join(', ')}</p><p class="dim">{found.detail}</p>
      {:else if found.result === 'error'}<b>Couldn't finish looking</b><p class="dim">{found.detail}</p>
      {:else}<b>It isn't your mods</b><p class="dim">{found.detail}</p>{/if}
    </div>
  {/if}
  {#if app.testing.now.length}<div class="hunt"><b>Test launching {title(app.testing.now[0])}</b><p class="dim">{[app.testing.step, app.testing.next.length ? `${app.testing.next.length} after it` : ''].filter(Boolean).join('. ')}</p></div>{/if}

  {@render list('Can crash the game', bad, 'broken')}
  {#if app.snap?.clashes.length}
    <h2 class="part">Two mods want the same thing</h2>
    <ul>
      {#each app.snap.clashes as c (c.mods.join() + c.what)}
        <li class="clash">
          <div class="pair">
            {#each c.mods.slice(0, 4) as id, i}
              <button class="side" class:wins={i === 0} onclick={() => { if (i) app.run('win', { winner: id, loser: c.mods[0] }, `${title(id)} wins now`) }} aria-pressed={i === 0} title={i ? `Let ${title(id)} win` : 'This one wins'}>
                {#if face(c, id)}<span class="pic"><img src={face(c, id)} alt="" loading="lazy" /></span>{/if}
                <span><b>{title(id)}</b><span class="dim">{i === 0 ? 'Shows in game' : c.hidden ? 'Hidden completely' : 'Covered here'}</span></span>
              </button>
            {/each}
          </div>
          <div class="acts"><span>{c.what}</span>{#if c.kind === 'costume' && c.fighter}<button class="btn small" onclick={() => { app.go('fighters'); app.fighter = c.fighter }}>Move one to another slot</button>{/if}<button class="btn bare small" onclick={() => app.toggle(c.mods.slice(1).map((i) => app.byId.get(i)!), false)}>Turn the other off</button></div>
        </li>
      {/each}
    </ul>
  {/if}
  {@render list('Will look or sound wrong', off, 'warn')}
  {@render list('Good to know', notes, 'note')}

  <h2 class="part">Playing online</h2>
  <p class="dim">OpenSmash only matches you with players who have exactly the same mods on, skins and their slots included. To meet everyone else, use Play without mods.</p>
  {#if unsafe.length}
    <p class="dim">These change more than looks and sound:</p>
    <ul>{#each unsafe as m (m.id)}<li class="flat"><button onclick={() => (app.sheet = m.id)}><b>{m.title}</b></button><span class="dim">{because(m.online.reasons)}</span></li>{/each}</ul>
  {/if}

  <h2 class="part">Test launches</h2>
  {#if app.mods.length}
    <ul>{#each app.on as m (m.id)}<li class="flat shots"><button onclick={() => (app.sheet = m.id)}><b>{m.title}</b></button><Verdict {m} /><span class="dim">{m.test ? (m.testStale ? 'Changed since its last test' : ago(m.test.when)) : 'Not tested yet'}</span>{#each m.test?.shots.slice(-2) ?? [] as s}<img src={pic.shot(s, 320, m.test!.when)} alt={`${m.title} in its test match`} loading="lazy" />{/each}</li>{/each}</ul>
  {/if}
</section>

<style>
  .view { height: 100%; }
  .part { margin: 30px 0 10px; }
  li { display: flex; align-items: flex-start; gap: 14px; padding: 13px 14px; margin-bottom: 6px; background: var(--bench); border-left: 4px solid var(--rail); }
  li > div:first-of-type { flex: 1; min-width: 0; }
  li.broken { border-color: var(--p1); }
  li.broken > :global(svg) { color: #ff8274; }
  li.warn { border-color: var(--p3); }
  li.warn > :global(svg) { color: var(--p3); }
  li b { font-weight: 650; }
  li p { font-size: 14px; max-width: 78ch; }
  .who button { font-weight: 600; text-decoration: underline; text-underline-offset: 3px; text-decoration-color: #8d7e70; }
  .who button:hover { text-decoration-color: currentColor; }
  .acts { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; max-width: 380px; }
  .clash { flex-wrap: wrap; border-color: var(--p3); }
  .clash .acts { max-width: none; font-size: 14px; }
  .pair { display: flex; flex-wrap: wrap; gap: 8px; }
  .side { display: flex; align-items: center; gap: 12px; padding: 6px 16px 6px 8px; border: 2px solid transparent; background: var(--shelf); }
  .side:hover { border-color: #8d7e70; }
  .side span span { display: block; font-size: 14px; }
  .wins, .wins:hover { border-color: var(--p4); }
  .pic { width: 84px; height: 52px; overflow: hidden; background: #57271f; }
  .pic img { width: 100%; height: 100%; object-fit: cover; object-position: 50% 20%; }
  .side:not(.wins) img { filter: saturate(0.3) brightness(0.7); }
  .hunt { margin: 0 0 16px; padding: 14px 18px; background: var(--shelf); border-left: 4px solid var(--p2); }
  .hunt.good { border-color: var(--p4); }
  .hunt b { font-size: 17px; }
  .hunt .btn { margin-top: 10px; }
  .flat { align-items: center; padding: 9px 14px; border: 0; margin-bottom: 2px; font-size: 14px; }
  .flat b { font-size: 15px; }
  .flat button:hover b { text-decoration: underline; text-underline-offset: 3px; }
  .flat button { min-width: 0; }
  .shots .dim { margin-left: auto; }
  .shots img { width: 108px; height: 61px; object-fit: cover; }
</style>
