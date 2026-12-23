import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import { fireEvent } from '@solidjs/testing-library'
import WatchPage from '@/features/watch/WatchPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() }, apiFetch: vi.fn() }))

const mockedGet = vi.mocked(api.get)

async function flushPromises(): Promise<void> {
  for (let i = 0; i < 12; i++) await Promise.resolve()
}

function mockAnimePage(): void {
  mockedGet.mockImplementation(async (path: string) => {
    if (path.startsWith('/titles/movie/1')) {
      return {
        title_ref: 'simkl:1',
        type: 'movie',
        simkl_id: '1',
        title: 'Test Anime',
        overview: 'A test overview.',
        year: 2026,
        genres: ['Action'],
        rating: 8.1,
        stale: false,
        seasons: [],
        user_state: { favorited: false, favorite_category_ids: [], progress: null },
      }
    }
    if (path === '/progress') return { items: [], page: 1, limit: 100, has_more: false }
    if (path === '/providers/resolve') {
      return {
        title_ref: 'simkl:1',
        type: 'movie',
        availability: 'playable',
        selected_provider_id: 'anisrc',
        sources: [
          {
            provider_id: 'anisrc',
            priority: 1,
            url: 'https://anisrc.ru/video/test.mp4',
            source_type: 'direct',
            allowed_origins: ['https://anisrc.ru'],
          },
        ],
        where_to_watch: [],
      }
    }
    return { items: [] }
  })
}

describe('WatchPage audio switch visibility', () => {
  beforeEach(() => {
    mockedGet.mockReset()
  })

  it('starts hidden, appears on player hover and hides again on leave', async () => {
    mockAnimePage()
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, { path: '/watch/movie/1' })
    await flushPromises()
    await flushPromises()

    const shell = view.container.querySelector('.fx-player-shell') as HTMLElement | null
    const switcher = view.container.querySelector('.fx-player-audio-switch') as HTMLElement | null
    expect(shell).toBeTruthy()
    expect(switcher).toBeTruthy()
    expect(switcher!.classList.contains('is-visible')).toBe(false)

    fireEvent.pointerEnter(shell!)
    expect(switcher!.classList.contains('is-visible')).toBe(true)

    fireEvent.pointerLeave(shell!)
    expect(switcher!.classList.contains('is-visible')).toBe(false)

    view.unmount()
  })

  it('stays visible while a switch button is focused and hides after blur', async () => {
    mockAnimePage()
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, { path: '/watch/movie/1' })
    await flushPromises()
    await flushPromises()

    const switcher = view.container.querySelector('.fx-player-audio-switch') as HTMLElement
    const button = switcher.querySelector('button') as HTMLButtonElement
    button.focus()
    expect(switcher.classList.contains('is-visible')).toBe(true)

    button.blur()
    expect(switcher.classList.contains('is-visible')).toBe(false)

    view.unmount()
  })
})
