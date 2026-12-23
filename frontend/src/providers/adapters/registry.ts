import { api } from '@/lib/http'
import type { MediaType, ProviderInfo, ResolveSource } from '@/lib/types'
import type { AdapterParseState, ProviderAdapter, ProviderInbound } from './types'
import { buildPostMessageCommand, parsePostMessageData } from './postmessage'
import { frameXtvAdapter } from './frameXtv'
import { anisrcAdapter } from './anisrc'
import { vidsrcAdapter } from './vidsrc'
import { superembedAdapter } from './superembed'
import { youtubeAdapter } from './youtube'
import { vimeoAdapter } from './vimeo'
import { internetArchiveAdapter } from './internetArchive'

export const adapters: readonly ProviderAdapter[] = [
  frameXtvAdapter,
  anisrcAdapter,
  vidsrcAdapter,
  superembedAdapter,
  youtubeAdapter,
  vimeoAdapter,
  internetArchiveAdapter,
]

// Effective provider metadata from the backend (`GET /providers`). This is
// authoritative for the installed provider catalog, including providers added
// by an admin sync, while built-in adapters keep their message parsers.
let runtimeProviders: Record<string, ProviderInfo> = {}
let registryPromise: Promise<void> | null = null

export function setRuntimeProviders(items: readonly ProviderInfo[]): void {
  const next: Record<string, ProviderInfo> = {}
  for (const item of items) {
    if (item && typeof item.id === 'string') next[item.id] = item
  }
  runtimeProviders = next
}

export function resetProviderRegistry(): void {
  runtimeProviders = {}
  registryPromise = null
}

export function runtimeProviderName(id: string): string | null {
  const name = runtimeProviders[id]?.name
  return typeof name === 'string' && name.trim() ? name : null
}

export function ensureProviderRegistry(): Promise<void> {
  if (!registryPromise) {
    registryPromise = api
      .get<{ items?: ProviderInfo[] }>('/providers')
      .then((response) => setRuntimeProviders(response?.items ?? []))
      .catch(() => {
        /* built-in adapters remain available */
      })
  }
  return registryPromise
}

function builtinAdapter(id: string): ProviderAdapter | null {
  return adapters.find((adapter) => adapter.id === id) ?? null
}

function runtimeAdapter(info: ProviderInfo): ProviderAdapter {
  const builtin = builtinAdapter(info.adapter ?? info.id) ?? builtinAdapter(info.id)
  const postmessage = info.postmessage
  const hasPostMessageCommands = Boolean(
    postmessage &&
      postmessage.commands &&
      typeof postmessage.commands === 'object' &&
      Object.keys(postmessage.commands).length,
  )
  return {
    id: info.id,
    name: info.name,
    supportedTypes: (info.supported_types?.length
      ? info.supported_types
      : (builtin?.supportedTypes ?? [])) as MediaType[],
    capabilities: info.capabilities ??
      builtin?.capabilities ?? { progress: false, seek: false, resume: false, subtitles: false },
    sourceType: 'direct',
    allowedOrigins: info.allowed_origins?.length ? info.allowed_origins : (builtin?.allowedOrigins ?? []),
    externalAudioSwitch: info.external_audio_switch ?? builtin?.externalAudioSwitch,
    readyOnLoad: postmessage?.ready_on_load ?? builtin?.readyOnLoad,
    buildEmbedUrl(source) {
      return source.url || builtin?.buildEmbedUrl(source) || null
    },
    ...(hasPostMessageCommands && postmessage
      ? {
          buildCommandMessage(name: string, payload?: Record<string, unknown>) {
            return buildPostMessageCommand(postmessage, name, payload)
          },
        }
      : {}),
    createState: builtin?.createState,
    parseData(data, state) {
      if (postmessage) return parsePostMessageData(postmessage, data, state)
      return builtin ? builtin.parseData(data, state) : null
    },
  }
}

export function getAdapter(id: string): ProviderAdapter | null {
  const builtin = builtinAdapter(id)
  const runtime = runtimeProviders[id]
  if (runtime) return runtimeAdapter(runtime)
  return builtin
}

function isHttpsOrigin(origin: string): boolean {
  try {
    const url = new URL(origin)
    return url.protocol === 'https:' && url.origin === origin
  } catch {
    return false
  }
}

export function adapterAllowedOrigins(adapter: ProviderAdapter, source?: ResolveSource): string[] {
  if (source?.allowed_origins?.length) {
    const origins = source.allowed_origins.filter(isHttpsOrigin)
    if (origins.length) return origins
  }
  return [...adapter.allowedOrigins]
}

