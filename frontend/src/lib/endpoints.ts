import { api } from './http'
import { runtimeProviderName } from '@/providers/adapters/registry'
import type { AdminProvider, Episode, MediaType, Paged, ProgressView, TitleDetail } from './types'

export function titleRefFor(simklId: string | number): string {
  return `simkl:${String(simklId).replace(/^0+(?=\d)/, '')}`
}

export function normalizeSeasonEpisode(
  type: MediaType,
  season?: number | null,
  episode?: number | null,
): { season: number | null; episode: number | null } {
  if (type === 'movie') return { season: null, episode: null }
  return {
    season: season ?? null,
    episode: episode ?? null,
  }
}

export function hasProgressSlot(season?: number | null, episode?: number | null): boolean {
  return season !== null && season !== undefined && episode !== null && episode !== undefined
}

export function progressQuery(season?: number | null, episode?: number | null): Record<string, string> {
  const query: Record<string, string> = {}
  if (season !== null && season !== undefined) query.season = String(season)
  if (episode !== null && episode !== undefined) query.episode = String(episode)
  return query
}

export function seasonOrder(season: number): number {
  return season === 0 ? Number.MAX_SAFE_INTEGER : season
}

export function sortEpisodes(episodes: Episode[]): Episode[] {
  return episodes.slice().sort((a, b) => seasonOrder(a.season) - seasonOrder(b.season) || a.episode - b.episode)
}

export function matchProgressForEpisode(
  items: ProgressView[],
  titleRef: string,
  type: MediaType,
  season?: number | null,
  episode?: number | null,
): ProgressView | null {
  const normalized = normalizeSeasonEpisode(type, season, episode)
  return (
    items.find(
      (item) =>
        item.title_ref === titleRef &&
        (item.season ?? null) === normalized.season &&
        (item.episode ?? null) === normalized.episode,
    ) ?? null
  )
}

export async function findProgressForEpisode(
  titleRef: string,
  type: MediaType,
  season?: number | null,
  episode?: number | null,
): Promise<ProgressView | null> {
  try {
    for (let pageNumber = 1; pageNumber <= 1000; pageNumber++) {
      const page = await api.get<Paged<ProgressView>>('/progress', {
        view: 'history',
        title_ref: titleRef,
        type,
        limit: 100,
        page: pageNumber,
      })
      const match = matchProgressForEpisode(page.items ?? [], titleRef, type, season, episode)
      if (match) return match
      if (!page.has_more || !page.items?.length) return null
    }
    return null
  } catch {
    return null
  }
}

export async function findLatestProgressForTitle(titleRef: string, type: MediaType): Promise<ProgressView | null> {
  try {
    const page = await api.get<Paged<ProgressView>>('/progress', {
      view: 'history',
      title_ref: titleRef,
      type,
      limit: 1,
      page: 1,
    })
    return page.items?.[0] ?? null
  } catch {
    return null
  }
}

export async function fetchTitleDetail(type: MediaType, simklId: string): Promise<TitleDetail> {
  return api.get<TitleDetail>(`/titles/${type}/${encodeURIComponent(simklId)}`)
}

export function providerDisplayName(providerId: string): string {
  const runtimeName = runtimeProviderName(providerId)
  if (runtimeName) return runtimeName
  switch (providerId) {
    case 'framextv':
      return 'frameXTV'
    case 'anisrc':
      return 'AniSrc'
    case 'vidsrc':
      return 'VidSrc'
    case 'superembed':
      return 'SuperEmbed'
    case 'youtube':
      return 'YouTube'
    case 'vimeo':
      return 'Vimeo'
    case 'internet_archive':
      return 'Internet Archive'
    case 'personal_library':
      return 'Personal Library'
    case 'direct':
      return 'Direct'
    default:
      return providerId
  }
}

export function adminMappingProviders(providers: AdminProvider[]): AdminProvider[] {
  return providers.filter((provider) => provider.id !== 'framextv' && provider.supports_admin_mappings !== false)
}
