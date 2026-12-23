import type { PostMessageConfig, PostMessageRule } from '@/lib/types'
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
  'source-change',
])

function matchesObject(
  row: Record<string, unknown>,
  expected: Record<string, unknown> | undefined,
): boolean {
  if (expected === undefined) return true
  if (!expected || typeof expected !== 'object' || Array.isArray(expected)) return false
  return Object.entries(expected).every(([key, value]) => row[key] === value)
}

function readPath(row: Record<string, unknown>, path: string): unknown {
  if (!path) return row
  let current: unknown = row
  for (const part of path.split('.')) {
    if (!current || typeof current !== 'object' || Array.isArray(current)) return undefined
    if (!(part in current)) return undefined
    current = (current as Record<string, unknown>)[part]
  }
  return current
}

function readField(
  row: Record<string, unknown>,
  path: string,
  payloadFallback: boolean,
): unknown {
  const value = readPath(row, path)
  if (value !== undefined || !payloadFallback || path.includes('.')) return value
  for (const containerKey of ['data', 'payload', 'detail']) {
    const container = row[containerKey]
    if (!container || typeof container !== 'object' || Array.isArray(container)) continue
    const nested = readPath(container as Record<string, unknown>, path)
    if (nested !== undefined) return nested
  }
  return undefined
}

function readNumeric(
  row: Record<string, unknown>,
  spec: string | string[] | undefined,
  payloadFallback: boolean,
): number | null {
  if (spec === undefined) return null
  for (const path of Array.isArray(spec) ? spec : [spec]) {
    const value = numeric(readField(row, path, payloadFallback))
    if (value !== null) return value
  }
  return null
}

function readString(
  row: Record<string, unknown>,
  spec: string | string[] | undefined,
  payloadFallback: boolean,
): string | null {
  if (spec === undefined) return null
  for (const path of Array.isArray(spec) ? spec : [spec]) {
    const value = readField(row, path, payloadFallback)
    if (typeof value === 'string' && value) return value
    if (typeof value === 'number' && Number.isFinite(value)) return String(value)
  }
  return null
}

function knownDuration(state: AdapterParseState): number {
  const value = state.lastDuration
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0
}

function ruleMatches(
  row: Record<string, unknown>,
  rule: PostMessageRule,
  payloadFallback: boolean,
): boolean {
  if (!rule.when) return true
  return Object.entries(rule.when).every(
    ([path, expected]) => readField(row, path, payloadFallback) === expected,
  )
}

function parseRule(
  row: Record<string, unknown>,
  rule: PostMessageRule,
  state: AdapterParseState,
  payloadFallback: boolean,
): ProviderInbound | null {
  const emit = rule.emit
  if (typeof emit !== 'string' || !KNOWN_EVENTS.has(emit)) return null
  if (emit === 'ignore') return null
  if (emit === 'ready') return { type: 'ready' }
  if (emit === 'error') {
    const message =
      (rule.message_field
        ? readString(row, rule.message_field, payloadFallback)
        : null) ??
      (typeof row.message === 'string' ? row.message : null) ??
      rule.message ??
      ''
    return { type: 'error', message }
  }
  if (emit === 'source-change') {
    const mediaType = readString(row, rule.media_type, payloadFallback)
    const externalId = readString(row, rule.external_id, payloadFallback)
    const season = readNumeric(row, rule.season, payloadFallback)
    const episode = readNumeric(row, rule.episode, payloadFallback)
    return {
      type: 'source-change',
      mediaType: mediaType ?? undefined,
      externalId: externalId ?? undefined,
      season: season !== null ? Math.trunc(season) : undefined,
      episode: episode !== null ? Math.trunc(episode) : undefined,
    }
  }
  let duration = knownDuration(state)
  if (rule.duration !== undefined) {
    const parsed = readNumeric(row, rule.duration, payloadFallback)
    if (parsed !== null && parsed > 0) {
      state.lastDuration = parsed
      duration = parsed
    }
  }
  if (emit === 'duration') {
    if (duration <= 0) return null
    if ((state.lastPosition ?? 0) > 0) {
      return makePlayerEvent('time', state.lastPosition ?? 0, duration) ?? { type: 'ready' }
    }
    return { type: 'ready' }
  }
  if (emit === 'ended') {
    if (duration <= 0) return { type: 'ready' }
    return makePlayerEvent('ended', duration, duration)
  }

  let position = state.lastPosition
  if (rule.position !== undefined) {
    const parsed = readNumeric(row, rule.position, payloadFallback)
    if (parsed === null || parsed < 0) {
      if (emit === 'time' || emit === 'seeked') return null
    } else {
      state.lastPosition = parsed
      position = parsed
    }
  }
  if (emit === 'time' || emit === 'seeked') {
    if (position === undefined) return null
    if (duration <= 0) return { type: 'ready' }
    return makePlayerEvent(emit, position, duration)
  }
  if (emit === 'play' || emit === 'pause') {
    if (duration <= 0) return { type: 'ready' }
    return makePlayerEvent(emit, position ?? 0, duration)
  }
  return null
}

function parseRules(
  config: PostMessageConfig,
  row: Record<string, unknown>,
  event: string,
  state: AdapterParseState,
): ProviderInbound | null {
  const rules = config.rules
  if (!Array.isArray(rules)) return null
  const payloadFallback = config.payload_fallback === true
  for (const rule of rules) {
    if (!rule || typeof rule !== 'object' || rule.event !== event) continue
    if (!ruleMatches(row, rule, payloadFallback)) continue
    return parseRule(row, rule, state, payloadFallback)
  }
  return null
}

function eventNameOf(config: PostMessageConfig, row: Record<string, unknown>): string | null {
  const fields =
    Array.isArray(config.event_fields) && config.event_fields.length
      ? config.event_fields
      : [config.event_field ?? 'event']
  for (const field of fields) {
    if (typeof field !== 'string' || !field) continue
    const raw = row[field]
    if (typeof raw !== 'string' || !raw) continue
    const prefix = typeof config.event_prefix === 'string' ? config.event_prefix : ''
    if (prefix && raw.startsWith(prefix)) return raw.slice(prefix.length)
    return raw
  }
  return null
}

function parseLegacyEvents(
  config: PostMessageConfig,
  row: Record<string, unknown>,
  errorMessage: (info: unknown) => string,
  state: AdapterParseState,
): ProviderInbound | null {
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
    const message =
      typeof info === 'string' ? info : typeof row.message === 'string' ? row.message : ''
    return { type: 'error', message: errorMessage(info) || message }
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

export function parsePostMessageData(
  config: PostMessageConfig | undefined,
  data: unknown,
  state: AdapterParseState = {},
): ProviderInbound | null {
  if (!config || typeof config !== 'object') return null
  const row = parseMessageData(data)
  if (!row) return null
  if (!matchesObject(row, config.match)) return null

  if (Array.isArray(config.rules)) {
    const event = eventNameOf(config, row)
    if (!event) return null
    return parseRules(config, row, event, state)
  }
  return parseLegacyEvents(config, row, () => '', state)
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
