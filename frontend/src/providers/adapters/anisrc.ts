import type { AdapterParseState, ProviderAdapter, ProviderInbound } from './types'
import { makePlayerEvent, numeric, parseMessageData } from './types'

function payloadOf(row: Record<string, unknown>): Record<string, unknown> {
  const nested = row.data ?? row.payload ?? row.detail
  return nested && typeof nested === 'object' ? (nested as Record<string, unknown>) : row
}

export const anisrcAdapter: ProviderAdapter = {
  id: 'anisrc',
  name: 'AniSrc',
  supportedTypes: ['anime'],
  capabilities: { progress: true, seek: false, resume: false, subtitles: true },
  sourceType: 'direct',
  allowedOrigins: ['https://anisrc.ru'],
  externalAudioSwitch: true,
  readyOnLoad: true,
  createState() {
    return {}
  },
  buildEmbedUrl(source) {
    return source.url || null
  },
  parseData(data, state: AdapterParseState = {}): ProviderInbound | null {
    const row = parseMessageData(data)
    if (!row) return null
    const type = typeof row.type === 'string' ? row.type : ''
    if (type === 'PLAYER_TITLE' || type === 'TV_INFO' || type === 'PLAYER_LOADER' || type === 'PLAYER_UI') {
      return { type: 'ready' }
    }
    if (type !== 'PLAYER_EVENT') return null
    const payload = payloadOf(row)
    const currentTime = numeric(
      payload.player_progress ?? payload.playerProgress ?? payload.currentTime ?? row.player_progress,
    )
    const duration = numeric(
      payload.player_duration ?? payload.playerDuration ?? payload.duration ?? row.player_duration,
    )
    if (currentTime !== null) state.lastPosition = currentTime
    if (duration !== null && duration > 0) state.lastDuration = duration
    const position = currentTime ?? state.lastPosition ?? 0
    const total = duration ?? state.lastDuration ?? 0
    if (total <= 0) return null

    const statusRaw = payload.player_status ?? payload.playerStatus ?? payload.status ?? row.player_status
    const status = typeof statusRaw === 'string' ? statusRaw.toLowerCase() : ''
    if (status === 'completed' || status === 'ended') return makePlayerEvent('ended', total, total)
    if (status === 'seeked' || status === 'seek') return makePlayerEvent('seeked', position, total)
    if (status === 'paused' || status === 'pause') return makePlayerEvent('pause', position, total)
    if (status === 'playing' || status === 'play') {
      const event = state.lastPlayerState === 1 ? 'time' : 'play'
      state.lastPlayerState = 1
      return makePlayerEvent(event, position, total)
    }
    if (status === 'buffering' || status === 'waiting') return null
    if (currentTime !== null && duration !== null) return makePlayerEvent('time', currentTime, duration)
    return null
  },
}
