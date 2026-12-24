import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import { fireEvent } from '@solidjs/testing-library'
import WatchPage from '@/features/watch/WatchPage'
import { api, apiFetch } from '@/lib/http'
import { resetProviderRegistry } from '@/providers/adapters/registry'
import { createUiContext, mountWithApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() }, apiFetch: vi.fn() }))

const mockedGet = vi.mocked(api.get)
const mockedFetch = vi.mocked(apiFetch)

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
    mockedFetch.mockReset()
    resetProviderRegistry()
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

function attachFakeContentWindow(iframe: HTMLIFrameElement): { postMessage: ReturnType<typeof vi.fn> } {
  const fakeWindow = { postMessage: vi.fn() }
  Object.defineProperty(iframe, 'contentWindow', { value: fakeWindow, configurable: true })
  return fakeWindow
}

function dispatchProviderMessage(iframe: HTMLIFrameElement, origin: string, data: unknown): void {
  const event = new Event('message')
  Object.defineProperties(event, {
    data: { value: data },
    origin: { value: origin },
    source: { value: iframe.contentWindow },
  })
  window.dispatchEvent(event)
}

describe('WatchPage provider switching recovery', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    mockedGet.mockReset()
    mockedFetch.mockReset()
    mockedFetch.mockResolvedValue({ applied: true })
    resetProviderRegistry()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  function mockSwitchableProviders(): void {
    const caps = { progress: true, seek: true, resume: true, subtitles: false }
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/titles/movie/1') {
        return {
          title_ref: 'simkl:1',
          type: 'movie',
          simkl_id: '1',
          title: 'Test Movie',
          overview: 'A test overview.',
          year: 2026,
          genres: ['Action'],
          rating: 8.1,
          stale: false,
          seasons: [],
          user_state: { favorited: false, favorite_category_ids: [], progress: null },
        }
      }
      if (path === '/progress') {
        return {
          items: [
            {
              id: 'p1',
              title_ref: 'simkl:1',
              type: 'movie',
              season: null,
              episode: null,
              position_seconds: 40,
              duration_seconds: 100,
              watched: false,
            },
          ],
          page: 1,
          limit: 100,
          has_more: false,
        }
      }
      if (path === '/providers') return { items: [] }
      if (path === '/providers/resolve') {
        return {
          title_ref: 'simkl:1',
          type: 'movie',
          availability: 'playable',
          selected_provider_id: 'framextv',
          sources: [
            {
              provider_id: 'framextv',
              priority: 10,
              url: 'https://framextv.app/embed/603',
              source_type: 'direct',
              allowed_origins: ['https://framextv.app'],
              capabilities: caps,
            },
            {
              provider_id: 'youtube',
              priority: 20,
              url: 'https://www.youtube-nocookie.com/embed/abcdefghijk',
              source_type: 'direct',
              allowed_origins: ['https://www.youtube-nocookie.com'],
              capabilities: caps,
            },
          ],
          where_to_watch: [],
        }
      }
      return { items: [] }
    })
  }

  it('highlights the failed provider and next provider, retries seek and holds progress until resumed', async () => {
    mockSwitchableProviders()
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, { path: '/watch/movie/1' })
    await flushPromises()
    await flushPromises()

    const firstIframe = view.container.querySelector('iframe') as HTMLIFrameElement
    expect(firstIframe.getAttribute('src')).toBe('https://framextv.app/embed/603')
    attachFakeContentWindow(firstIframe)
    dispatchProviderMessage(firstIframe, 'https://framextv.app', {
      type: 'frameXTV:error',
      message: 'boom',
    })
    await flushPromises()

    const chips = [...view.container.querySelectorAll('.fx-chip')] as HTMLElement[]
    const failedChip = chips.find((chip) => chip.textContent?.includes('Pro-10'))
    const activeChip = chips.find((chip) => chip.textContent?.includes('Pro-20'))
    expect(failedChip?.getAttribute('data-color')).toBe('error')
    expect(activeChip?.getAttribute('data-color')).toBe('primary')

    const nextIframe = view.container.querySelector('iframe') as HTMLIFrameElement
    expect(nextIframe).not.toBe(firstIframe)
    expect(nextIframe.getAttribute('src')).toBe('https://www.youtube-nocookie.com/embed/abcdefghijk')
    const nextWindow = attachFakeContentWindow(nextIframe)
    const postSpy = nextWindow.postMessage

    // Provider reports 0s before it has actually applied the resume seek.
    const youtubeMessage = (position: number) =>
      JSON.stringify({
        event: 'infoDelivery',
        info: { currentTime: position, duration: 100, playerState: 1 },
      })
    dispatchProviderMessage(nextIframe, 'https://www.youtube-nocookie.com', youtubeMessage(0))
    await vi.advanceTimersByTimeAsync(10_000)
    expect(mockedFetch).not.toHaveBeenCalled()

    // Ready + first seek, then a retry 1.5s later because the player is still at 0.
    dispatchProviderMessage(
      nextIframe,
      'https://www.youtube-nocookie.com',
      JSON.stringify({ event: 'duration', info: 100 }),
    )
    await vi.advanceTimersByTimeAsync(450)
    expect(postSpy).toHaveBeenCalledWith(
      JSON.stringify({ event: 'command', func: 'seekTo', args: [40, true] }),
      'https://www.youtube-nocookie.com',
    )
    const callsAfterFirstSeek = postSpy.mock.calls.length
    await vi.advanceTimersByTimeAsync(1500)
    expect(postSpy.mock.calls.length).toBe(callsAfterFirstSeek + 1)

    // Once the switch provider reaches the resume timestamp, progress updates resume.
    dispatchProviderMessage(nextIframe, 'https://www.youtube-nocookie.com', youtubeMessage(40))
    await vi.advanceTimersByTimeAsync(5_000)
    expect(postSpy.mock.calls.length).toBe(callsAfterFirstSeek + 1)
    await vi.advanceTimersByTimeAsync(10_000)
    expect(mockedFetch).toHaveBeenCalled()
    const lastCall = mockedFetch.mock.calls.at(-1)
    expect(lastCall?.[0]).toBe('/progress')
    expect(lastCall?.[1]?.method).toBe('PUT')
    expect(lastCall?.[1]?.body).toMatchObject({
      position_seconds: 40,
      duration_seconds: 100,
      provider_id: 'youtube',
    })

    view.unmount()
  })
})
