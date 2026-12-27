import { svelte } from '@sveltejs/vite-plugin-svelte'
export default { plugins: [svelte()], server: { port: 5199, strictPort: true }, build: { target: 'esnext', chunkSizeWarningLimit: 1500 } }
