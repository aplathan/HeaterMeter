import { readFileSync, renameSync, copyFileSync } from 'node:fs'
import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// The public web site (crates/hm-site): same components, its own page.
const target = process.env.HM_SITE ?? 'http://127.0.0.1:8080'

export default defineConfig({
  plugins: [
    svelte(),
    {
      name: 'fonts-license',
      generateBundle() {
        const read = (f: string) => readFileSync(`node_modules/@fontsource/${f}/LICENSE`, 'utf8')
        this.emitFile({ type: 'asset', fileName: 'fonts-license.txt', source: ['baloo-2', 'm-plus-rounded-1c'].map(read).join('\n\n') })
      },
    },
    { name: 'index', closeBundle: () => {
      renameSync('dist-site/site.html', 'dist-site/index.html')
      // the picture of a pasted link, at a fixed address
      copyFileSync('src/site/preview.png', 'dist-site/preview.png')
    } },
  ],
  server: { proxy: { '/api': target } },
  build: { outDir: 'dist-site', emptyOutDir: true, target: 'es2020', rollupOptions: { input: 'site.html' } },
})
