import { beforeEach, describe, expect, it, vi } from 'vitest'
import { api, apiFetch } from '@/lib/http'
import {
  adminMappingProviders,
  findProgressForEpisode,
  hasProgressSlot,
  listProgressForTitle,
  matchProgressForEpisode,
  matchProgressForSlot,
  progressQuery,
  progressSlotKey,
  setProgressWatched,
  sortEpisodes,
} from '@/lib/endpoints'
import type { AdminProvider, Episode, ProgressView } from '@/lib/types'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn() },
  apiFetch: vi.fn(),
}))

const mockedGet = vi.mocked(api.get)
const mockedFetch = vi.mocked(apiFetch)

function pv(overrides: Partial<ProgressView> = {}): ProgressView {
  return {
    id: 'p',
    title_ref: 'simkl:1',
    type: 'tv',
    season: 1,
    episode: 1,
    position_seconds: 10,
    duration_seconds: 100,
    watched: false,
    ...overrides,
  }
}

describe('progress lookup', () => {
  beforeEach(() => {
    mockedGet.mockReset()
  })

  it('queries by title_ref and type and paginates past the first 100 items', async () => {
    const firstPage = Array.from({ length: 100 }, (_, i) => pv({ id: `p${i}`, episode: i + 2 }))
    const target = pv({ id: 'target', season: 0, episode: 5, position_seconds: 77 })
    mockedGet
      .mockResolvedValueOnce({ items: firstPage, page: 1, limit: 100, has_more: true })
      .mockResolvedValueOnce({ items: [target], page: 2, limit: 100, has_more: false })

    const result = await findProgressForEpisode('simkl:1', 'tv', 0, 5)
    expect(result).toEqual(target)
    expect(mockedGet).toHaveBeenCalledTimes(2)
    expect(mockedGet.mock.calls[0][1]).toEqual({
      view: 'history',
      title_ref: 'simkl:1',
      type: 'tv',
      limit: 100,
      page: 1,
    })
    expect(mockedGet.mock.calls[1][1]).toEqual({
      view: 'history',
      title_ref: 'simkl:1',
      type: 'tv',
      limit: 100,
      page: 2,
    })
  })

  it('returns null when no page has a matching episode', async () => {
    mockedGet.mockResolvedValueOnce({ items: [pv({ episode: 2 })], page: 1, limit: 100, has_more: false })
    await expect(findProgressForEpisode('simkl:1', 'tv', 1, 5)).resolves.toBeNull()
    expect(mockedGet).toHaveBeenCalledTimes(1)
  })

  it('matches movie and season-0 entries explicitly', () => {
    const movie = pv({ type: 'movie', season: null, episode: null })
    expect(matchProgressForEpisode([movie], 'simkl:1', 'movie')).toEqual(movie)
    const special = pv({ season: 0, episode: 1 })
    expect(matchProgressForEpisode([special], 'simkl:1', 'tv', 0, 1)).toEqual(special)
    expect(progressSlotKey(null, null)).toBe(':')
    expect(progressSlotKey(0, 1)).toBe('0:1')
    expect(matchProgressForSlot([movie], 'simkl:1', 'movie', null, null)).toEqual(movie)
    expect(matchProgressForSlot([special], 'simkl:1', 'tv', 0, 1)).toEqual(special)
  })
})

describe('manual watched progress', () => {
  beforeEach(() => {
    mockedGet.mockReset()
    mockedFetch.mockReset()
  })

  it('lists every progress page for one title and ignores other titles', async () => {
    const first = Array.from({ length: 100 }, (_, i) => pv({ id: `p${i}`, episode: i + 1, title_ref: 'simkl:1' }))
    const second = [pv({ id: 'p100', episode: 101, title_ref: 'simkl:1' }), pv({ id: 'other', title_ref: 'simkl:2' })]
    mockedGet
      .mockResolvedValueOnce({ items: first, page: 1, limit: 100, has_more: true })
      .mockResolvedValueOnce({ items: second, page: 2, limit: 100, has_more: false })

    const items = await listProgressForTitle('simkl:1', 'tv')
    expect(items).toHaveLength(101)
    expect(items.every((item) => item.title_ref === 'simkl:1')).toBe(true)
    expect(mockedGet).toHaveBeenCalledTimes(2)
  })

  it('marks watched preserving position and resets position when unmarking', async () => {
    const existing = pv({ position_seconds: 40, duration_seconds: 100, watched: false })
    const watched = pv({ position_seconds: 40, duration_seconds: 100, watched: true })
    mockedFetch.mockResolvedValueOnce({ applied: true, progress: watched })
    const marked = await setProgressWatched({
      titleRef: 'simkl:1',
      type: 'tv',
      season: 1,
      episode: 1,
      watched: true,
      existing,
    })
    expect(marked).toEqual(watched)
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          title_ref: 'simkl:1',
          type: 'tv',
          season: 1,
          episode: 1,
          position_seconds: 40,
          duration_seconds: 100,
          watched: true,
        }),
      }),
    )

    const unwatched = pv({ position_seconds: 0, duration_seconds: null, watched: false })
    mockedFetch.mockResolvedValueOnce({ applied: true, progress: unwatched })
    const result = await setProgressWatched({
      titleRef: 'simkl:1',
      type: 'tv',
      season: 1,
      episode: 1,
      watched: false,
      existing: watched,
    })
    expect(result).toEqual(unwatched)
    expect(mockedFetch).toHaveBeenLastCalledWith(
      '/progress',
      expect.objectContaining({
        method: 'PUT',
        body: expect.objectContaining({
          position_seconds: 0,
          duration_seconds: null,
          watched: false,
        }),
      }),
    )
  })

  it('returns null when the website rejects progress for an unfavorited title', async () => {
    mockedFetch.mockResolvedValueOnce({ applied: false, progress: null })
    await expect(
      setProgressWatched({
        titleRef: 'simkl:1',
        type: 'movie',
        watched: true,
      }),
    ).resolves.toBeNull()
  })
})

describe('season 0 and query helpers', () => {
  const ep = (season: number, episode: number): Episode => ({ season, episode, title: `S${season}E${episode}` })

  it('includes season 0 in watch/progress queries', () => {
    expect(progressQuery(0, 1)).toEqual({ season: '0', episode: '1' })
    expect(progressQuery(null, null)).toEqual({})
    expect(hasProgressSlot(0, 1)).toBe(true)
    expect(hasProgressSlot(null, 1)).toBe(false)
    expect(sortEpisodes([ep(0, 1), ep(2, 1), ep(1, 1)]).map((e) => `${e.season}-${e.episode}`)).toEqual([
      '1-1',
      '2-1',
      '0-1',
    ])
  })
})

describe('admin mapping provider list', () => {
  it('includes personal_library and mapping adapters but excludes frameXTV', () => {
    const provider = (id: string, supports = true): AdminProvider => ({
      id,
      name: id,
      priority: 10,
      supported_types: ['movie', 'tv', 'anime'],
      source_type: 'direct',
      capabilities: { progress: true, seek: true, resume: true, subtitles: false },
      allowed_origins: [],
      enabled: true,
      supports_admin_mappings: supports,
    })
    const result = adminMappingProviders([
      provider('framextv', false),
      provider('youtube'),
      provider('personal_library'),
      provider('blocked', false),
    ])
    expect(result.map((p) => p.id)).toEqual(['youtube', 'personal_library'])
  })
})
