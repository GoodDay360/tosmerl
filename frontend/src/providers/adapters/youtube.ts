import type { AdapterParseState, ProviderAdapter, ProviderInbound } from './types'
import { makePlayerEvent, numeric, parseMessageData } from './types'

export const youtubeAdapter: ProviderAdapter = {
  id: 'youtube',
  name: 'YouTube',
  supportedTypes: ['movie', 'tv', 'anime'],
  capabilities: { progress: true, seek: true, resume: true, subtitles: false },
  sourceType: 'direct',
  allowedOrigins: ['https://www.youtube-nocookie.com', 'https://www.youtube.com'],
  createState() {
    return {}
  },
  buildEmbedUrl(source) {
    if (source.url) return source.url
    if (!source.video_id) return null
    const id = source.video_id
    if (!/^[A-Za-z0-9_-]{11}$/.test(id)) return null
    const origin = typeof window !== 'undefined' ? encodeURIComponent(window.location.origin) : ''
    return `https://www.youtube-nocookie.com/embed/${id}?enablejsapi=1&playsinline=1&rel=0${origin ? `&origin=${origin}` : ''}`
  },
  parseData(data, state: AdapterParseState = {}): ProviderInbound | null {
    const row = parseMessageData(data)
    if (!row) return null
    if (row.event === 'onError') return { type: 'error', message: 'youtube-error' }
    const hasRealPosition =
      typeof state.lastPosition === 'number' && Number.isFinite(state.lastPosition) && state.lastPosition >= 0
    const realDuration =
      typeof state.lastDuration === 'number' && Number.isFinite(state.lastDuration) && state.lastDuration > 0
        ? state.lastDuration
        : 0
    if (row.event === 'onStateChange') {
      const playerState = numeric(row.info)
      if (playerState === null) return null
      if (!realDuration) return null
      if (playerState === 1 && hasRealPosition)
        return makePlayerEvent('play', state.lastPosition as number, realDuration)
      if (playerState === 2 && hasRealPosition)
        return makePlayerEvent('pause', state.lastPosition as number, realDuration)
      if (playerState === 0) return makePlayerEvent('ended', realDuration, realDuration)
      return null
    }
    if (row.event === 'infoDelivery') {
      const info = parseMessageData(row.info)
      if (!info) return null
      const current = numeric(info.currentTime)
      const duration = numeric(info.duration)
      if (duration !== null && duration > 0) state.lastDuration = duration
      if (current !== null && current >= 0) state.lastPosition = current
      const playerState = numeric(info.playerState)
      if (playerState !== null) state.lastPlayerState = playerState
      const updatedDuration = state.lastDuration ?? 0
      if (current === null || updatedDuration <= 0) return null
      if (playerState === 0) return makePlayerEvent('ended', updatedDuration, updatedDuration)
      return makePlayerEvent('time', current, updatedDuration)
    }
    return null
  },
}
