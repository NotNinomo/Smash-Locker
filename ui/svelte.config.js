import { vitePreprocess } from '@sveltejs/vite-plugin-svelte'
const quiet = ['const_tag_deprecated', 'class_directive_deprecated']
export default { preprocess: vitePreprocess(), onwarn: (w, go) => { if (!quiet.includes(w.code)) go(w) }, compilerOptions: { warningFilter: (w) => !quiet.includes(w.code) } }
