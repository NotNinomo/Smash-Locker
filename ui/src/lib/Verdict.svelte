<script lang="ts">
  import Icon from './Icon.svelte'
  import type { Mod } from './api.ts'
  let { m, long = false }: { m: Mod; long?: boolean } = $props()
  const failed = $derived(m.test && !m.testStale && m.test.result !== 'ok')
  const says = $derived(
    failed ? { icon: 'broken', kind: 'broken', text: 'Failed its test launch' }
    : m.verdict === 'broken' ? { icon: 'broken', kind: 'broken', text: long ? 'Will not work' : 'Broken' }
    : m.verdict === 'warn' ? { icon: 'warn', kind: 'warn', text: m.findings.find((f) => f.level === 'warn')?.title ?? 'Something is off' }
    : m.test && !m.testStale ? { icon: 'ok', kind: 'ok', text: m.test.left ? 'Partly tested' : 'Test passed' }
    : m.testStale ? { icon: 'warn', kind: 'plain', text: 'Needs retesting' }
    : { icon: 'ok', kind: 'plain', text: 'Files look right' },
  )
</script>

<span class={says.kind}><Icon name={says.icon as any} size={16} /><b>{says.text}</b></span>

<style>
  span { display: inline-flex; align-items: center; gap: 7px; min-width: 0; font-size: 14px; }
  b { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ok { color: #7fdc9c; }
  .plain { color: var(--dust); }
  .warn { color: var(--p3); }
  .broken { color: #ff8274; }
</style>
