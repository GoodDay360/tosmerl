import type { Capabilities, MediaType, ProgressView } from './types'
import type { PlayerEvent } from '@/providers/adapters/types'

export interface ProgressKey {
  titleRef: string
  type: MediaType
  season?: number | null
  episode?: number | null
}

export interface ProgressPayload extends ProgressKey {
  position_seconds: number
  duration_seconds: number | null
  watched: boolean
  provider_id: string
  client_updated_at: string
}

export interface ProgressSaveResult {
  applied?: boolean
  progress?: ProgressView
  /** The save was dropped because newer progress exists on the server. */
  cancelled?: boolean
}

export interface ProgressTrackerOptions {
  key: ProgressKey
  providerId: string
  capabilities: Capabilities
  trailer?: boolean
  save: (payload: ProgressPayload, options: { keepalive: boolean }) => Promise<ProgressSaveResult | void>
  now?: () => Date
  intervalMs?: number
}

export function isWatched(position: number, duration: number, ended = false): boolean {
  if (ended) return true
  return Number.isFinite(position) && Number.isFinite(duration) && duration > 0 && position / duration >= 0.9
}

export function sanitizePosition(position: number, duration: number): number {
  if (!Number.isFinite(position) || position < 0) return 0
  if (Number.isFinite(duration) && duration > 0) return Math.min(position, duration)
  return position
}

export function isClientTimestampStale(incomingIso: string, storedIso: string | null | undefined): boolean {
  if (!storedIso) return false
  const incoming = Date.parse(incomingIso)
  const stored = Date.parse(storedIso)
  if (Number.isNaN(incoming) || Number.isNaN(stored)) return false
  return incoming <= stored
}

export function isClientTimestampFuture(
  incomingIso: string,
  nowMs: number = Date.now(),
  maxAheadMs = 5 * 60 * 1000,
): boolean {
  const incoming = Date.parse(incomingIso)
  if (Number.isNaN(incoming)) return true
  return incoming > nowMs + maxAheadMs
}

export interface ResumeDecision {
  shouldResume: boolean
  position: number
  alreadyWatched: boolean
  unsupported: boolean
}

export function decideResume(
  progress: ProgressView | null | undefined,
  capabilities: Pick<Capabilities, 'progress' | 'resume'>,
): ResumeDecision {
  if (!progress || progress.position_seconds === null || progress.position_seconds === undefined) {
    return { shouldResume: false, position: 0, alreadyWatched: false, unsupported: false }
  }
  const duration = progress.duration_seconds ?? 0
  const watched = progress.watched || (duration > 0 && progress.position_seconds / duration >= 0.9)
  if (watched) return { shouldResume: false, position: 0, alreadyWatched: true, unsupported: false }
  if (progress.position_seconds <= 0)
    return { shouldResume: false, position: 0, alreadyWatched: false, unsupported: false }
  if (!capabilities.progress || !capabilities.resume) {
    return { shouldResume: false, position: 0, alreadyWatched: false, unsupported: true }
  }
  return { shouldResume: true, position: progress.position_seconds, alreadyWatched: false, unsupported: false }
}

export class ProgressTracker {
  private readonly opts: ProgressTrackerOptions
  private timer: ReturnType<typeof setInterval> | null = null
  private latest: { position: number; duration: number; ended: boolean } | null = null
  private lastSavedSignature: string | null = null
  private saving = false
  private pending = false
  private pendingKeepalive = false
  private suspended = false
  private destroyed = false

  constructor(opts: ProgressTrackerOptions) {
    this.opts = opts
  }

  get enabled(): boolean {
    return !this.opts.trailer && this.opts.capabilities.progress
  }

  handleEvent(event: PlayerEvent): void {
    if (!this.enabled || this.destroyed) return
    if (!Number.isFinite(event.position) || !Number.isFinite(event.duration) || event.duration <= 0) return
    const position = sanitizePosition(event.position, event.duration)
    this.latest = { position, duration: event.duration, ended: event.event === 'ended' }
    // Only the 10-second interval saves progress; pause/seek/ended just update
    // the latest snapshot so rapid events cannot spam the server.
    if (!this.suspended) this.startTimer()
  }

  startTimer(): void {
    if (!this.enabled || this.destroyed || this.suspended || this.timer) return
    this.timer = setInterval(() => {
      void this.flush(false)
    }, this.opts.intervalMs ?? 10_000)
  }

  stopTimer(): void {
    if (this.timer) {
      clearInterval(this.timer)
      this.timer = null
    }
  }

  /** Pause background saves while the tab/device is inactive or syncing. */
  suspend(): void {
    if (this.destroyed) return
    this.suspended = true
    this.stopTimer()
  }

