import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

const DEPRECATED = new Set(['action_deprecated', 'class_directive_deprecated', 'const_tag_deprecated']);

// vitePreprocess lets us use `<script lang="ts">` in .svelte files. It
// pipes TS through Vite's esbuild for transpilation; svelte-check
// handles the actual type-checking against tsconfig.json.
export default {
  preprocess: vitePreprocess(),
  compilerOptions: { warningFilter: (warning: { code: string }) => !DEPRECATED.has(warning.code) },
};
