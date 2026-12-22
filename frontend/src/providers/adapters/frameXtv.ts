import type { AdapterParseState, ProviderAdapter, ProviderInbound } from './types'
import { makePlayerEvent, numeric, parseMessageData } from './types'

function payloadOf(row: Record<string, unknown>): Record<string, unknown> {
  const nested = row.data ?? row.payload ?? row.detail
  return nested && typeof nested === 'object' ? (nested as Record<string, unknown>) : row
}

export const frameXtvAdapter: ProviderAdapter = {
  id: 'framextv',
  name: 'frameXTV',
  supportedTypes: ['movie', 'tv', 'anime'],
  capabilities: { progress: true, seek: true, resume: true, subtitles: true },
  sourceType: 'direct',
  allowedOrigins: ['https://framextv.app'],
  createState() {
    return {}
  },
  buildEmbedUrl(source) {
    if (source.url) return source.url
    return null
  },
  parseData(data, state: AdapterParseState = {}): ProviderInbound | null {
    const row = parseMessageData(data)
    if (!row) return null
    const rawType = row.type ?? row.event ?? row.name
    if (typeof rawType !== 'string') return null
    const type = rawType.startsWith('frameXTV:') ? rawType.slice('frameXTV:'.length) : rawType
    const payload = payloadOf(row)

    if (type === 'ready') return { type: 'ready' }
    if (type === 'autoplay_preference' || type === 'autoplay-preference') {
      const enabled = Boolean(payload.enabled ?? payload.autoplay ?? row.enabled)
      return { type: 'autoplay-preference', enabled }
    }
    if (type === 'error') return { type: 'error', message: String(payload.message ?? '') }
    if (type === 'episodechange' || type === 'episodeChange') {
      const season = numeric(payload.season ?? row.season)
      const episode = numeric(payload.episode ?? row.episode)
      const externalId = payload.id ?? payload.anilistId ?? payload.tmdbId ?? payload.externalId
      const mediaType = payload.mediaType ?? payload.type
      return {
        type: 'source-change',
        mediaType: typeof mediaType === 'string' ? mediaType : undefined,
        externalId: typeof externalId === 'string' || typeof externalId === 'number' ? String(externalId) : undefined,
        season: season !== null ? Math.trunc(season) : undefined,
        episode: episode !== null ? Math.trunc(episode) : undefined,
      }
    }

    const currentTime = numeric(payload.currentTime ?? payload.current_time ?? payload.position ?? payload.seconds)
    const duration = numeric(payload.duration ?? payload.total ?? row.duration)
    if (currentTime !== null) state.lastPosition = currentTime
    if (duration !== null && duration > 0) state.lastDuration = duration

    if (type === 'timeupdate' || type === 'time') {
      if (currentTime === null || duration === null) return null
      return makePlayerEvent('time', currentTime, duration)
    }
    if (type === 'play' || type === 'playing') {
      const pos = currentTime ?? numeric(row.currentTime) ?? state.lastPosition ?? 0
      const dur = duration ?? state.lastDuration ?? 0
      return makePlayerEvent('play', pos, dur)
    }
    if (type === 'pause' || type === 'paused') {
      const pos = currentTime ?? numeric(row.currentTime) ?? state.lastPosition ?? 0
      const dur = duration ?? state.lastDuration ?? 0
      return makePlayerEvent('pause', pos, dur)
    }
    if (type === 'seeked' || type === 'seek') {
      const pos = currentTime ?? 0
      const dur = duration ?? state.lastDuration ?? 0
      return makePlayerEvent('seeked', pos, dur)
    }
    if (type === 'ended' || type === 'end') {
      const dur = duration ?? state.lastDuration ?? 0
      const pos = currentTime ?? dur
      if (dur > 0) return makePlayerEvent('ended', dur || pos, dur)
      return null
    }
    return null
  },
}
