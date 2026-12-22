import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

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
if (failures.length) {
  console.error('verify-dist failed:\n' + failures.join('\n'))
  process.exit(1)
}
console.log('verify-dist ok: no external font URLs, no inline styles, CSP nonce meta present')
