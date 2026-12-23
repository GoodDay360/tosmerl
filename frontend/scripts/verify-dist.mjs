import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { join, resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { spawnSync } from 'node:child_process'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const dist = join(root, 'dist')
const forbidden = [/fonts\.googleapis\.com/i, /fonts\.gstatic\.com/i]
const failures = []

function walk(dir) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry)
    const stat = statSync(full)
    if (stat.isDirectory()) walk(full)
    else if (/\.(html|css|js)$/.test(entry)) {
      const text = readFileSync(full, 'utf8')
      for (const re of forbidden) {
        if (re.test(text)) failures.push(`${full}: matches ${re}`)
      }
    }
  }
}

walk(dist)
const index = readFileSync(join(dist, 'index.html'), 'utf8')
if (/<style[^>]*>/.test(index)) failures.push('dist/index.html contains an inline <style> tag (requires CSP nonce)')
if (!index.includes('name="csp-nonce"')) failures.push('dist/index.html is missing the csp-nonce meta tag')
if (!index.includes('/theme-boot.js')) failures.push('dist/index.html is missing theme-boot.js')
if (!/<link[^>]+rel="manifest"[^>]+href="\/manifest\.webmanifest"/.test(index)) {
  failures.push('dist/index.html is missing the web app manifest link')
}
if (/<script(?![^>]*\bsrc=)[^>]*>/i.test(index)) {
  failures.push('dist/index.html contains an inline <script> tag (blocked by script-src self)')
}

const manifestPath = join(dist, 'manifest.webmanifest')
if (!existsSync(manifestPath)) {
  failures.push('dist/manifest.webmanifest is missing')
} else {
  try {
    const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'))
    if (manifest.name !== 'TosMerl' || manifest.short_name !== 'TosMerl') {
      failures.push('manifest.webmanifest must define name and short_name as TosMerl')
    }
    if (manifest.start_url !== '/' || manifest.scope !== '/') {
      failures.push('manifest.webmanifest must use start_url and scope "/"')
    }
    if (manifest.display !== 'standalone') failures.push('manifest.webmanifest display must be standalone')
    const icons = Array.isArray(manifest.icons) ? manifest.icons : []
    const has192 = icons.some((icon) => icon.sizes === '192x192' && icon.type === 'image/png')
    const has512 = icons.some((icon) => icon.sizes === '512x512' && icon.type === 'image/png')
    const hasMaskable = icons.some(
      (icon) => icon.sizes === '512x512' && icon.type === 'image/png' && String(icon.purpose).includes('maskable'),
    )
    if (!has192 || !has512) failures.push('manifest.webmanifest needs 192x192 and 512x512 PNG icons')
    if (!hasMaskable) failures.push('manifest.webmanifest needs a 512x512 maskable PNG icon')
    for (const icon of icons) {
      const iconPath = join(dist, String(icon.src).replace(/^\/+/, ''))
      if (!existsSync(iconPath)) failures.push(`manifest.webmanifest icon is missing from dist: ${icon.src}`)
    }
  } catch (error) {
    failures.push(`dist/manifest.webmanifest is not valid JSON: ${error.message}`)
  }
}
if (!existsSync(join(dist, 'icons', 'apple-touch-icon.png'))) {
  failures.push('dist/icons/apple-touch-icon.png is missing')
}

const swPath = join(dist, 'sw.js')
if (!existsSync(swPath)) {
  failures.push('dist/sw.js is missing')
} else {
  const sw = readFileSync(swPath, 'utf8')
  if (sw.includes('__TOSMERL_')) failures.push('dist/sw.js has unreplaced build placeholders')
  if (!sw.includes('"/index.html"')) failures.push('dist/sw.js is missing the index.html precache entry')
  if (!sw.includes('tosmerl-precache-')) failures.push('dist/sw.js is missing the cache prefix')
  const check = spawnSync(process.execPath, ['--check', swPath], { encoding: 'utf8' })
  if (check.status !== 0) failures.push(`dist/sw.js has a syntax error: ${check.stderr.trim()}`)
}

if (failures.length) {
  console.error('verify-dist failed:\n' + failures.join('\n'))
  process.exit(1)
}
console.log(
  'verify-dist ok: no external font URLs, no inline styles or scripts, CSP nonce, manifest and service worker present',
)
