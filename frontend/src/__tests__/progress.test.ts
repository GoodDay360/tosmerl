import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ProgressTracker,
  decideResume,
  isClientTimestampFuture,
  isClientTimestampStale,
  isResumePositionReached,
  isWatched,
  planInitialResume,
  planSwitchResume,
  sanitizePosition,
  type ProgressPayload,
} from '@/lib/progress'
import type { Capabilities, ProgressView } from '@/lib/types'

const caps: Capabilities = { progress: true, seek: true, resume: true, subtitles: false }
const now = () => new Date('2026-12-22T12:00:00.000Z')

function makeTracker(overrides: Partial<ConstructorParameters<typeof ProgressTracker>[0]> = {}) {
  const save = vi.fn(async (_payload: ProgressPayload, _opts: { keepalive: boolean }) => ({ applied: true }))
  const tracker = new ProgressTracker({
    key: { titleRef: 'simkl:603', type: 'movie', season: null, episode: null },
    providerId: 'framextv',
    capabilities: caps,
    save,
    now,
    ...overrides,
  })
  return { tracker, save }
}

describe('ProgressTracker', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('saves every 10 seconds while playing with shared payload shape', async () => {
    const { tracker, save } = makeTracker()
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    const [payload, opts] = save.mock.calls[0]
    expect(payload).toMatchObject({
      titleRef: 'simkl:603',
      type: 'movie',
      season: null,
      episode: null,
      position_seconds: 10,
      duration_seconds: 100,
      watched: false,
      provider_id: 'framextv',
      client_updated_at: '2026-12-22T12:00:00.000Z',
    })
    expect(opts).toEqual({ keepalive: false })

    tracker.handleEvent({ event: 'time', position: 20, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(2)
    expect(save.mock.calls[1][0].position_seconds).toBe(20)
    tracker.destroy()
  })

  it('does not save on pause, seeked or ended between 10-second ticks', async () => {
    const { tracker, save } = makeTracker()
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 30, duration: 100 })
    tracker.handleEvent({ event: 'pause', position: 30, duration: 100 })
    tracker.handleEvent({ event: 'seeked', position: 70, duration: 100 })
    tracker.handleEvent({ event: 'pause', position: 70, duration: 100 })
    tracker.handleEvent({ event: 'seeked', position: 70, duration: 100 })
    await vi.runAllTicks()
    expect(save).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    expect(save.mock.calls[0][0].position_seconds).toBe(70)
    tracker.handleEvent({ event: 'ended', position: 100, duration: 100 })
    await vi.runAllTicks()
    expect(save).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(2)
    expect(save.mock.calls[1][0]).toMatchObject({ position_seconds: 100, watched: true })
    tracker.destroy()
  })

  it('marks watched at the 90% threshold and on ended', () => {
    expect(isWatched(89, 100)).toBe(false)
    expect(isWatched(90, 100)).toBe(true)
    expect(isWatched(0, 0)).toBe(false)
    expect(isWatched(0, 100, true)).toBe(true)
    expect(sanitizePosition(-3, 100)).toBe(0)
    expect(sanitizePosition(120, 100)).toBe(100)
  })

  it('never saves for trailers or no-progress providers', async () => {
    const trailer = makeTracker({ trailer: true })
    trailer.tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    trailer.tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    await vi.advanceTimersByTimeAsync(30_000)
    expect(trailer.save).not.toHaveBeenCalled()
    trailer.tracker.destroy()

    const archive = makeTracker({ capabilities: { progress: false, seek: false, resume: false, subtitles: false } })
    archive.tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    await vi.advanceTimersByTimeAsync(30_000)
    expect(archive.save).not.toHaveBeenCalled()
    expect(archive.tracker.buildPayload()).toBeNull()
    archive.tracker.destroy()
  })

  it('stops timers on destroy without an extra immediate save', async () => {
    const { tracker, save } = makeTracker()
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 15, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    tracker.handleEvent({ event: 'time', position: 25, duration: 100 })
    tracker.destroy()
    await vi.runAllTicks()
    await vi.advanceTimersByTimeAsync(30_000)
    expect(save).toHaveBeenCalledTimes(1)
  })

  it('queues the latest snapshot when an immediate flush arrives during an in-flight save', async () => {
    const resolvers: Array<() => void> = []
    const save = vi.fn((_payload: ProgressPayload, _opts: { keepalive: boolean }) => {
      if (!resolvers.length) {
        return new Promise<{ applied: boolean }>((resolve) => {
          resolvers.push(() => resolve({ applied: true }))
        })
      }
      return Promise.resolve({ applied: true })
    })
    const tracker = new ProgressTracker({
      key: { titleRef: 'simkl:603', type: 'movie', season: null, episode: null },
      providerId: 'framextv',
      capabilities: caps,
      save,
      now,
    })
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    tracker.handleEvent({ event: 'seeked', position: 42, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    const finish = resolvers.shift()
    finish?.()
    await vi.runAllTicks()
    expect(save).toHaveBeenCalledTimes(2)
    expect(save.mock.calls[1][0].position_seconds).toBe(42)
    tracker.destroy()
  })

  it('does not force an extra save when destroyed while a save is in flight', async () => {
    const resolvers: Array<() => void> = []
    const save = vi.fn((_payload: ProgressPayload, _opts: { keepalive: boolean }) => {
      if (!resolvers.length) {
        return new Promise<{ applied: boolean }>((resolve) => {
          resolvers.push(() => resolve({ applied: true }))
        })
      }
      return Promise.resolve({ applied: true })
    })
    const tracker = new ProgressTracker({
      key: { titleRef: 'simkl:53992', type: 'movie', season: null, episode: null },
      providerId: 'framextv',
      capabilities: caps,
      save,
      now,
    })
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 15, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    tracker.handleEvent({ event: 'time', position: 42, duration: 100 })
    tracker.destroy()
    expect(save).toHaveBeenCalledTimes(1)
    resolvers.shift()?.()
    await vi.runAllTicks()
    expect(save).toHaveBeenCalledTimes(1)
  })

  it('saves the latest position on the 10-second tick and can resume before 90%', async () => {
    const save = vi.fn(async (_payload: ProgressPayload, _opts: { keepalive: boolean }) => ({ applied: true }))
    const tracker = new ProgressTracker({
      key: { titleRef: 'simkl:11121', type: 'tv', season: 1, episode: 1 },
      providerId: 'framextv',
      capabilities: caps,
      save,
      now,
    })
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 35, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    tracker.destroy()
    await vi.runAllTicks()
    expect(save).toHaveBeenCalledTimes(1)
    expect(save.mock.calls[0][0]).toMatchObject({ position_seconds: 35, provider_id: 'framextv' })
    expect(save.mock.calls[0][1]).toEqual({ keepalive: false })
    const initial: ProgressView = {
      id: 'p',
      title_ref: 'simkl:11121',
      type: 'tv',
      season: 1,
      episode: 1,
      position_seconds: 35,
      duration_seconds: 100,
      watched: false,
    }
    expect(planSwitchResume(initial, { progress: true, resume: true, seek: true }, 35, 100)).toEqual({
      position: 35,
      unsupported: false,
      alreadyWatched: false,
    })
    expect(planSwitchResume(initial, { progress: true, resume: true, seek: true }, 95, 100)).toEqual({
      position: 0,
      unsupported: false,
      alreadyWatched: true,
    })
  })

  it('never resumes a watched title at the end; restart forces zero', () => {
    const watched: ProgressView = {
      id: 'w',
      title_ref: 'simkl:53992',
      type: 'movie',
      position_seconds: 100,
      duration_seconds: 100,
      watched: true,
    }
    const capsWithSeek = { progress: true, resume: true, seek: true }
    expect(planInitialResume(watched, capsWithSeek)).toEqual({ position: 0, unsupported: false, alreadyWatched: true })
    expect(planSwitchResume(watched, capsWithSeek, 100, 100)).toEqual({
      position: 0,
      unsupported: false,
      alreadyWatched: true,
    })
    const partial: ProgressView = { ...watched, position_seconds: 40, watched: false }
    expect(planInitialResume(partial, capsWithSeek)).toEqual({
      position: 40,
      unsupported: false,
      alreadyWatched: false,
    })
    expect(planInitialResume(partial, capsWithSeek, true)).toEqual({
      position: 0,
      unsupported: false,
      alreadyWatched: false,
    })
    expect(planSwitchResume(partial, capsWithSeek, 25, 100, true)).toEqual({
      position: 0,
      unsupported: false,
      alreadyWatched: false,
    })
    expect(planInitialResume(watched, { progress: true, resume: false, seek: true }).position).toBe(0)
  })

  it('drops late/stale server updates and future timestamps', () => {
    expect(isClientTimestampStale('2026-12-22T11:59:59.000Z', '2026-12-22T12:00:00.000Z')).toBe(true)
    expect(isClientTimestampStale('2026-12-22T12:00:01.000Z', '2026-12-22T12:00:00.000Z')).toBe(false)
    expect(isClientTimestampStale('2026-12-22T12:00:00.000Z', null)).toBe(false)
    const nowMs = Date.parse('2026-12-22T12:00:00.000Z')
    expect(isClientTimestampFuture('2026-12-22T12:05:01.000Z', nowMs)).toBe(true)
    expect(isClientTimestampFuture('2026-12-22T12:04:59.000Z', nowMs)).toBe(false)
    expect(isClientTimestampFuture('not-a-date', nowMs)).toBe(true)
  })

  it('decides resume only when supported and not watched', () => {
    const progress = (position: number, duration: number, watched = false): ProgressView => ({
      id: '1',
      title_ref: 'simkl:603',
      type: 'movie',
      position_seconds: position,
      duration_seconds: duration,
      watched,
    })
    expect(decideResume(progress(40, 100), { progress: true, resume: true })).toEqual({
      shouldResume: true,
      position: 40,
      alreadyWatched: false,
      unsupported: false,
    })
    expect(decideResume(progress(95, 100, true), caps)).toEqual({
      shouldResume: false,
      position: 0,
      alreadyWatched: true,
      unsupported: false,
    })
    expect(decideResume(progress(95, 100, false), caps)).toEqual({
      shouldResume: true,
      position: 95,
      alreadyWatched: false,
      unsupported: false,
    })
    expect(decideResume(progress(40, 100), { progress: true, resume: false })).toEqual({
      shouldResume: false,
      position: 0,
      alreadyWatched: false,
      unsupported: true,
    })
    expect(decideResume(null, caps).shouldResume).toBe(false)
  })

  it('suspends saves while hidden and resumes with the latest snapshot', async () => {
    const { tracker, save } = makeTracker()
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    tracker.suspend()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).not.toHaveBeenCalled()
    tracker.handleEvent({ event: 'time', position: 20, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).not.toHaveBeenCalled()
    tracker.resume()
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    expect(save.mock.calls[0][0].position_seconds).toBe(20)
    tracker.destroy()
  })

  it('detects when a switched player reached the resume timestamp', () => {
    expect(isResumePositionReached(0, 0)).toBe(true)
    expect(isResumePositionReached(0, 40)).toBe(false)
    expect(isResumePositionReached(39, 40)).toBe(true)
    expect(isResumePositionReached(42, 40)).toBe(true)
    expect(isResumePositionReached(43, 40)).toBe(false)
    expect(isResumePositionReached(99.9, 100, 100)).toBe(true)
    expect(isResumePositionReached(0, 50, 100)).toBe(false)
  })

  it('treats a cancelled save as unsaved and drops pending retries until the next tick', async () => {
    const save = vi.fn(async () => ({ cancelled: true }))
    const tracker = new ProgressTracker({
      key: { titleRef: 'simkl:603', type: 'movie', season: null, episode: null },
      providerId: 'framextv',
      capabilities: caps,
      save,
      now,
    })
    tracker.handleEvent({ event: 'play', position: 0, duration: 100 })
    tracker.handleEvent({ event: 'time', position: 10, duration: 100 })
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(1)
    // Position updates arriving during the cancelled save must not trigger an
    // immediate follow-up save.
    tracker.handleEvent({ event: 'time', position: 20, duration: 100 })
    await vi.runAllTicks()
    expect(save).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(10_000)
    expect(save).toHaveBeenCalledTimes(2)
    tracker.destroy()
  })
})
