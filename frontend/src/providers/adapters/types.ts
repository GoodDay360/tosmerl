export type PlayerEventName = 'play' | 'pause' | 'time' | 'seeked' | 'ended'

export interface PlayerEvent {
  event: PlayerEventName
  position: number
  duration: number
}

export type ProviderInbound =
  | { type: 'player'; event: PlayerEvent }
  | { type: 'source-change'; mediaType?: string; externalId?: string; season?: number; episode?: number }
  | { type: 'ready' }
  | { type: 'autoplay-preference'; enabled: boolean }
  | { type: 'error'; message?: string }

export interface AdapterParseState {
  lastPosition?: number
  lastDuration?: number
  lastPlayerState?: number
}

export interface ProviderAdapter {
  id: string
  name: string
  supportedTypes: MediaType[]
  capabilities: Capabilities
  sourceType: 'direct'
  allowedOrigins: readonly string[]
  externalAudioSwitch?: boolean
  readyOnLoad?: boolean
  buildEmbedUrl(source: ResolveSource): string | null
  buildCommandMessage?: (name: string, payload?: Record<string, unknown>) => unknown | null
  createState?: () => AdapterParseState
  parseData(data: unknown, state?: AdapterParseState): ProviderInbound | null
}

import type { Capabilities, MediaType, ResolveSource } from '@/lib/types'

export const ALL_PLAYER_EVENTS: readonly PlayerEventName[] = ['play', 'pause', 'time', 'seeked', 'ended']

export function isValidPlayerEvent(value: unknown): value is PlayerEvent {
  if (!value || typeof value !== 'object') return false
  const candidate = value as Record<string, unknown>
  const eventName = candidate.event
  if (typeof eventName !== 'string' || !(ALL_PLAYER_EVENTS as readonly string[]).includes(eventName)) return false
  const position = candidate.position
  const duration = candidate.duration
  if (typeof position !== 'number' || typeof duration !== 'number') return false
  if (!Number.isFinite(position) || !Number.isFinite(duration)) return false
  if (duration <= 0 || position < 0) return false
  if (position > duration + 1) return false
  return true
}

export function normalizePlayerEvent(event: PlayerEvent): PlayerEvent {
  return {
    event: event.event,
    position: Math.min(Math.max(event.position, 0), event.duration),
    duration: event.duration,
  }
}

export function parseMessageData(data: unknown): Record<string, unknown> | null {
  if (typeof data === 'string') {
    try {
      const parsed = JSON.parse(data) as unknown
      return parsed && typeof parsed === 'object' ? (parsed as Record<string, unknown>) : null
    } catch {
      return null
    }
  }
  return data && typeof data === 'object' ? (data as Record<string, unknown>) : null
}

export function numeric(value: unknown): number | null {
  if (typeof value === 'number' && Number.isFinite(value)) return value
  if (typeof value === 'string' && value.trim() !== '') {
    const n = Number(value)
    if (Number.isFinite(n)) return n
  }
  return null
}

export function makePlayerEvent(event: PlayerEventName, position: number, duration: number): ProviderInbound | null {
  if (!Number.isFinite(position) || !Number.isFinite(duration) || duration <= 0) return null
  if (position < 0 || position > duration + 1) return null
  const normalized = normalizePlayerEvent({ event, position, duration })
  if (normalized.position < 0 || normalized.duration <= 0) return null
  return { type: 'player', event: normalized }
}
