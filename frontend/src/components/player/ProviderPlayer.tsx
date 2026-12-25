import { Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { mdiAlertCircle } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { Capabilities, MediaType, ResolveSource } from '@/lib/types'
import type { AdapterParseState, PlayerEvent } from '@/providers/adapters/types'
import { getAdapter, parseProviderMessage, sendProviderCommand, validateSourceUrl } from '@/providers/adapters/registry'
import { isResumePositionReached } from '@/lib/progress'
import { providerDisplayName } from '@/lib/endpoints'
import { Button, Icon, ProgressCircular } from '@/components/ui'
import './ProviderPlayer.css'

const RESUME_SEEK_INITIAL_DELAY_MS = 450
const RESUME_SEEK_RETRY_MS = 1500
const RESUME_SEEK_MAX_ATTEMPTS = 20

export interface ProviderPlayerProps {
  providerId: string
  providerLabel?: string
  source: ResolveSource
  titleRef: string
  type: MediaType
  season?: number | null
  episode?: number | null
  title?: string
  resumePosition?: number
  seekNonce?: number
  capabilities?: Capabilities
  loadTimeoutMs?: number
  onPlayerEvent?: (event: PlayerEvent) => void
  onSourceChange?: (payload: { mediaType?: string; externalId?: string; season?: number; episode?: number }) => void
  onFailed?: (providerId: string) => void
  onReady?: () => void
}

export default function ProviderPlayer(props: ProviderPlayerProps) {
  const { t } = useTypedI18n()
  let iframeRef: HTMLIFrameElement | undefined
  const [loading, setLoading] = createSignal(true)
  const [failed, setFailed] = createSignal(false)
  const [ready, setReady] = createSignal(false)
  let loadTimer: ReturnType<typeof setTimeout> | null = null
  let seekTimer: ReturnType<typeof setTimeout> | null = null
  let resumeTarget = 0
  let resumeSeekStarted = false
  let resumeReached = true
  let seekAttempts = 0
  let adapterState: AdapterParseState = {}
  let currentSourceKey = ''

  const adapter = createMemo(() => getAdapter(props.providerId))
  const capabilities = createMemo<Capabilities>(
    () =>
      props.capabilities ??
      props.source.capabilities ??
      adapter()?.capabilities ?? {
        progress: false,
        seek: false,
        resume: false,
        subtitles: false,
      },
  )
  const embedUrl = createMemo(() => {
    const current = adapter()
    if (!current) return null
    return validateSourceUrl(current, props.source)
  })
  const providerLabel = createMemo(() => props.providerLabel || providerDisplayName(props.providerId))
  const iframeTitle = createMemo(() => t('watch.providerIframeTitle', { provider: providerLabel() }))
  const isArchive = createMemo(() => props.providerId === 'internet_archive')

  function clearTimers(): void {
    if (loadTimer) clearTimeout(loadTimer)
    if (seekTimer) clearTimeout(seekTimer)
    loadTimer = null
    seekTimer = null
  }

  function stopResumeSeek(): void {
    if (seekTimer) clearTimeout(seekTimer)
    seekTimer = null
  }

  function scheduleResumeSeek(delayMs: number): void {
    stopResumeSeek()
    if (resumeReached || resumeTarget <= 0 || seekAttempts >= RESUME_SEEK_MAX_ATTEMPTS) return
    seekTimer = setTimeout(() => {
      seekTimer = null
      if (failed() || resumeReached || resumeTarget <= 0) return
      sendProviderCommand(
        props.providerId,
        iframeRef?.contentWindow,
        {
          name: 'seek',
          payload: { time: resumeTarget },
        },
        props.source.allowed_origins ?? adapter()?.allowedOrigins,
      )
      seekAttempts += 1
      scheduleResumeSeek(RESUME_SEEK_RETRY_MS)
    }, delayMs)
  }

  function confirmResumeReached(): void {
    if (resumeReached) return
    resumeReached = true
    stopResumeSeek()
  }

  function fail(): void {
    if (failed()) return
    setFailed(true)
    setLoading(false)
    clearTimers()
    props.onFailed?.(props.providerId)
  }

  function markReady(): void {
    if (ready() || failed()) return
    setReady(true)
    setLoading(false)
    clearTimers()
    if (!resumeSeekStarted && !resumeReached && resumeTarget > 0) {
      resumeSeekStarted = true
      scheduleResumeSeek(RESUME_SEEK_INITIAL_DELAY_MS)
    }
    props.onReady?.()
  }

  function onMessage(event: MessageEvent): void {
    if (!iframeRef) return
    const parsed = parseProviderMessage(
      props.providerId,
      { origin: event.origin, source: event.source, data: event.data },
      iframeRef.contentWindow,
      props.source.allowed_origins ?? adapter()?.allowedOrigins,
      adapterState,
    )
    if (!parsed) return
    if (parsed.type === 'error') {
      fail()
      return
    }
    if (parsed.type === 'ready') {
      markReady()
      return
    }
    if (parsed.type === 'autoplay-preference') {
      markReady()
      return
    }
    if (parsed.type === 'source-change') {
      props.onSourceChange?.({
        mediaType: parsed.mediaType,
        externalId: parsed.externalId,
        season: parsed.season,
        episode: parsed.episode,
      })
      return
    }
    if (parsed.type === 'player') {
      if (
        !resumeReached &&
        resumeTarget > 0 &&
        isResumePositionReached(parsed.event.position, resumeTarget, parsed.event.duration)
      ) {
        confirmResumeReached()
      }
      markReady()
      props.onPlayerEvent?.(parsed.event)
    }
  }

  function onIframeLoad(): void {
    if (isArchive() || capabilities().progress === false || adapter()?.readyOnLoad) markReady()
  }

  function startLoading(): void {
    clearTimers()
    setReady(false)
    setFailed(false)
    setLoading(true)
    resumeTarget =
      (props.resumePosition ?? 0) > 0 && capabilities().resume && capabilities().seek ? (props.resumePosition ?? 0) : 0
    resumeSeekStarted = false
    resumeReached = resumeTarget <= 0
    seekAttempts = 0
    adapterState = adapter()?.createState?.() ?? {}
    if (!embedUrl()) {
      fail()
      return
    }
    loadTimer = setTimeout(() => {
      if (!ready()) fail()
    }, props.loadTimeoutMs ?? 12_000)
  }

  function retry(): void {
    startLoading()
  }

  createEffect(
    on(
      () => `${props.providerId}|${props.source.url}`,
      (key) => {
        if (currentSourceKey === key) return
        currentSourceKey = key
        startLoading()
      },
      { defer: true },
    ),
  )

  createEffect(
    on(
      () => `${props.resumePosition ?? 0}|${props.seekNonce ?? 0}`,
      () => {
        if (currentSourceKey !== `${props.providerId}|${props.source.url}`) return
        const target =
          (props.resumePosition ?? 0) > 0 && capabilities().resume && capabilities().seek
            ? (props.resumePosition ?? 0)
            : 0
        stopResumeSeek()
        resumeTarget = target
        resumeReached = target <= 0
        resumeSeekStarted = false
        seekAttempts = 0
        if (target > 0 && ready() && !failed()) {
          resumeSeekStarted = true
          scheduleResumeSeek(0)
        }
      },
      { defer: true },
    ),
  )

  onMount(() => {
    currentSourceKey = `${props.providerId}|${props.source.url}`
    window.addEventListener('message', onMessage)
    startLoading()
  })
  onCleanup(() => {
    window.removeEventListener('message', onMessage)
    clearTimers()
  })

  return (
    <div class="fx-player-frame position-relative w-full overflow-hidden rounded-xl">
      <Show keyed when={!failed() ? embedUrl() : null}>
        {(url) => (
          <iframe
            ref={iframeRef}
            src={url}
            aria-label={iframeTitle()}
            class="fx-player-iframe w-full h-full border-0 d-block"
            allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
            referrerpolicy="strict-origin-when-cross-origin"
            allowfullscreen
            onLoad={onIframeLoad}
          />
        )}
      </Show>
      <Show when={loading() && !failed()}>
        <div class="fx-player-overlay d-flex flex-column align-center justify-center ga-3">
          <ProgressCircular indeterminate color="primary" />
          <span class="text-body-2 text-medium-emphasis">{t('watch.loadingPlayer')}</span>
        </div>
      </Show>
      <Show when={failed()}>
        <div class="fx-player-overlay d-flex flex-column align-center justify-center ga-3 pa-4 text-center">
          <Icon icon={mdiAlertCircle} size={38} color="error" />
          <span class="text-body-2">{t('watch.playbackError')}</span>
          <Button color="primary" variant="tonal" size="small" onClick={retry}>
            {t('watch.retryProvider')}
          </Button>
        </div>
      </Show>
    </div>
  )
}