export function validateSourceUrl(adapter: ProviderAdapter, source: ResolveSource): string | null {
  if (source.source_type !== 'direct') return null
  const candidate = source.url || adapter.buildEmbedUrl(source)
  if (!candidate) return null
  try {
    const url = new URL(candidate)
    if (url.protocol !== 'https:') return null
    const allowed = adapterAllowedOrigins(adapter, source)
    if (!allowed.includes(url.origin)) return null
    return url.toString()
  } catch {
    return null
  }
}

export function isDirectMediaProvider(providerId: string): boolean {
  return ['direct', 'local', 'personal_library'].includes(providerId)
}

export function orderedPlayableSources(
  sources: ResolveSource[],
  failedProviderIds: readonly string[] = [],
): ResolveSource[] {
  const failed = new Set(failedProviderIds)
  return sources
    .filter((source) => source.source_type === 'direct' && !source.is_trailer && !failed.has(source.provider_id))
    .filter((source) => {
      if (isDirectMediaProvider(source.provider_id)) return Boolean(source.url)
      const adapter = getAdapter(source.provider_id)
      return adapter !== null && validateSourceUrl(adapter, source) !== null
    })
    .slice()
    .sort((a, b) => a.priority - b.priority || a.provider_id.localeCompare(b.provider_id))
}

export function pickNextSource(
  sources: ResolveSource[],
  failedProviderIds: readonly string[] = [],
): ResolveSource | null {
  return orderedPlayableSources(sources, failedProviderIds)[0] ?? null
}

export interface MessageLike {
  origin: string
  source: unknown
  data: unknown
}

export function parseProviderMessage(
  providerId: string,
  event: MessageLike,
  iframeWindow: unknown,
  sourceAllowedOrigins?: readonly string[],
  state?: AdapterParseState,
): ProviderInbound | null {
  const adapter = getAdapter(providerId)
  if (!adapter) return null
  if (!iframeWindow || event.source !== iframeWindow) return null
  const allowed = sourceAllowedOrigins?.length
    ? sourceAllowedOrigins.filter(isHttpsOrigin)
    : [...adapter.allowedOrigins]
  if (!allowed.includes(event.origin)) return null
  return adapter.parseData(event.data, state)
}

export function adapterSupportsType(providerId: string, type: MediaType): boolean {
  const adapter = getAdapter(providerId)
  return adapter ? adapter.supportedTypes.includes(type) : false
}

export interface ProviderCommand {
  name: 'play' | 'pause' | 'seek' | 'seekBy' | 'restart' | 'getState'
  payload?: Record<string, unknown>
}

export function sendProviderCommand(
  providerId: string,
  iframeWindow: Window | null | undefined,
  command: ProviderCommand,
  sourceAllowedOrigins?: readonly string[],
): boolean {
  if (!iframeWindow) return false
  const adapter = getAdapter(providerId)
  if (!adapter) return false
  const origin = sourceAllowedOrigins?.find(isHttpsOrigin) ?? adapter.allowedOrigins[0]
  if (!origin) return false
  try {
    if (adapter.buildCommandMessage) {
      const message = adapter.buildCommandMessage(command.name, command.payload)
      if (message === null) return false
      if (message && typeof message === 'object') {
        iframeWindow.postMessage(message, origin)
        return true
      }
    }
    if (providerId === 'framextv') {
      iframeWindow.postMessage({ type: 'frameXTV:command', command: command.name, ...(command.payload ?? {}) }, origin)
      return true
    }
    if (providerId === 'vimeo') {
      const method =
        command.name === 'seek' ? 'setCurrentTime' : command.name === 'seekBy' ? 'setCurrentTime' : command.name
      const value = command.name === 'seek' ? command.payload?.time : command.payload?.value
      iframeWindow.postMessage(value !== undefined ? { method, value } : { method }, origin)
      return true
    }
    if (providerId === 'youtube') {
      const funcs: Record<string, string> = {
        play: 'playVideo',
        pause: 'pauseVideo',
        seek: 'seekTo',
        getState: 'getCurrentTime',
      }
      const func = funcs[command.name]
      if (!func) return false
      const args = command.name === 'seek' ? [command.payload?.time ?? 0, true] : []
      iframeWindow.postMessage(JSON.stringify({ event: 'command', func, args }), origin)
      return true
    }
  } catch {
    return false
  }
  return false
}
