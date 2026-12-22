import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import HomePage from '@/features/home/HomePage.vue'
import { createUiContext, mountWithVApp } from './ui-helpers'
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
    expect(context.vuetify.theme.global.name.value).toBe(flavor)
    expect(document.documentElement.getAttribute('lang')).toBe(locale)

    const wrapper = await mountWithVApp(HomePage, context)
    await flushPromises()
    await flushPromises()

    expect(wrapper.find(`.v-theme--${flavor}`).exists()).toBe(true)
    expect(wrapper.text()).toContain(primaryText)
    expect(wrapper.text()).not.toContain(otherText)
    expect(wrapper.text()).toContain('Matrix Test')
    expect(wrapper.find('[data-aos]').exists()).toBe(true)

    // Reduced motion: AOS never becomes active and content stays visible.
    reduced = true
    expect(prefersReducedMotion()).toBe(true)
    await initAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(wrapper.text()).toContain('Matrix Test')
    expect(wrapper.find('.animate__animated').exists()).toBe(false)

    // Motion enabled: AOS activates, adds ready class; teardown restores visible, class-free content.
    reduced = false
    await initAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(true)
    teardownAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(wrapper.text()).toContain('Matrix Test')
    expect(wrapper.find('.animate__animated').exists()).toBe(false)

    // Content stays visible when AOS never loads/initializes.
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(wrapper.text()).toContain('Matrix Test')

    wrapper.unmount()
    expect(document.documentElement.getAttribute('lang')).toBe(locale)
    // Switching locale updates html lang through the shared helper.
    const context2 = createUiContext(flavor, other)
    expect(context2.i18n.global.locale.value).toBe(other)
    expect(document.documentElement.getAttribute('lang')).toBe(other)
  })
})
