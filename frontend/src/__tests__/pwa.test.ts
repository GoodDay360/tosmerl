import { describe, expect, it } from 'vitest'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const publicDir = path.join(root, 'public')
const manifest = JSON.parse(fs.readFileSync(path.join(publicDir, 'manifest.webmanifest'), 'utf8')) as {
  name: string
  short_name: string
  start_url: string
  scope: string
  display: string
  theme_color: string
  background_color: string
  icons: { src: string; sizes: string; type: string; purpose?: string }[]
}
const indexHtml = fs.readFileSync(path.join(root, 'index.html'), 'utf8')
const swTemplate = fs.readFileSync(path.join(root, 'scripts', 'service-worker.js'), 'utf8')

function pngSize(file: string): { width: number; height: number } {
  const bytes = fs.readFileSync(file)
  expect(bytes.subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) }
}

describe('PWA shell assets', () => {
  it('defines an installable standalone manifest with local PNG icons', () => {
    expect(manifest.name).toBe('TosMerl')
    expect(manifest.short_name).toBe('TosMerl')
    expect(manifest.start_url).toBe('/')
    expect(manifest.scope).toBe('/')
    expect(manifest.display).toBe('standalone')
    expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/i)
    expect(manifest.background_color).toMatch(/^#[0-9a-f]{6}$/i)

    const sizes = new Set<string>()
    for (const icon of manifest.icons) {
      expect(icon.src.startsWith('/')).toBe(true)
      const file = path.join(publicDir, icon.src)
      expect(fs.existsSync(file)).toBe(true)
      if (icon.type === 'image/png') {
        const actual = pngSize(file)
        expect(`${actual.width}x${actual.height}`).toBe(icon.sizes)
        if (icon.purpose?.includes('maskable')) sizes.add('maskable')
        else sizes.add(icon.sizes)
      }
    }
    expect(sizes.has('192x192')).toBe(true)
    expect(sizes.has('512x512')).toBe(true)
    expect(sizes.has('maskable')).toBe(true)
  })

  it('links the manifest, theme color and Apple touch icon without inline scripts', () => {
    expect(indexHtml).toContain('rel="manifest" href="/manifest.webmanifest"')
    expect(indexHtml).toContain('name="theme-color"')
    expect(indexHtml).toContain('rel="apple-touch-icon" href="/icons/apple-touch-icon.png"')
    expect(fs.existsSync(path.join(publicDir, 'icons', 'apple-touch-icon.png'))).toBe(true)
    expect(/<script(?![^>]*\bsrc=)[^>]*>/i.test(indexHtml)).toBe(false)
  })

  it('keeps the service worker away from API and cross-origin requests', () => {
    expect(swTemplate).toContain('__TOSMERL_PRECACHE_URLS__')
    expect(swTemplate).toContain('__TOSMERL_BUILD_ID__')
    expect(swTemplate).toContain("url.pathname.startsWith('/api/')")
    expect(swTemplate).toContain('url.origin !== self.location.origin')
    expect(swTemplate).toContain("request.headers.has('range')")
    expect(swTemplate).toContain('self.skipWaiting()')
    expect(swTemplate).toContain('clients.claim()')
  })
})
