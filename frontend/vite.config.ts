import { defineConfig, type Plugin } from 'vite'
import vue from '@vitejs/plugin-vue'
import vuetify from 'vite-plugin-vuetify'
import tailwindcss from '@tailwindcss/vite'
import webfontDownload from 'vite-plugin-webfont-dl'
import { createHash } from 'node:crypto'
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, sep } from 'node:path'
import { fileURLToPath, URL } from 'node:url'

const rootDir = fileURLToPath(new URL('.', import.meta.url))

function listDistFiles(dir: string, prefix = ''): string[] {
  const files: string[] = []
  for (const entry of readdirSync(dir).sort()) {
    const full = join(dir, entry)
    const stat = statSync(full)
    const rel = prefix ? `${prefix}/${entry}` : entry
    if (stat.isDirectory()) files.push(...listDistFiles(full, rel))
    else if (stat.isFile()) files.push(rel.split(sep).join('/'))
  }
  return files
}

function serviceWorkerPlugin(): Plugin {
  return {
    name: 'tosmerl-service-worker',
    apply: 'build',
    closeBundle() {
      const dist = join(rootDir, 'dist')
      const template = readFileSync(join(rootDir, 'scripts/service-worker.js'), 'utf8')
      const files = listDistFiles(dist).filter(
        (file) => file !== 'sw.js' && file !== 'og-image.png' && !file.endsWith('.map'),
      )
      const hash = createHash('sha256')
      for (const file of files) {
        hash.update(file)
        hash.update(readFileSync(join(dist, file)))
      }
      const buildId = hash.digest('hex').slice(0, 12)
      const urls = files.map((file) => `/${file}`)
      const output = template
        .replaceAll('__TOSMERL_PRECACHE_URLS__', JSON.stringify(urls))
        .replaceAll('__TOSMERL_BUILD_ID__', JSON.stringify(buildId))
      writeFileSync(join(dist, 'sw.js'), output)
    },
  }
}

export default defineConfig({
  plugins: [
    vue(),
    vuetify({ autoImport: true }),
    tailwindcss(),
    webfontDownload(
      [
        'https://fonts.googleapis.com/css2?family=Noto+Sans:wght@400;500;700&family=Noto+Sans+Khmer:wght@400;500;700&display=swap',
      ],
      { injectAsStyleTag: false, async: false },
    ),
    serviceWorkerPlugin(),
  ],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    strictPort: true,
  },
})
