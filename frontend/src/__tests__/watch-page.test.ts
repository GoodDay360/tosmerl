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

describe('WatchPage manual watched toggle', () => {
  beforeEach(() => {
    mockedGet.mockReset()
    mockedFetch.mockReset()
    resetProviderRegistry()
  })

  it('toggles the current movie watched and unwatched even when the provider reports progress', async () => {
    mockAnimePage()
    mockedFetch
      .mockResolvedValueOnce({
        applied: true,
        progress: {
          id: 'p1',
          title_ref: 'simkl:1',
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
          title_ref: 'simkl:1',
          type: 'movie',
          season: null,
          episode: null,
          position_seconds: 0,
          duration_seconds: null,
          watched: false,
        },
      })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, { path: '/watch/movie/1' })
    await flushPromises()
    await flushPromises()

    const findToggle = (label: string) =>
      [...view.container.querySelectorAll('button')].find((button) => button.textContent?.includes(label)) as
        HTMLButtonElement | undefined
    const markButton = findToggle('Not watched')
    expect(markButton).toBeTruthy()
    fireEvent.click(markButton!)
    await flushPromises()
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:1',
          type: 'movie',
          season: null,
          episode: null,
          watched: true,
        }),
      }),
    )

    const unmarkButton = findToggle('Watched')
    expect(unmarkButton).toBeTruthy()
    fireEvent.click(unmarkButton!)
    await flushPromises()
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:1',
          type: 'movie',
          watched: false,
          position_seconds: 0,
          duration_seconds: null,
        }),
      }),
    )
    expect(findToggle('Not watched')).toBeTruthy()
    expect(findToggle('Not watched')?.getAttribute('aria-label')).toBe('Mark as watched')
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
    expect(chips.filter((chip) => chip.textContent?.includes('Pro-10'))).toHaveLength(1)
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

