<script lang="ts">
  let { src, label }: { src: string; label: string } = $props()
  const viewer = import('./Viewer.svelte')
</script>

{#await viewer}
  <p class="dim" role="status">Loading 3D viewer…</p>
{:then module}
  <module.default {src} {label} />
{:catch}
  <p class="dim" role="alert">Couldn’t load the 3D viewer. Reopen the preview to try again.</p>
{/await}
