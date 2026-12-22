import type { ProviderAdapter, ProviderInbound } from './types'

export const vidsrcAdapter: ProviderAdapter = {
  id: 'vidsrc',
  name: 'VidSrc',
  supportedTypes: ['movie', 'tv'],
  capabilities: { progress: false, seek: false, resume: false, subtitles: false },
  sourceType: 'direct',
  allowedOrigins: ['https://vidsrc.to'],
  buildEmbedUrl(source) {
    return source.url || null
  },
  parseData(): ProviderInbound | null {
    return null
  },
}
