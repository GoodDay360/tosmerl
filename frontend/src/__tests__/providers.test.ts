import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  adapterAllowedOrigins,
  adapters,
  getAdapter,
  orderedPlayableSources,
  parseProviderMessage,
  pickNextSource,
  resetProviderRegistry,
  sendProviderCommand,
  setRuntimeProviders,
  validateSourceUrl,
} from '@/providers/adapters/registry'
import { isValidPlayerEvent, makePlayerEvent, type AdapterParseState } from '@/providers/adapters/types'
import type { ResolveSource } from '@/lib/types'

const iframeWindow = { marker: 'iframe' }
const origin = 'https://framextv.app'

function source(overrides: Partial<ResolveSource> = {}): ResolveSource {
  return {
    provider_id: 'framextv',
    priority: 100,
    url: `${origin}/embed/603`,
    source_type: 'direct',
    allowed_origins: [origin],
    capabilities: { progress: true, seek: true, resume: true, subtitles: true },
    ...overrides,
  }
}

function msg(data: unknown, eventOrigin = origin, eventSource: unknown = iframeWindow, state?: AdapterParseState) {
  return parseProviderMessage(
    'framextv',
    { origin: eventOrigin, source: eventSource, data },
    iframeWindow,
    [origin],
    state,
  )
}

describe('provider registry', () => {
  it('registers frameXTV and the first-party adapters', () => {
    expect(adapters.map((a) => a.id).sort()).toEqual([
      'anisrc',
      'framextv',
      'internet_archive',
      'superembed',
      'vidsrc',
      'vimeo',
      'youtube',
    ])
    expect(getAdapter('framextv')?.allowedOrigins).toEqual(['https://framextv.app'])
    expect(getAdapter('anisrc')?.allowedOrigins).toEqual(['https://anisrc.ru'])
    expect(getAdapter('anisrc')?.externalAudioSwitch).toBe(true)
    expect(getAdapter('internet_archive')?.capabilities.progress).toBe(false)
    expect(getAdapter('mystery')).toBeNull()
  })

  it('allows only direct https sources with an allowed adapter origin', () => {
    const adapter = getAdapter('framextv')!
    expect(validateSourceUrl(adapter, source())).toBe(`${origin}/embed/603`)
    expect(validateSourceUrl(adapter, source({ url: 'http://framextv.app/embed/603' }))).toBeNull()
    expect(validateSourceUrl(adapter, source({ url: 'https://framextv.app.evil.test/embed/603' }))).toBeNull()
    expect(validateSourceUrl(adapter, source({ source_type: 'torrent' }))).toBeNull()
    expect(adapterAllowedOrigins(adapter, source({ allowed_origins: ['https://other.test'] }))).toEqual([
      'https://other.test',
    ])
    expect(adapterAllowedOrigins(adapter, source({ allowed_origins: ['http://other.test'] }))).toEqual([origin])
    expect(
      validateSourceUrl(
        adapter,
        source({ url: 'https://other.test/embed/603', allowed_origins: ['https://other.test'] }),
      ),
    ).toBe('https://other.test/embed/603')
  })

  it('orders sources by priority, skips failed providers and unknown/missing titles', () => {
    const sources = [
      source({ provider_id: 'framextv', priority: 100 }),
      source({
        provider_id: 'youtube',
        priority: 20,
        url: 'https://www.youtube-nocookie.com/embed/abcdefghijk',
        allowed_origins: ['https://www.youtube-nocookie.com'],
      }),
      source({ provider_id: 'missing_provider', priority: 1 }),
      source({ provider_id: 'framextv', priority: 5, is_trailer: true }),
      source({ provider_id: 'direct', priority: 2, url: '/media/local.mp4' }),
    ]
    expect(orderedPlayableSources(sources).map((s) => s.provider_id)).toEqual(['direct', 'youtube', 'framextv'])
    expect(orderedPlayableSources(sources, ['youtube']).map((s) => s.provider_id)).toEqual(['direct', 'framextv'])
    expect(pickNextSource(sources, ['direct', 'youtube', 'framextv'])).toBeNull()
    expect(pickNextSource([])).toBeNull()
  })
})

