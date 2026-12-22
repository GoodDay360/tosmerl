import type { ProviderAdapter, ProviderInbound } from './types'

export const superembedAdapter: ProviderAdapter = {
  id: 'superembed',
  name: 'SuperEmbed',
  supportedTypes: ['movie', 'tv'],
  capabilities: { progress: false, seek: false, resume: false, subtitles: false },
  sourceType: 'direct',
  allowedOrigins: ['https://multiembed.mov', 'https://streamingnow.mov'],
  buildEmbedUrl(source) {
    return source.url || null
  },
  parseData(): ProviderInbound | null {
    return null
  },
}