describe('WatchPage cross-device progress reconciliation', () => {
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

  function mockedTvPage(
    latestProgress: Record<string, unknown> | null,
    ep2Progress: Record<string, unknown> | null = null,
  ) {
    let latest = latestProgress
    const caps = { progress: true, seek: true, resume: true, subtitles: true }
    const oldEp1 = {
      id: 'p1',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 10,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T08:00:00.000Z',
      client_updated_at: '2026-12-22T08:00:00.000Z',
    }
    mockedGet.mockImplementation(async (path: string, query?: Record<string, unknown>) => {
      if (path === '/titles/tv/77') {
        return {
          title_ref: 'simkl:77',
          type: 'tv',
          simkl_id: '77',
          title: 'Test Show',
          overview: 'A test overview.',
          year: 2026,
          genres: ['Drama'],
          rating: 8.2,
          stale: false,
          seasons: [{ season: 1, episode_count: 2 }],
          user_state: { favorited: false, favorite_category_ids: [], progress: null },
        }
      }
      if (path === '/titles/tv/77/episodes') {
        return {
          items: [
            { season: 1, episode: 1, title: 'One' },
            { season: 1, episode: 2, title: 'Two' },
          ],
        }
      }
      if (path === '/providers') return { items: [] }
      if (path === '/progress') {
        if (query?.limit === 1) {
          return {
            items: latest ? [latest] : [],
            page: 1,
            limit: 1,
            has_more: false,
          }
        }
        const episode = Number(query?.episode ?? 1)
        if (episode === 2) {
          return {
            items: ep2Progress ? [ep2Progress] : [],
            page: 1,
            limit: 100,
            has_more: false,
          }
        }
        return { items: [oldEp1], page: 1, limit: 100, has_more: false }
      }
      if (path === '/providers/resolve') {
        const episode = Number(query?.episode ?? 1)
        return {
          title_ref: 'simkl:77',
          type: 'tv',
          availability: 'playable',
          selected_provider_id: 'framextv',
          sources: [
            {
              provider_id: 'framextv',
              priority: 10,
              url: `https://framextv.app/embed/77/1/${episode}`,
              source_type: 'direct',
              allowed_origins: ['https://framextv.app'],
              capabilities: caps,
            },
          ],
          where_to_watch: [],
        }
      }
      return { items: [] }
    })
    return {
      setLatest(next: Record<string, unknown> | null) {
        latest = next
      },
    }
  }

  it('updates the current episode to newer progress from another device', async () => {
    const page = mockedTvPage(null)
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()
    // Another device saves newer progress on the same episode after load.
    page.setLatest({
      id: 'p1',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 20,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    })

    const iframe = view.container.querySelector('iframe') as HTMLIFrameElement
    const fakeWindow = attachFakeContentWindow(iframe)

    window.dispatchEvent(new Event('focus'))
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)

    dispatchProviderMessage(iframe, 'https://framextv.app', { type: 'frameXTV:ready' })
    await vi.advanceTimersByTimeAsync(450)
    expect(fakeWindow.postMessage).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'frameXTV:command', command: 'seek', time: 20 }),
      'https://framextv.app',
    )

    view.unmount()
  })

  it('navigates to the newer episode when the same title moved on from another device', async () => {
    const ep2 = {
      id: 'p2',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 2,
      position_seconds: 20,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    }
    const page = mockedTvPage(null, ep2)
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()
    expect(view.location?.query.episode).toBe('1')
    // Another device moves on to episode 2 after load.
    page.setLatest(ep2)

    window.dispatchEvent(new Event('focus'))
    await flushPromises()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)

    expect(view.location?.pathname).toBe('/watch/tv/77')
    expect(view.location?.query.season).toBe('1')
    expect(view.location?.query.episode).toBe('2')

    view.unmount()
  })

  it('sends the last server revision and follows newer progress returned by a rejected save', async () => {
    mockedTvPage(null)
    const newer = {
      id: 'p1',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 60,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    }
    mockedFetch.mockResolvedValueOnce({ applied: false, progress: newer })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()

    const iframe = view.container.querySelector('iframe') as HTMLIFrameElement
    const fakeWindow = attachFakeContentWindow(iframe)
    const sendTime = (position: number) =>
      dispatchProviderMessage(iframe, 'https://framextv.app', {
        type: 'frameXTV:timeupdate',
        currentTime: position,
        duration: 100,
      })
    dispatchProviderMessage(iframe, 'https://framextv.app', { type: 'frameXTV:ready' })
    await vi.advanceTimersByTimeAsync(450)
    // Pass the initial resume point (10s) so progress events are accepted.
    sendTime(10)
    sendTime(20)
    await vi.advanceTimersByTimeAsync(10_000)
    await flushPromises()
    await vi.advanceTimersByTimeAsync(1_000)
    await flushPromises()

    expect(mockedFetch).toHaveBeenCalledTimes(1)
    expect(mockedFetch.mock.calls[0][1]?.method).toBe('PUT')
    expect(mockedFetch.mock.calls[0][1]?.body).toMatchObject({
      position_seconds: 20,
      base_updated_at: '2026-12-22T08:00:00.000Z',
    })
    expect(fakeWindow.postMessage).toHaveBeenCalledWith(
      expect.objectContaining({ type: 'frameXTV:command', command: 'seek', time: 60 }),
      'https://framextv.app',
    )

    view.unmount()
  })

  it('navigates to the newer episode returned by a rejected save', async () => {
    mockedTvPage(null)
    const ep2 = {
      id: 'p2',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 2,
      position_seconds: 20,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    }
    mockedFetch.mockResolvedValueOnce({ applied: false, progress: ep2 })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()

    const iframe = view.container.querySelector('iframe') as HTMLIFrameElement
    attachFakeContentWindow(iframe)
    const sendTime = (position: number) =>
      dispatchProviderMessage(iframe, 'https://framextv.app', {
        type: 'frameXTV:timeupdate',
        currentTime: position,
        duration: 100,
      })
    sendTime(10)
    sendTime(20)
    await vi.advanceTimersByTimeAsync(10_000)
    await flushPromises()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)

    expect(mockedFetch).toHaveBeenCalledTimes(1)
    expect(view.location?.query.season).toBe('1')
    expect(view.location?.query.episode).toBe('2')

    view.unmount()
  })

  it('keeps a manually selected episode and saves with the title baseline', async () => {
    const ep1Newer = {
      id: 'p1',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 40,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    }
    mockedTvPage(ep1Newer)
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()

    view.navigate?.('/watch/tv/77?season=1&episode=2')
    await flushPromises()
    await flushPromises()
    await vi.advanceTimersByTimeAsync(0)
    expect(view.location?.query.episode).toBe('2')

    const iframe = view.container.querySelector('iframe') as HTMLIFrameElement
    attachFakeContentWindow(iframe)
    const sendTime = (position: number) =>
      dispatchProviderMessage(iframe, 'https://framextv.app', {
        type: 'frameXTV:timeupdate',
        currentTime: position,
        duration: 100,
      })
    sendTime(5)
    sendTime(15)
    await vi.advanceTimersByTimeAsync(10_000)
    await flushPromises()

    expect(mockedFetch).toHaveBeenCalledTimes(1)
    expect(mockedFetch.mock.calls[0][1]?.body).toMatchObject({
      season: 1,
      episode: 2,
      base_updated_at: '2026-12-22T10:00:00.000Z',
    })
    expect(view.location?.query.episode).toBe('2')

    view.unmount()
  })

  it('saves a manual backward seek with the current episode baseline', async () => {
    const ep1Newer = {
      id: 'p1',
      title_ref: 'simkl:77',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 10,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
      client_updated_at: '2026-12-22T10:00:00.000Z',
    }
    mockedTvPage(ep1Newer)
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()

    const iframe = view.container.querySelector('iframe') as HTMLIFrameElement
    attachFakeContentWindow(iframe)
    const sendTime = (position: number) =>
      dispatchProviderMessage(iframe, 'https://framextv.app', {
        type: 'frameXTV:timeupdate',
        currentTime: position,
        duration: 100,
      })
    sendTime(10)
    sendTime(15)
    sendTime(5)
    await vi.advanceTimersByTimeAsync(10_000)
    await flushPromises()

    expect(mockedFetch).toHaveBeenCalledTimes(1)
    expect(mockedFetch.mock.calls[0][1]?.body).toMatchObject({
      episode: 1,
      position_seconds: 5,
      base_updated_at: '2026-12-22T10:00:00.000Z',
    })
    expect(view.location?.query.episode).toBe('1')

    view.unmount()
  })

  it('ignores a progress event that belongs to another title', async () => {
    mockedTvPage({
      id: 'other',
      title_ref: 'simkl:999',
      type: 'tv',
      season: 1,
      episode: 5,
      position_seconds: 50,
      duration_seconds: 100,
      watched: false,
      updated_at: '2026-12-22T10:00:00.000Z',
    })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => createComponent(WatchPage, {}), context, {
      path: '/watch/tv/77?season=1&episode=1',
    })
    await flushPromises()
    await flushPromises()

    window.dispatchEvent(new Event('focus'))
    await flushPromises()

    expect(view.location?.query.episode).toBe('1')
    view.unmount()
  })
})
