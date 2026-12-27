<script lang="ts">
  // one set, drawn on a 20 grid with a 1.8 line
  const paths = {
    search: 'M9 3.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11M13 13l4 4',
    undo: 'M4 8h8.5a4 4 0 0 1 0 8H8M7.5 4.5 4 8l3.5 3.5',
    redo: 'M16 8H7.5a4 4 0 0 0 0 8H12M12.500 4.500 16 8l-3.500 3.500',
    cog: 'M3 6h7M14 6h3M3 14h3M10 14h7M12 3.800v4.400M8 11.800v4.400',
    close: 'M5 5l10 10M15 5 5 15',
    min: 'M5 14h10',
    max: 'M5 5h10v10H5z',
    ok: 'M4 10.500 8.200 15 16 5.500',
    warn: 'M10 3 18 16.500H2zM10 8v4M10 14v.6',
    broken: 'M6.500 2.800h7l4 4v6.400l-4 4h-7l-4-4V6.800zM7.300 7.300l5.400 5.400M12.700 7.300l-5.400 5.400',
    note: 'M10 2.800a7.200 7.200 0 1 0 0 14.400 7.200 7.200 0 0 0 0-14.400M10 9v5M10 6v.6',
    down: 'M10 3v10M5.500 9 10 13.500 14.500 9M4 17h12',
    up: 'M10 16V4M5 9l5-5 5 5',
    play: 'M6 3.500 16 10 6 16.500z',
    pause: 'M7 4v12M13 4v12',
    folder: 'M2.800 15.800V4.200h5l2 2.300h7.400v9.300z',
    bin: 'M4 5.500h12M8 5.500V3.500h4v2M5.500 5.500l.8 11h7.400l.8-11',
    plus: 'M10 4v12M4 10h12',
    left: 'M12.500 4 6.500 10l6 6',
    right: 'M7.500 4l6 6-6 6',
    link: 'M8.500 11.500a3.500 3.500 0 0 0 5 0l2.500-2.500a3.500 3.500 0 0 0-5-5L10 5M11.500 8.500a3.500 3.500 0 0 0-5 0L4 11a3.500 3.500 0 0 0 5 5l1-1',
    list: 'M3 5h14M3 10h14M3 15h14',
    grid: 'M3 3h6v6H3zM11 3h6v6h-6zM3 11h6v6H3zM11 11h6v6h-6z',
    edit: 'M4 16l.8-3.600L13.200 4l2.800 2.800-8.400 8.400z',
    turn: 'M16 10a6 6 0 1 1-2-4.500M14.500 2.500v3.400H11',
    code: 'M7 5 2.500 10 7 15M13 5l4.500 5-4.500 5',
  } as const
  let { name, size = 18, fill = false }: { name: keyof typeof paths; size?: number; fill?: boolean } = $props()
</script>

<svg width={size} height={size} viewBox="0 0 20 20" fill={fill ? 'currentColor' : 'none'} stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={paths[name]} /></svg>

<style>
  svg { flex: none; display: block; }
</style>
