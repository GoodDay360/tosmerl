import type { ProviderAdapter, ProviderInbound } from './types'
import { makePlayerEvent, numeric, parseMessageData } from './types'

export const vimeoAdapter: ProviderAdapter = {
  id: 'vimeo',
  name: 'Vimeo',
  supportedTypes: ['movie', 'tv', 'anime'],
  capabilities: { progress: true, seek: true, resume: true, subtitles: false },
  sourceType: 'direct',
  allowedOrigins: ['https://player.vimeo.com'],
  buildEmbedUrl(source) {
    if (source.url) return source.url
    if (!source.video_id || !/^\d+$/.test(source.video_id)) return null
    return `https://player.vimeo.com/video/${source.video_id}?controls=1`
  },
  parseData(data): ProviderInbound | null {
    const row = parseMessageData(data)
    if (!row) return null
    const event = row.event
    if (typeof event !== 'string') return null
    const payload = parseMessageData(row.data) ?? row
    const duration = numeric(payload.duration)
    const seconds = numeric(payload.seconds)
    if (event === 'error') return { type: 'error', message: String(payload.message ?? 'vimeo-error') }
    if (event === 'ready') return { type: 'ready' }
    if (event === 'ended') {
      if (duration !== null && duration > 0) return makePlayerEvent('ended', duration, duration)
      if (seconds !== null && seconds > 0) return makePlayerEvent('ended', seconds, seconds)
      return null
    }
    if (event === 'timeupdate') {
      if (seconds === null || duration === null) return null
      return makePlayerEvent('time', seconds, duration)
    }
    if (event === 'play' || event === 'pause' || event === 'seeked') {
      if (seconds === null || duration === null) {
        if (duration !== null && duration > 0 && seconds === null) return makePlayerEvent(event, 0, duration)
        return null
      }
      return makePlayerEvent(event, seconds, duration)
    }
    return null
  },
}
