import type { ProviderAdapter } from './types'

export const internetArchiveAdapter: ProviderAdapter = {
  id: 'internet_archive',
  name: 'Internet Archive',
  supportedTypes: ['movie', 'tv', 'anime'],
  capabilities: { progress: false, seek: false, resume: false, subtitles: false },
  sourceType: 'direct',
  allowedOrigins: ['https://archive.org'],
  buildEmbedUrl(source) {
    if (source.url) return source.url
    if (!source.video_id) return null
    if (!/^[A-Za-z0-9._-]{1,200}$/.test(source.video_id)) return null
    return `https://archive.org/embed/${source.video_id}`
  },
  parseData() {
    return null
  },
}