  resume(): void {
    if (this.destroyed || !this.suspended) return
    this.suspended = false
    if (this.latest) this.startTimer()
  }

  destroy(): void {
    if (this.destroyed) return
    this.stopTimer()
    this.destroyed = true
  }

  buildPayload(): ProgressPayload | null {
    if (!this.latest || !this.enabled) return null
    const now = this.opts.now ? this.opts.now() : new Date()
    const position = this.latest.ended ? this.latest.duration : this.latest.position
    return {
      titleRef: this.opts.key.titleRef,
      type: this.opts.key.type,
      season: this.opts.key.season ?? null,
      episode: this.opts.key.episode ?? null,
      position_seconds: sanitizePosition(position, this.latest.duration),
      duration_seconds: this.latest.duration,
      watched: isWatched(position, this.latest.duration, this.latest.ended),
      provider_id: this.opts.providerId,
      client_updated_at: now.toISOString(),
    }
  }

  private async flush(keepalive: boolean, force = false): Promise<void> {
    if (!this.enabled || this.suspended || this.destroyed) return
    const payload = this.buildPayload()
    if (!payload) return
    const signature = `${payload.position_seconds}|${payload.duration_seconds}|${payload.watched}`
    if (signature === this.lastSavedSignature && !force) return
    if (this.saving) {
      this.pending = true
      this.pendingKeepalive = this.pendingKeepalive || keepalive
      return
    }
    this.saving = true
    this.lastSavedSignature = signature
    let cancelled = false
    try {
      const result = await this.opts.save(payload, { keepalive })
      cancelled = Boolean(result?.cancelled)
      if (cancelled) this.lastSavedSignature = null
    } catch {
      // Keep lastSavedSignature cleared so the next cadence/flush retries the latest value.
      this.lastSavedSignature = null
    } finally {
      this.saving = false
      if (this.pending) {
        const keepaliveNext = this.pendingKeepalive || this.destroyed
        this.pending = false
        this.pendingKeepalive = false
        if (!cancelled && !this.destroyed) void this.flush(keepaliveNext, true)
      }
    }
  }
}

export interface ResumePlan {
  position: number
  unsupported: boolean
  alreadyWatched: boolean
}

export function planInitialResume(
  progress: ProgressView | null | undefined,
  capabilities: Pick<Capabilities, 'progress' | 'resume' | 'seek'>,
  restart = false,
): ResumePlan {
  if (restart) return { position: 0, unsupported: false, alreadyWatched: Boolean(progress?.watched) }
  if (progress?.watched) return { position: 0, unsupported: false, alreadyWatched: true }
  const decision = decideResume(progress, capabilities)
  return {
    position: decision.shouldResume ? decision.position : 0,
    unsupported: decision.unsupported,
    alreadyWatched: decision.alreadyWatched,
  }
}

export function planSwitchResume(
  initialProgress: ProgressView | null | undefined,
  capabilities: Pick<Capabilities, 'progress' | 'resume' | 'seek'>,
  latestPosition: number,
  latestDuration: number,
  restart = false,
): ResumePlan {
  if (restart) return { position: 0, unsupported: false, alreadyWatched: Boolean(initialProgress?.watched) }
  if (initialProgress?.watched) return { position: 0, unsupported: false, alreadyWatched: true }
  if (latestPosition > 0) {
    if (latestDuration > 0 && latestPosition / latestDuration >= 0.9) {
      return { position: 0, unsupported: false, alreadyWatched: true }
    }
    if (capabilities.progress && capabilities.resume && capabilities.seek) {
      return { position: latestPosition, unsupported: false, alreadyWatched: false }
    }
    return { position: 0, unsupported: true, alreadyWatched: false }
  }
  return planInitialResume(initialProgress, capabilities, restart)
}

export const RESUME_POSITION_TOLERANCE_SECONDS = 2

/**
 * True once a freshly switched/loaded player reported a position at the
 * resume timestamp we asked it to seek to. Until then, position events from
 * the new provider (typically 0) must not overwrite saved progress.
 */
export function isResumePositionReached(position: number, target: number, duration = 0): boolean {
  if (!Number.isFinite(target) || target <= 0) return true
  if (!Number.isFinite(position) || position < 0) return false
  if (Math.abs(position - target) <= RESUME_POSITION_TOLERANCE_SECONDS) return true
  if (
    Number.isFinite(duration) &&
    duration > 0 &&
    target >= duration - RESUME_POSITION_TOLERANCE_SECONDS &&
    position >= duration - RESUME_POSITION_TOLERANCE_SECONDS
  ) {
    return true
  }
  return false
}
