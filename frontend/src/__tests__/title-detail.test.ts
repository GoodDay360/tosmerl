import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import { fireEvent } from '@solidjs/testing-library'
import TitleDetailPage from '@/features/title/TitleDetailPage'
import { api, apiFetch } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'
import en from '@/i18n/locales/en.json'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() }, apiFetch: vi.fn() }))

const mockedGet = vi.mocked(api.get)
const mockedFetch = vi.mocked(apiFetch)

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
    mockedFetch.mockReset()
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

describe('TitleDetailPage manual watched toggle', () => {
  beforeEach(() => {
    mockedGet.mockReset()
    mockedFetch.mockReset()
  })

  function mockMoviePage() {
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/movie/53992') return { ...detail(), stale: false }
      if (path === '/progress') return { items: [], page: 1, limit: 100, has_more: false }
      if (path === '/providers/resolve') {
        return {
          title_ref: 'simkl:53992',
          type: 'movie',
          availability: 'unavailable',
          selected_provider_id: null,
          sources: [],
          where_to_watch: [],
        }
      }
      return { items: [] }
    })
  }

  it('marks a movie watched and unwatched from the title hero', async () => {
    mockMoviePage()
    mockedFetch
      .mockResolvedValueOnce({
        applied: true,
        progress: {
          id: 'p1',
          title_ref: 'simkl:53992',
          type: 'movie',
          season: null,
          episode: null,
          position_seconds: null,
          duration_seconds: null,
          watched: true,
        },
      })
      .mockResolvedValueOnce({
        applied: true,
        progress: {
          id: 'p1',
          title_ref: 'simkl:53992',
          type: 'movie',
          season: null,
          episode: null,
          position_seconds: 0,
          duration_seconds: null,
          watched: false,
        },
      })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(TitleDetailPage, {}), context, { path: '/title/movie/53992' })
    await flushPromises()
    await flushPromises()

    const findToggle = (label: string) =>
      [...view.container.querySelectorAll('button')].find((button) => button.textContent?.includes(label)) as
        HTMLButtonElement | undefined
    const markButton = findToggle(en.watch.notWatched)
    expect(markButton).toBeTruthy()
    fireEvent.click(markButton!)
    await flushPromises()
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:53992',
          type: 'movie',
          season: null,
          episode: null,
          watched: true,
        }),
      }),
    )
    const unmarkButton = findToggle(en.title.watched)
    expect(unmarkButton).toBeTruthy()
    expect(unmarkButton!.getAttribute('aria-pressed')).toBe('true')

    fireEvent.click(unmarkButton!)
    await flushPromises()
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:53992',
          type: 'movie',
          watched: false,
          position_seconds: 0,
          duration_seconds: null,
        }),
      }),
    )
    expect(markButton?.getAttribute('aria-label')).toBe(en.watch.markAsWatched)
    expect(view.container.querySelector('button[aria-label="Mark as watched"]')).toBeTruthy()
    view.unmount()
  })

  it('provides a watched toggle per episode for tv and anime titles', async () => {
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/tv/4242') {
        return {
          ...detail(),
          type: 'tv',
          title_ref: 'simkl:4242',
          simkl_id: '4242',
          stale: false,
          seasons: [{ season: 1, episode_count: 2 }],
        }
      }
      if (path === '/titles/tv/4242/episodes') {
        return {
          items: [
            { season: 1, episode: 1, title: 'Pilot' },
            { season: 1, episode: 2, title: 'Second' },
          ],
          stale: false,
        }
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
    mockedFetch.mockResolvedValueOnce({
      applied: true,
      progress: {
        id: 'p2',
        title_ref: 'simkl:4242',
        type: 'tv',
        season: 1,
        episode: 2,
        position_seconds: null,
        duration_seconds: null,
        watched: true,
      },
    })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(TitleDetailPage, {}), context, { path: '/title/tv/4242' })
    await flushPromises()
    await flushPromises()

    const toggles = [...view.container.querySelectorAll('.fx-episode-watched')] as HTMLButtonElement[]
    expect(toggles).toHaveLength(2)
    expect(toggles[1].getAttribute('aria-label')).toBe(en.watch.markAsWatched)
    fireEvent.click(toggles[1])
    await flushPromises()

    expect(view.location?.pathname).toBe('/title/tv/4242')
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:4242',
          type: 'tv',
          season: 1,
          episode: 2,
          watched: true,
        }),
      }),
    )
    const rows = [...view.container.querySelectorAll('.fx-episode-row')]
    expect(rows[1].textContent).toContain(en.title.watched)
    expect(rows[1].querySelector('.fx-episode-watched')?.getAttribute('aria-label')).toBe(en.watch.markAsUnwatched)
    view.unmount()
  })
})
