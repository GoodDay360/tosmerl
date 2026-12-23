import { Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { mdiAlertCircle } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { Capabilities, MediaType, ResolveSource } from '@/lib/types'
import type { AdapterParseState, PlayerEvent } from '@/providers/adapters/types'
import { getAdapter, parseProviderMessage, sendProviderCommand, validateSourceUrl } from '@/providers/adapters/registry'
import { providerDisplayName } from '@/lib/endpoints'
import { Button, Icon, ProgressCircular } from '@/components/ui'
import './ProviderPlayer.css'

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
  let settleTimer: ReturnType<typeof setTimeout> | null = null
  let resumeSent = false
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
    if (settleTimer) clearTimeout(settleTimer)
    loadTimer = null
    settleTimer = null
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
    if (!resumeSent && (props.resumePosition ?? 0) > 0 && capabilities().resume && capabilities().seek) {
      resumeSent = true
      settleTimer = setTimeout(() => {
        sendProviderCommand(
          props.providerId,
          iframeRef?.contentWindow,
          {
            name: 'seek',
            payload: { time: props.resumePosition ?? 0 },
          },
          props.source.allowed_origins ?? adapter()?.allowedOrigins,
        )
      }, 450)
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
    resumeSent = false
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
      <Show when={embedUrl() && !failed()}>
        <iframe
          ref={iframeRef}
          src={embedUrl() ?? undefined}
          title={iframeTitle()}
          class="fx-player-iframe w-full h-full border-0 d-block"
          allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
          referrerpolicy="strict-origin-when-cross-origin"
          allowfullscreen
          onLoad={onIframeLoad}
        />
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
