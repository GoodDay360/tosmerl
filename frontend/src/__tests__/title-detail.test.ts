import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import TitleDetailPage from '@/features/title/TitleDetailPage.vue'
import { api } from '@/lib/http'
import { createUiContext, mountWithVApp } from './ui-helpers'
import en from '@/i18n/locales/en.json'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() }, apiFetch: vi.fn() }))

const mockedGet = vi.mocked(api.get)

function detail() {
  return {
    title_ref: 'simkl:53992',
    type: 'movie',
    simkl_id: '53992',
    title: 'Test Movie',
    overview: 'A test overview.',
    year: 2026,
    genres: ['Action'],
    rating: 8.1,
    stale: true,
    seasons: [],
    user_state: { favorited: false, favorite_category_ids: [], progress: null },
  }
}

describe('TitleDetailPage provider resolution and stale state', () => {
  beforeEach(() => {
    mockedGet.mockReset()
  })

  it('renders where_to_watch links and the stale-data note', async () => {
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/movie/53992') return detail()
      if (path === '/progress') return { items: [], page: 1, limit: 100, has_more: false }
      if (path === '/providers/resolve') {
        return {
          title_ref: 'simkl:53992',
          type: 'movie',
          null: undefined,
          availability: 'where_to_watch',
          selected_provider_id: null,
          sources: [],
          where_to_watch: [
            { name: 'Netflix', url: 'https://www.netflix.com/title/1', source: 'provider_mapping' },
            { name: 'Personal Library', url: '/library/test.mp4', source: 'provider_mapping' },
          ],
        }
      }
      return { items: [] }
    })
    const context = createUiContext('mocha', 'en')
    const wrapper = await mountWithVApp(TitleDetailPage, context, {}, '/title/movie/53992')
    await flushPromises()
    await flushPromises()
    expect(wrapper.text()).toContain(en.common.staleData)
    expect(wrapper.text()).toContain(en.title.whereToWatch)
    const link = wrapper.findAll('a').find((a) => a.text().includes('Netflix'))
    expect(link?.attributes('href')).toBe('https://www.netflix.com/title/1')
    expect(wrapper.text()).toContain('Personal Library')
  })

  it('does not render an available-on provider tray and the primary CTA opens watch', async () => {
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/movie/53992') return { ...detail(), stale: false }
      if (path === '/progress') return { items: [], page: 1, limit: 100, has_more: false }
      if (path === '/providers/resolve') {
        return {
          title_ref: 'simkl:53992',
          type: 'movie',
          availability: 'playable',
          selected_provider_id: 'framextv',
          sources: [
            { provider_id: 'framextv', priority: 10, url: 'https://framextv.app/embed/603', source_type: 'direct' },
            {
              provider_id: 'youtube',
              priority: 20,
              url: 'https://www.youtube-nocookie.com/embed/abcdefghijk',
              source_type: 'direct',
            },
          ],
          where_to_watch: [],
        }
      }
      return { items: [] }
    })
    const context = createUiContext('mocha', 'en')
    const wrapper = await mountWithVApp(TitleDetailPage, context, {}, '/title/movie/53992')
    await flushPromises()
    await flushPromises()
    expect(wrapper.findAll('.fx-provider-chip')).toHaveLength(0)
    expect(wrapper.text()).not.toContain('Available on')
    const primary = wrapper.find('.fx-cta-primary')
    expect(primary.exists()).toBe(true)
    await primary.trigger('click')
    await flushPromises()
    expect(context.router.currentRoute.value.name).toBe('watch')
    expect(context.router.currentRoute.value.query.provider).toBeUndefined()
  })
})
