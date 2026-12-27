<script lang="ts">
  let { on, label, change, disabled = false }: { on: boolean; label: string; change: (v: boolean) => void; disabled?: boolean } = $props()
</script>

<button class="switch" class:on role="switch" aria-checked={on} aria-label={label} title={label} {disabled} onclick={(e) => { e.stopPropagation(); change(!on) }}><i></i></button>

<style>
  .switch { flex: none; width: 46px; height: 24px; padding: 3px; background: var(--floor); border: 1px solid #5d5043; border-radius: 3px; transform: skewX(var(--lean)); transition: background var(--quick), border-color var(--quick); }
  i { display: block; width: 17px; height: 16px; background: #8d7e70; border-radius: 1px; transition: transform var(--quick), background var(--quick); }
  .on { background: #1d5a35; border-color: var(--p4); }
  .on i { transform: translateX(21px); background: #d9f5e1; }
</style>
