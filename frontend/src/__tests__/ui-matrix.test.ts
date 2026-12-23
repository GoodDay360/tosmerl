import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import HomePage from '@/features/home/HomePage'
import { createUiContext, mountWithApp } from './ui-helpers'
import type { FlavorKey } from '@/theme'
import en from '@/i18n/locales/en.json'
import km from '@/i18n/locales/km.json'

const aosMock = vi.hoisted(() => ({ init: vi.fn(), refresh: vi.fn(), refreshHard: vi.fn() }))
vi.mock('aos', () => ({ default: aosMock }))
vi.mock('@/lib/http', () => ({
  api: {
    get: vi.fn(async (path: string) => {
      if (path === '/trending') {
        return {
          items: [
            {
              title_ref: 'simkl:1',
              type: 'movie',
              simkl_id: '1',
              title: 'Matrix Test',
              year: 2026,
              genres: ['Action'],
              rating: 8.5,
            },
          ],
          stale: false,
        }
      }
      return { items: [] }
    }),
  },
  apiFetch: vi.fn(),
}))

import { initAos, prefersReducedMotion, teardownAos } from '@/plugins/aos'

let reduced = false

async function flushPromises(): Promise<void> {
  for (let i = 0; i < 10; i++) await Promise.resolve()
}

describe.each(['latte', 'frappe', 'macchiato', 'mocha'] as FlavorKey[])('UI renders in %s flavor', (flavor) => {
  beforeEach(() => {
    reduced = false
    aosMock.init.mockClear()
    aosMock.refresh.mockClear()
    aosMock.refreshHard.mockClear()
    document.documentElement.className = ''
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => ({
        get matches() {
          return reduced
        },
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    )
  })

  afterEach(() => {
    teardownAos()
    vi.unstubAllGlobals()
  })

  it.each([
    ['en', 'km'],
    ['km', 'en'],
  ] as const)('renders both locales (%s first) with html lang, theme, motion on/off', async (locale, other) => {
    const context = createUiContext(flavor, locale)
    const primaryText = locale === 'en' ? 'Trending movies' : km.home.trendingMovies
    const otherText = other === 'en' ? en.home.trendingMovies : km.home.trendingMovies
    expect(context.themes[flavor]).toBeTruthy()
    expect(context.prefs.theme).toBe(flavor)
    expect(context.prefs.resolvedFlavor).toBe(flavor)
    expect(context.prefs.locale).toBe(locale)
    expect(document.documentElement.getAttribute('data-flavor')).toBe(flavor)
    expect(document.documentElement.getAttribute('lang')).toBe(locale)

    const view = mountWithApp(() => createComponent(HomePage, {}), context)
    await flushPromises()
    await flushPromises()

    expect(document.documentElement.getAttribute('data-flavor')).toBe(flavor)
    expect(view.container.textContent).toContain(primaryText)
    expect(view.container.textContent).not.toContain(otherText)
    expect(view.container.textContent).toContain('Matrix Test')
    expect(view.container.querySelector('[data-aos]')).toBeTruthy()

    // Reduced motion: AOS never becomes active and content stays visible.
    reduced = true
    expect(prefersReducedMotion()).toBe(true)
    await initAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(view.container.textContent).toContain('Matrix Test')
    expect(view.container.querySelector('.animate__animated')).toBeNull()

    // Motion enabled: AOS activates, adds ready class; teardown restores visible, class-free content.
    reduced = false
    await initAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(true)
    teardownAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(view.container.textContent).toContain('Matrix Test')
    expect(view.container.querySelector('.animate__animated')).toBeNull()

    // Content stays visible when AOS never loads/initializes.
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(view.container.textContent).toContain('Matrix Test')

    view.unmount()
    expect(document.documentElement.getAttribute('lang')).toBe(locale)
    // Switching locale updates html lang through the shared helper.
    const context2 = createUiContext(flavor, other)
    expect(context2.prefs.locale).toBe(other)
    expect(document.documentElement.getAttribute('lang')).toBe(other)
    expect(document.documentElement.getAttribute('data-flavor')).toBe(flavor)
  })
})
