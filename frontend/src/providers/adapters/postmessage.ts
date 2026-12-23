import type { PostMessageConfig } from '@/lib/types'
import type { AdapterParseState, ProviderInbound } from './types'
import { makePlayerEvent, numeric, parseMessageData } from './types'

const KNOWN_EVENTS = new Set([
  'play',
  'pause',
  'ended',
  'time',
  'seeked',
  'duration',
  'error',
  'ready',
  'ignore',
])

function matchesConfig(row: Record<string, unknown>, config: PostMessageConfig): boolean {
  const match = config.match
  if (match === undefined) return true
  if (!match || typeof match !== 'object' || Array.isArray(match)) return false
  return Object.entries(match).every(([key, expected]) => row[key] === expected)
}

function knownDuration(state: AdapterParseState): number {
  const value = state.lastDuration
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0
}

export function parsePostMessageData(
  config: PostMessageConfig | undefined,
  data: unknown,
  state: AdapterParseState = {},
): ProviderInbound | null {
  if (!config || typeof config !== 'object') return null
  const row = parseMessageData(data)
  if (!row) return null
  if (!matchesConfig(row, config)) return null

  const eventField =
    typeof config.event_field === 'string' && config.event_field ? config.event_field : 'event'
  const rawEvent = row[eventField]
  if (typeof rawEvent !== 'string' || !rawEvent) return null
  const events = config.events
  if (!events || typeof events !== 'object' || !(rawEvent in events)) return null
  const mapped = events[rawEvent]
  if (typeof mapped !== 'string' || !KNOWN_EVENTS.has(mapped)) return null

  const dataField =
    typeof config.data_field === 'string' && config.data_field ? config.data_field : 'info'
  const info = row[dataField]

  if (mapped === 'ignore') return null
  if (mapped === 'ready') return { type: 'ready' }
  if (mapped === 'error') {
    return {
      type: 'error',
      message: typeof info === 'string' ? info : typeof row.message === 'string' ? row.message : '',
    }
  }
  if (mapped === 'duration') {
    const duration = numeric(info)
    if (duration === null || duration <= 0) return null
    state.lastDuration = duration
    if ((state.lastPosition ?? 0) > 0) {
      return makePlayerEvent('time', state.lastPosition ?? 0, duration) ?? { type: 'ready' }
    }
    return { type: 'ready' }
  }
  if (mapped === 'time' || mapped === 'seeked') {
    const position = numeric(info)
    if (position === null || position < 0) return null
    state.lastPosition = position
    const duration = knownDuration(state)
    if (duration > 0) return makePlayerEvent(mapped, position, duration)
    return { type: 'ready' }
  }
  if (mapped === 'play' || mapped === 'pause') {
    const duration = knownDuration(state)
    if (duration > 0) return makePlayerEvent(mapped, state.lastPosition ?? 0, duration)
    return { type: 'ready' }
  }
  if (mapped === 'ended') {
    const duration = state.lastDuration ?? numeric(info) ?? 0
    if (duration > 0) return makePlayerEvent('ended', duration, duration)
    return { type: 'ready' }
  }
  return null
}

export function buildPostMessageCommand(
  config: PostMessageConfig | undefined,
  name: string,
  payload: Record<string, unknown> = {},
): Record<string, unknown> | null {
  if (!config || typeof config !== 'object') return null
  const commands = config.commands
  if (!commands || typeof commands !== 'object') return null
  const command = commands[name]
  if (!command || typeof command !== 'object') return null
  const template = command.message
  if (!template || typeof template !== 'object' || Array.isArray(template)) return null
  const message: Record<string, unknown> = { ...template }
  if (typeof command.value_field === 'string' && command.value_field) {
    const raw = name === 'seek' ? payload.time : payload.value ?? payload.time
    const value = numeric(raw)
    if (value === null) return null
    message[command.value_field] = value
  }
  return message
}
