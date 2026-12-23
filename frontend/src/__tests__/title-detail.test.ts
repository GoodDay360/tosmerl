import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import { fireEvent } from '@solidjs/testing-library'
import TitleDetailPage from '@/features/title/TitleDetailPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'
import en from '@/i18n/locales/en.json'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() }, apiFetch: vi.fn() }))

const mockedGet = vi.mocked(api.get)

async function flushPromises(): Promise<void> {
  for (let i = 0; i < 10; i++) await Promise.resolve()
}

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
    const view = mountWithApp(() => createComponent(TitleDetailPage, {}), context, { path: '/title/movie/53992' })
    await flushPromises()
    await flushPromises()
    expect(view.container.textContent).toContain(en.common.staleData)
    expect(view.container.textContent).toContain(en.title.whereToWatch)
    const link = [...view.container.querySelectorAll('a')].find((a) => a.textContent?.includes('Netflix'))
    expect(link?.getAttribute('href')).toBe('https://www.netflix.com/title/1')
    expect(view.container.textContent).toContain('Personal Library')
    view.unmount()
  })

  it('shows the stale-data note only once when both detail and episodes are stale', async () => {
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/tv/4242') {
        return { ...detail(), type: 'tv', title_ref: 'simkl:4242', simkl_id: '4242', stale: true }
      }
      if (path === '/titles/tv/4242/episodes') {
        return { items: [{ season: 1, episode: 1, title: 'Pilot' }], stale: true }
      }
      if (path === '/progress') return { items: [], page: 1, limit: 100, has_more: false }
      if (path === '/providers/resolve') {
        return {
          title_ref: 'simkl:4242',
          type: 'tv',
          availability: 'unavailable',
          selected_provider_id: null,
          sources: [],
          where_to_watch: [],
        }
      }
      return { items: [] }
    })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(TitleDetailPage, {}), context, { path: '/title/tv/4242' })
    await flushPromises()
    await flushPromises()
    const occurrences = view.container.textContent!.split(en.common.staleData).length - 1
    expect(occurrences).toBe(1)
    view.unmount()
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
    const view = mountWithApp(() => createComponent(TitleDetailPage, {}), context, { path: '/title/movie/53992' })
    await flushPromises()
    await flushPromises()
    expect(view.container.querySelectorAll('.fx-provider-chip')).toHaveLength(0)
    expect(view.container.textContent).not.toContain('Available on')
    const primary = view.container.querySelector('.fx-cta-primary')
    expect(primary).toBeTruthy()
    fireEvent.click(primary!)
    await flushPromises()
    expect(view.location?.pathname).toBe('/watch/movie/53992')
    expect(view.location?.query.provider).toBeUndefined()
    view.unmount()
  })
})