describe('postMessage verification and provider parsing', () => {
  it('accepts frameXTV timeupdate only with exact origin, source and shape', () => {
    const parsed = msg({ type: 'frameXTV:timeupdate', currentTime: 42.5, duration: 1440 })
    expect(parsed).toEqual({ type: 'player', event: { event: 'time', position: 42.5, duration: 1440 } })
    expect(msg(JSON.stringify({ type: 'frameXTV:timeupdate', currentTime: 1, duration: 10 }))).not.toBeNull()
  })

  it('rejects wrong origins and wrong sources', () => {
    const payload = { type: 'frameXTV:timeupdate', currentTime: 10, duration: 100 }
    expect(msg(payload, 'https://evil.example')).toBeNull()
    expect(msg(payload, 'https://framextv.app.evil.example')).toBeNull()
    expect(msg(payload, 'http://framextv.app')).toBeNull()
    expect(msg(payload, origin, { other: 'window' })).toBeNull()
    expect(msg(payload, origin, null)).toBeNull()
  })

  it('rejects malformed, unknown and out-of-range messages', () => {
    expect(msg('{not json')).toBeNull()
    expect(msg(null)).toBeNull()
    expect(msg({ type: 'frameXTV:unknown', currentTime: 1, duration: 10 })).toBeNull()
    expect(msg({ type: 'frameXTV:timeupdate', currentTime: Number.NaN, duration: 10 })).toBeNull()
    expect(msg({ type: 'frameXTV:timeupdate', currentTime: 1, duration: 0 })).toBeNull()
    expect(msg({ type: 'frameXTV:timeupdate', currentTime: -5, duration: 10 })).toBeNull()
    expect(msg({ type: 'frameXTV:timeupdate', currentTime: 50, duration: 10 })).toBeNull()
    expect(makePlayerEvent('time', 1, 0)).toBeNull()
    expect(isValidPlayerEvent({ event: 'time', position: 1, duration: 10 })).toBe(true)
    expect(isValidPlayerEvent({ event: 'bogus', position: 1, duration: 10 })).toBe(false)
    expect(isValidPlayerEvent({ event: 'time', position: Number.POSITIVE_INFINITY, duration: 10 })).toBe(false)
  })

  it('maps frameXTV ended, play, pause, seeked and episodechange', () => {
    const state: AdapterParseState = {}
    msg({ type: 'frameXTV:timeupdate', currentTime: 30, duration: 120 }, origin, iframeWindow, state)
    expect(msg({ type: 'frameXTV:ended' }, origin, iframeWindow, state)?.type).toBe('player')
    const ended = msg({ type: 'frameXTV:ended' }, origin, iframeWindow, state)
    expect(ended).toEqual({ type: 'player', event: { event: 'ended', position: 120, duration: 120 } })
    expect(msg({ type: 'frameXTV:play', currentTime: 5, duration: 60 })).toEqual({
      type: 'player',
      event: { event: 'play', position: 5, duration: 60 },
    })
    expect(msg({ type: 'frameXTV:pause', currentTime: 6, duration: 60 })).toEqual({
      type: 'player',
      event: { event: 'pause', position: 6, duration: 60 },
    })
    expect(msg({ type: 'frameXTV:seeked', currentTime: 20, duration: 60 })).toEqual({
      type: 'player',
      event: { event: 'seeked', position: 20, duration: 60 },
    })
    expect(msg({ type: 'frameXTV:episodechange', mediaType: 'tv', id: '603', season: 2, episode: 3 })).toEqual({
      type: 'source-change',
      mediaType: 'tv',
      externalId: '603',
      season: 2,
      episode: 3,
    })
    expect(msg({ type: 'frameXTV:ready' })).toEqual({ type: 'ready' })
  })

  it('parses YouTube and Vimeo messages only for their allowed origins', () => {
    const ytState: AdapterParseState = {}
    const yt = parseProviderMessage(
      'youtube',
      {
        origin: 'https://www.youtube-nocookie.com',
        source: iframeWindow,
        data: JSON.stringify({ event: 'infoDelivery', info: { currentTime: 12, duration: 600, playerState: 1 } }),
      },
      iframeWindow,
      ['https://www.youtube-nocookie.com'],
      ytState,
    )
    expect(yt).toEqual({ type: 'player', event: { event: 'time', position: 12, duration: 600 } })
    expect(
      parseProviderMessage(
        'youtube',
        { origin: 'https://evil.example', source: iframeWindow, data: { event: 'onStateChange', info: 1 } },
        iframeWindow,
        ['https://evil.example'],
      ),
    ).toBeNull()
    const vimeo = parseProviderMessage(
      'vimeo',
      {
        origin: 'https://player.vimeo.com',
        source: iframeWindow,
        data: { event: 'timeupdate', data: { seconds: 3, duration: 90 } },
      },
      iframeWindow,
      ['https://player.vimeo.com'],
    )
    expect(vimeo).toEqual({ type: 'player', event: { event: 'time', position: 3, duration: 90 } })
    expect(
      parseProviderMessage(
        'internet_archive',
        {
          origin: 'https://archive.org',
          source: iframeWindow,
          data: { type: 'timeupdate', currentTime: 1, duration: 10 },
        },
        iframeWindow,
        ['https://archive.org'],
      ),
    ).toBeNull()
    expect(
      parseProviderMessage(
        'unknown_provider',
        { origin: origin, source: iframeWindow, data: { type: 'frameXTV:timeupdate', currentTime: 1, duration: 10 } },
        iframeWindow,
        [origin],
      ),
    ).toBeNull()
  })

  it('never fabricates YouTube position/duration before real infoDelivery and keeps per-player state isolated', () => {
    const ytOrigin = 'https://www.youtube-nocookie.com'
    const event = (data: unknown, state: AdapterParseState) =>
      parseProviderMessage('youtube', { origin: ytOrigin, source: iframeWindow, data }, iframeWindow, [ytOrigin], state)
    const stateA: AdapterParseState = {}
    const stateB: AdapterParseState = {}
    expect(event({ event: 'onStateChange', info: 1 }, stateA)).toBeNull()
    expect(event({ event: 'onStateChange', info: 2 }, stateA)).toBeNull()
    expect(event({ event: 'onStateChange', info: 0 }, stateA)).toBeNull()

    expect(event({ event: 'infoDelivery', info: { currentTime: 12, duration: 600, playerState: 1 } }, stateA)).toEqual({
      type: 'player',
      event: { event: 'time', position: 12, duration: 600 },
    })
    expect(event({ event: 'infoDelivery', info: { currentTime: 50, duration: 300, playerState: 1 } }, stateB)).toEqual({
      type: 'player',
      event: { event: 'time', position: 50, duration: 300 },
    })
    expect(event({ event: 'onStateChange', info: 2 }, stateA)).toEqual({
      type: 'player',
      event: { event: 'pause', position: 12, duration: 600 },
    })
    expect(event({ event: 'onStateChange', info: 1 }, stateB)).toEqual({
      type: 'player',
      event: { event: 'play', position: 50, duration: 300 },
    })
    expect(event({ event: 'onStateChange', info: 0 }, stateA)).toEqual({
      type: 'player',
      event: { event: 'ended', position: 600, duration: 600 },
    })
  })

  it('parses AniSrc player events and accepts its origin only', () => {
    const state: AdapterParseState = {}
    const parse = (data: unknown, eventOrigin = 'https://anisrc.ru', eventSource: unknown = iframeWindow) =>
      parseProviderMessage('anisrc', { origin: eventOrigin, source: eventSource, data }, iframeWindow, ['https://anisrc.ru'], state)
    expect(parse({ type: 'PLAYER_EVENT', data: { player_status: 'playing', player_progress: 12, player_duration: 120 } })).toEqual({
      type: 'player',
      event: { event: 'play', position: 12, duration: 120 },
    })
    expect(parse({ type: 'PLAYER_EVENT', data: { player_status: 'playing', player_progress: 30, player_duration: 120 } })).toEqual({
      type: 'player',
      event: { event: 'time', position: 30, duration: 120 },
    })
    expect(parse({ type: 'PLAYER_EVENT', data: { player_status: 'paused', player_progress: 31, player_duration: 120 } })).toEqual({
      type: 'player',
      event: { event: 'pause', position: 31, duration: 120 },
    })
    expect(parse({ type: 'PLAYER_EVENT', data: { player_status: 'completed', player_progress: 120, player_duration: 120 } })).toEqual({
      type: 'player',
      event: { event: 'ended', position: 120, duration: 120 },
    })
    expect(parse({ type: 'PLAYER_TITLE', title: 'Test Anime' })).toEqual({ type: 'ready' })
    expect(parse({ type: 'PLAYER_EVENT', data: { player_status: 'playing', player_progress: 1, player_duration: 10 } }, 'https://evil.example')).toBeNull()
  })


  it('supports catalog-configured postMessage providers without a built-in adapter', () => {
    const send = (target: { postMessage: (message: unknown, origin: string) => void }) => {
      target.postMessage = (message) => captured.push(message)
      return target
    }
    const captured: unknown[] = []
    try {
      setRuntimeProviders([
        {
          id: 'bingeapi',
          name: 'BingeAPI',
          priority: 17,
          supported_types: ['movie', 'tv'],
          source_type: 'direct',
          capabilities: { progress: true, seek: true, resume: true, subtitles: true },
          allowed_origins: ['https://bingeapi.st'],
          postmessage: {
            match: { source: 'bingeapi_player' },
            event_field: 'event',
            data_field: 'info',
            events: {
              play: 'play',
              pause: 'pause',
              ended: 'ended',
              time: 'time',
              duration: 'duration',
              seek: 'seeked',
            },
            commands: {
              seek: {
                message: { source: 'bingeapi_player_command', command: 'seek' },
                value_field: 'value',
              },
            },
          },
        },
      ])
      const state: AdapterParseState = {}
      const parse = (data: unknown, eventOrigin = 'https://bingeapi.st', eventSource: unknown = iframeWindow) =>
        parseProviderMessage(
          'bingeapi',
          { origin: eventOrigin, source: eventSource, data },
          iframeWindow,
          ['https://bingeapi.st'],
          state,
        )
      expect(parse({ source: 'bingeapi_player', event: 'duration', info: 120 })).toEqual({ type: 'ready' })
      expect(parse({ source: 'bingeapi_player', event: 'play', info: null })).toEqual({
        type: 'player',
        event: { event: 'play', position: 0, duration: 120 },
      })
      expect(parse({ source: 'bingeapi_player', event: 'time', info: 30 })).toEqual({
        type: 'player',
        event: { event: 'time', position: 30, duration: 120 },
      })
      expect(parse({ source: 'bingeapi_player', event: 'pause', info: null })).toEqual({
        type: 'player',
        event: { event: 'pause', position: 30, duration: 120 },
      })
      expect(parse({ source: 'bingeapi_player', event: 'seek', info: 45 })).toEqual({
        type: 'player',
        event: { event: 'seeked', position: 45, duration: 120 },
      })
      expect(parse({ source: 'bingeapi_player', event: 'ended', info: null })).toEqual({
        type: 'player',
        event: { event: 'ended', position: 120, duration: 120 },
      })
      expect(parse({ source: 'other', event: 'time', info: 10 })).toBeNull()
      expect(parse({ source: 'bingeapi_player', event: 'time', info: 10 }, 'https://evil.example')).toBeNull()

      const adapter = getAdapter('bingeapi')!
      captured.length = 0
      const target = send({ postMessage: () => {} })
      expect(sendProviderCommand('bingeapi', target as unknown as Window, { name: 'seek', payload: { time: 42 } })).toBe(true)
      expect(captured).toEqual([{ source: 'bingeapi_player_command', command: 'seek', value: 42 }])
      expect(sendProviderCommand('bingeapi', target as unknown as Window, { name: 'play' })).toBe(false)
      expect(adapter.capabilities.progress).toBe(true)
    } finally {
      resetProviderRegistry()
    }
  })


  it('parses migrated catalog rules for frameXTV, AniSrc, BingeAPI, VidCloud, Anixo and MegaPlay', () => {
    const catalogPath = [resolve(process.cwd(), '../providers.json'), resolve(process.cwd(), 'providers.json')]
      .find((candidate) => existsSync(candidate))
    expect(catalogPath).toBeTruthy()
    const catalog = JSON.parse(readFileSync(catalogPath!, 'utf8')) as {
      version: number
      providers: Record<
        string,
        {
          title: string
          priority: number
          capabilities: ResolveSource['capabilities']
          external_audio_switch?: boolean
          postmessage?: import('@/lib/types').PostMessageConfig
        }
      >
    }
    expect(catalog.version).toBeGreaterThanOrEqual(9)
    const origins: Record<string, string> = {
      framextv: 'https://framextv.app',
      anisrc: 'https://anisrc.ru',
      bingeapi: 'https://bingeapi.st',
      vidcloud: 'https://vidcloud.sbs',
      anixo: 'https://anixo.buzz',
      megaplay: 'https://megaplay.buzz',
    }
    const parseFor = (id: string, origin: string, state: AdapterParseState) => (data: unknown) =>
      parseProviderMessage(
        id,
        { origin, source: iframeWindow, data },
        iframeWindow,
        [origin],
        state,
      )
    try {
      setRuntimeProviders(
        Object.entries(origins).map(([id, origin]) => {
          const entry = catalog.providers[id]
          return {
            id,
            name: entry.title,
            priority: entry.priority,
            supported_types: id === 'anisrc' ? ['anime'] : ['movie', 'tv', 'anime'],
            source_type: 'direct',
            capabilities: entry.capabilities ?? {
              progress: false,
              seek: false,
              resume: false,
              subtitles: false,
            },
            allowed_origins: [origin],
            external_audio_switch: entry.external_audio_switch,
            postmessage: entry.postmessage,
          }
        }),
      )

      const frameState: AdapterParseState = {}
      const frame = parseFor('framextv', origins.framextv, frameState)
      expect(frame({ type: 'frameXTV:timeupdate', currentTime: 42.5, duration: 1440 })).toEqual({
        type: 'player',
        event: { event: 'time', position: 42.5, duration: 1440 },
      })
      expect(frame({ type: 'frameXTV:ended' })).toEqual({
        type: 'player',
        event: { event: 'ended', position: 1440, duration: 1440 },
      })
      expect(frame({ type: 'frameXTV:episodechange', mediaType: 'tv', id: '603', season: 2, episode: 3 })).toEqual({
        type: 'source-change',
        mediaType: 'tv',
        externalId: '603',
        season: 2,
        episode: 3,
      })

      const aniState: AdapterParseState = {}
      const ani = parseFor('anisrc', origins.anisrc, aniState)
      expect(ani({ type: 'PLAYER_TITLE', title: 'Test Anime' })).toEqual({ type: 'ready' })
      expect(
        ani({
          type: 'PLAYER_EVENT',
          data: { player_status: 'playing', player_progress: 12, player_duration: 120 },
        }),
      ).toEqual({ type: 'player', event: { event: 'time', position: 12, duration: 120 } })
      expect(
        ani({
          type: 'PLAYER_EVENT',
          data: { player_status: 'paused', player_progress: 31, player_duration: 120 },
        }),
      ).toEqual({ type: 'player', event: { event: 'pause', position: 31, duration: 120 } })
      expect(
        ani({
          type: 'PLAYER_EVENT',
          data: { player_status: 'completed', player_progress: 120, player_duration: 120 },
        }),
      ).toEqual({ type: 'player', event: { event: 'ended', position: 120, duration: 120 } })

      const bingeState: AdapterParseState = {}
      const binge = parseFor('bingeapi', origins.bingeapi, bingeState)
      expect(binge({ source: 'bingeapi_player', event: 'duration', info: 120 })).toEqual({ type: 'ready' })
      expect(binge({ source: 'bingeapi_player', event: 'time', info: 30 })).toEqual({
        type: 'player',
        event: { event: 'time', position: 30, duration: 120 },
      })
      expect(binge({ source: 'bingeapi_player', event: 'pause', info: null })).toEqual({
        type: 'player',
        event: { event: 'pause', position: 30, duration: 120 },
      })
      expect(binge({ source: 'other', event: 'time', info: 10 })).toBeNull()

      const vidcloudState: AdapterParseState = {}
      const vidcloud = parseFor('vidcloud', origins.vidcloud, vidcloudState)
      expect(vidcloud({ event: 'ready', type: 'ready', source: 'jwplayer' })).toEqual({ type: 'ready' })
      expect(
        vidcloud({ event: 'timeupdate', type: 'timeupdate', currentTime: 42.5, duration: 1440, source: 'jwplayer' }),
      ).toEqual({ type: 'player', event: { event: 'time', position: 42.5, duration: 1440 } })
      expect(vidcloud({ event: 'play', type: 'play', source: 'jwplayer' })).toEqual({
        type: 'player',
        event: { event: 'play', position: 42.5, duration: 1440 },
      })
      expect(vidcloud({ event: 'pause', type: 'pause', source: 'jwplayer' })).toEqual({
        type: 'player',
        event: { event: 'pause', position: 42.5, duration: 1440 },
      })
      expect(vidcloud({ event: 'ended', type: 'ended', source: 'jwplayer' })).toEqual({
        type: 'player',
        event: { event: 'ended', position: 1440, duration: 1440 },
      })
      expect(vidcloud({ event: 'error', type: 'error', message: 'boom', source: 'jwplayer' })).toEqual({
        type: 'error',
        message: 'boom',
      })
      expect(vidcloud({ event: 'timeupdate', currentTime: 1, duration: 10, source: 'other' })).toBeNull()
      expect(
        parseProviderMessage(
          'vidcloud',
          {
            origin: 'https://evil.example',
            source: iframeWindow,
            data: { event: 'timeupdate', currentTime: 1, duration: 10, source: 'jwplayer' },
          },
          iframeWindow,
          [origins.vidcloud],
          vidcloudState,
        ),
      ).toBeNull()

      const vidcloudAdapter = getAdapter('vidcloud')!
      const vidcloudSent: unknown[] = []
      const vidcloudWindow = {
        postMessage: (message: unknown) => {
          vidcloudSent.push(message)
        },
      }
      expect(sendProviderCommand('vidcloud', vidcloudWindow as unknown as Window, { name: 'play' })).toBe(true)
      expect(sendProviderCommand('vidcloud', vidcloudWindow as unknown as Window, { name: 'pause' })).toBe(true)
      expect(
        sendProviderCommand('vidcloud', vidcloudWindow as unknown as Window, { name: 'seek', payload: { time: 42 } }),
      ).toBe(true)
      expect(vidcloudSent).toEqual([{ event: 'play' }, { event: 'pause' }, { event: 'seek', time: 42 }])

      const anixoState: AdapterParseState = {}
      const anixo = parseFor('anixo', origins.anixo, anixoState)
      expect(anixo({ type: 'aniembed:ready' })).toEqual({ type: 'ready' })
      expect(anixo({ event: 'ready', type: 'ready', source: 'jwplayer' })).toEqual({ type: 'ready' })
      expect(
        anixo({ event: 'timeupdate', type: 'timeupdate', currentTime: 30, duration: 600, source: 'jwplayer' }),
      ).toEqual({ type: 'player', event: { event: 'time', position: 30, duration: 600 } })
      expect(anixo({ type: 'aniembed:play', currentTime: 30 })).toEqual({
        type: 'player',
        event: { event: 'play', position: 30, duration: 600 },
      })
      expect(anixo({ event: 'pause', type: 'pause', source: 'jwplayer' })).toEqual({
        type: 'player',
        event: { event: 'pause', position: 30, duration: 600 },
      })
      expect(anixo({ event: 'ended', type: 'ended', source: 'jwplayer' })).toEqual({
        type: 'player',
        event: { event: 'ended', position: 600, duration: 600 },
      })
      expect(anixo({ event: 'error', type: 'error', message: 'boom', source: 'jwplayer' })).toEqual({
        type: 'error',
        message: 'boom',
      })
      expect(anixo({ event: 'timeupdate', currentTime: 1, duration: 10 })).toEqual({
        type: 'player',
        event: { event: 'time', position: 1, duration: 10 },
      })
      expect(
        parseProviderMessage(
          'anixo',
          {
            origin: 'https://evil.example',
            source: iframeWindow,
            data: { event: 'timeupdate', currentTime: 1, duration: 10 },
          },
          iframeWindow,
          [origins.anixo],
          anixoState,
        ),
      ).toBeNull()

      const anixoAdapter = getAdapter('anixo')!
      const anixoSent: unknown[] = []
      const anixoWindow = {
        postMessage: (message: unknown) => {
          anixoSent.push(message)
        },
      }
      expect(sendProviderCommand('anixo', anixoWindow as unknown as Window, { name: 'play' })).toBe(true)
      expect(sendProviderCommand('anixo', anixoWindow as unknown as Window, { name: 'pause' })).toBe(true)
      expect(
        sendProviderCommand('anixo', anixoWindow as unknown as Window, { name: 'seek', payload: { time: 90 } }),
      ).toBe(true)
      expect(anixoSent).toEqual([{ event: 'play' }, { event: 'pause' }, { event: 'seek', time: 90 }])
      expect(anixoAdapter.capabilities.seek).toBe(true)
      expect(anixoAdapter.externalAudioSwitch).toBe(true)

      const megaplayState: AdapterParseState = {}
      const megaplay = parseFor('megaplay', origins.megaplay, megaplayState)
      expect(megaplay(JSON.stringify({ event: 'PLAYER_READY' }))).toEqual({ type: 'ready' })
      expect(
        megaplay(JSON.stringify({ channel: 'megacloud', event: 'time', time: 30, duration: 600, percent: 5 })),
      ).toEqual({ type: 'player', event: { event: 'time', position: 30, duration: 600 } })
      expect(megaplay({ type: 'watching-log', currentTime: 31, duration: 600 })).toEqual({
        type: 'player',
        event: { event: 'time', position: 31, duration: 600 },
      })
      expect(megaplay(JSON.stringify({ channel: 'megacloud', event: 'complete' }))).toEqual({
        type: 'player',
        event: { event: 'ended', position: 600, duration: 600 },
      })
      expect(megaplay(JSON.stringify({ channel: 'megacloud', event: 'error' }))).toEqual({
        type: 'error',
        message: '',
      })
      expect(
        parseProviderMessage(
          'megaplay',
          {
            origin: 'https://evil.example',
            source: iframeWindow,
            data: JSON.stringify({ channel: 'megacloud', event: 'time', time: 1, duration: 10 }),
          },
          iframeWindow,
          [origins.megaplay],
          megaplayState,
        ),
      ).toBeNull()

      const megaplayAdapter = getAdapter('megaplay')!
      const megaplaySent: unknown[] = []
      const megaplayWindow = {
        postMessage: (message: unknown) => {
          megaplaySent.push(message)
        },
      }
      expect(
        sendProviderCommand('megaplay', megaplayWindow as unknown as Window, { name: 'seek', payload: { time: 90 } }),
      ).toBe(true)
      expect(megaplaySent).toEqual([{ event: 'seek', time: 90 }])
      expect(megaplayAdapter.capabilities.seek).toBe(true)
      expect(megaplayAdapter.externalAudioSwitch).toBe(true)
      expect(vidcloudAdapter.capabilities.seek).toBe(true)
      expect(vidcloudAdapter.externalAudioSwitch).toBe(true)
    } finally {
      resetProviderRegistry()
    }
  })

  it('keeps frameXTV last duration per player state', () => {
    const stateA: AdapterParseState = {}
    const stateB: AdapterParseState = {}
    msg({ type: 'frameXTV:timeupdate', currentTime: 10, duration: 100 }, origin, iframeWindow, stateA)
    msg({ type: 'frameXTV:timeupdate', currentTime: 20, duration: 200 }, origin, iframeWindow, stateB)
    expect(msg({ type: 'frameXTV:ended' }, origin, iframeWindow, stateA)).toEqual({
      type: 'player',
      event: { event: 'ended', position: 100, duration: 100 },
    })
    expect(msg({ type: 'frameXTV:ended' }, origin, iframeWindow, stateB)).toEqual({
      type: 'player',
      event: { event: 'ended', position: 200, duration: 200 },
    })
  })
})
