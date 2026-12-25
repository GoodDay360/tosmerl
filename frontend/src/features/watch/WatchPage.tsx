import { For, Show, Switch, Match, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { useLocation, useNavigate, useParams } from '@solidjs/router'
import {
  mdiArrowLeft,
  mdiCheckCircle,
  mdiCheckCircleOutline,
  mdiChevronLeft,
  mdiChevronRight,
  mdiFilmstrip,
} from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api, apiFetch } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatClock } from '@/lib/intl'
import {
  findLatestProgressForTitle,
  findProgressForEpisode,
  hasProgressSlot,
  progressQuery,
  sortEpisodes,
  titleRefFor,
} from '@/lib/endpoints'
import {
  ProgressTracker,
  isResumePositionReached,
  planInitialResume,
  planSwitchResume,
  type ProgressPayload,
} from '@/lib/progress'
import {
  ensureProviderRegistry,
  getAdapter,
  orderedPlayableSources,
  pickNextSource,
} from '@/providers/adapters/registry'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel'
import ProviderPlayer from '@/components/player/ProviderPlayer'
import DirectVideoPlayer from '@/components/player/DirectVideoPlayer'
import { Alert, Button, Card, Chip, Icon, List, ListItem, ProgressCircular } from '@/components/ui'
import type {
  AudioVariant,
  Capabilities,
  Episode,
  MediaType,
  ProgressView,
  ResolveResponse,
  ResolveSource,
  TitleDetail,
} from '@/lib/types'
import type { PlayerEvent } from '@/providers/adapters/types'
import './WatchPage.css'

function queryString(value: string | string[] | undefined): string | undefined {
  if (Array.isArray(value)) return value[0]
  return value
}

export default function WatchPage() {
  const params = useParams()
  const location = useLocation()
  const navigate = useNavigate()
  const { t } = useTypedI18n()
  const ui = useUiStore()

  const type = createMemo<MediaType>(() => {
    const value = String(params.type ?? '')
    return value === 'tv' || value === 'anime' ? value : 'movie'
  })
  const simklId = createMemo(() => String(params.simklId ?? ''))
  const titleRef = createMemo(() => titleRefFor(simklId()))
  const isSeries = createMemo(() => type() !== 'movie')
  const season = createMemo<number | null>(() => {
    if (!isSeries()) return null
    const raw = queryString(location.query.season)
    const n = Number(raw)
    return Number.isFinite(n) && n >= 0 ? Math.trunc(n) : 1
  })
  const episode = createMemo<number | null>(() => {
    if (!isSeries()) return null
    const raw = queryString(location.query.episode)
    const n = Number(raw)
    return Number.isFinite(n) && n >= 1 ? Math.trunc(n) : 1
  })
  const restartRequested = createMemo(() => queryString(location.query.restart) === '1')
  const [audio, setAudio] = createSignal<AudioVariant>(queryString(location.query.audio) === 'dub' ? 'dub' : 'sub')

  const [detail, setDetail] = createSignal<TitleDetail | null>(null)
  const [episodes, setEpisodes] = createSignal<Episode[]>([])
  const [resolveData, setResolveData] = createSignal<ResolveResponse | null>(null)
  const [initialProgress, setInitialProgress] = createSignal<ProgressView | null>(null)
  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [resolveLoading, setResolveLoading] = createSignal(false)

  const [selectedProviderId, setSelectedProviderId] = createSignal<string | null>(null)
  const [failedProviderIds, setFailedProviderIds] = createSignal<string[]>([])
  const [activeSource, setActiveSource] = createSignal<ResolveSource | null>(null)
  const [activeCapabilities, setActiveCapabilities] = createSignal<Capabilities>({
    progress: false,
    seek: false,
    resume: false,
    subtitles: false,
  })
  const [latestPosition, setLatestPosition] = createSignal(0)
  const [latestDuration, setLatestDuration] = createSignal(0)
  const [resumePosition, setResumePosition] = createSignal(0)
  const [seekNonce, setSeekNonce] = createSignal(0)
  const [resumeUnsupported, setResumeUnsupported] = createSignal(false)
  const [watchedLocally, setWatchedLocally] = createSignal(false)
  const [markBusy, setMarkBusy] = createSignal(false)
  const [audioBusy, setAudioBusy] = createSignal(false)
  const [audioSwitchVisible, setAudioSwitchVisible] = createSignal(false)

  let tracker: ProgressTracker | null = null
  let resolveSeq = 0
  let episodeSeq = 0
  let switchSeq = 0
  let progressSyncSeq = 0
  let progressSyncPromise: Promise<void> | null = null
  let progressSyncQueued = false
  let syncedProgressStamp = 0
  let syncedProgressAt: string | null = null
  let wakeCheckTimer: ReturnType<typeof setInterval> | null = null
  let lastWakeTick = 0
  let resumeHoldTarget = 0
  let resumeHoldTimer: ReturnType<typeof setTimeout> | null = null
  let audioSwitchTimer: ReturnType<typeof setTimeout> | null = null
  let manualUnwatchPosition: number | null = null
  let playerPointerInside = false
  let audioSwitchFocused = false
  const RESUME_HOLD_TIMEOUT_MS = 30_000
  const WAKE_CHECK_INTERVAL_MS = 5_000
  const WAKE_GAP_THRESHOLD_MS = 15_000

  function progressStamp(progress: ProgressView | null | undefined): number {
    const parsed = Date.parse(progress?.updated_at ?? progress?.client_updated_at ?? '')
    return Number.isFinite(parsed) ? parsed : 0
  }

  function noteSyncedProgress(progress: ProgressView | null | undefined): void {
    if (!progress) return
    const stamp = progressStamp(progress)
    if (stamp < syncedProgressStamp) return
    syncedProgressStamp = stamp
    syncedProgressAt = progress.updated_at ?? progress.client_updated_at ?? syncedProgressAt
  }

  function clearResumeHold(): void {
    if (resumeHoldTimer) clearTimeout(resumeHoldTimer)
    resumeHoldTimer = null
    resumeHoldTarget = 0
  }

  function armResumeHold(target: number): void {
    clearResumeHold()
    if (!Number.isFinite(target) || target <= 0) return
    resumeHoldTarget = target
    resumeHoldTimer = setTimeout(() => {
      resumeHoldTimer = null
      resumeHoldTarget = 0
    }, RESUME_HOLD_TIMEOUT_MS)
  }

  function clearAudioSwitchTimer(): void {
    if (audioSwitchTimer) clearTimeout(audioSwitchTimer)
    audioSwitchTimer = null
  }

  function showAudioSwitch(autoHideMs?: number): void {
    clearAudioSwitchTimer()
    setAudioSwitchVisible(true)
    if (autoHideMs && audioSwitchTimer === null) {
      audioSwitchTimer = setTimeout(() => {
        audioSwitchTimer = null
        if (!playerPointerInside && !audioSwitchFocused) setAudioSwitchVisible(false)
      }, autoHideMs)
    }
  }

  function hideAudioSwitch(): void {
    clearAudioSwitchTimer()
    if (!audioSwitchFocused) setAudioSwitchVisible(false)
  }

  function onPlayerPointerEnter(event: PointerEvent): void {
    if (event.pointerType === 'touch') return
    playerPointerInside = true
    showAudioSwitch()
  }

  function onPlayerPointerMove(event: PointerEvent): void {
    if (event.pointerType === 'touch') return
    playerPointerInside = true
    showAudioSwitch()
  }

  function onPlayerPointerLeave(event: PointerEvent): void {
    if (event.pointerType === 'touch') return
    playerPointerInside = false
    hideAudioSwitch()
  }

  function onPlayerPointerDown(event: PointerEvent): void {
    // Touch devices have no hover: show briefly on tap, then auto-hide.
    if (event.pointerType === 'touch') showAudioSwitch(3000)
  }

  function onAudioSwitchFocusIn(): void {
    audioSwitchFocused = true
    showAudioSwitch()
  }

  function onAudioSwitchFocusOut(event: FocusEvent): void {
    const next = event.relatedTarget as Node | null
    if (next && (event.currentTarget as HTMLElement).contains(next)) return
    audioSwitchFocused = false
    if (!playerPointerInside) hideAudioSwitch()
  }

  const allPlayableSources = createMemo(() => orderedPlayableSources(resolveData()?.sources ?? [], []))
  const serverLabels = createMemo(() => {
    const labels = new Map<string, string>()
    allPlayableSources().forEach((source) => {
      labels.set(source.provider_id, t('watch.serverLabel', { number: source.priority }))
    })
    return labels
  })
  function serverLabel(providerId: string): string {
    return serverLabels().get(providerId) ?? t('watch.serverLabel', { number: 1 })
  }
  const providerNeedsAudioSwitch = createMemo(() => {
    const id = selectedProviderId()
    return Boolean(id && getAdapter(id)?.externalAudioSwitch)
  })
  const playableSources = createMemo(() => orderedPlayableSources(resolveData()?.sources ?? [], failedProviderIds()))
  const failedSources = createMemo(() =>
    (resolveData()?.sources ?? []).filter((s) => failedProviderIds().includes(s.provider_id)),
  )
  const whereLinks = createMemo(() => resolveData()?.where_to_watch ?? [])
  const sortedEpisodes = createMemo(() => sortEpisodes(episodes()))
  const currentEpisodeIndex = createMemo(() => {
    if (!isSeries() || !episodes().length || season() === null || episode() === null) return -1
    return sortedEpisodes().findIndex((ep) => ep.season === season() && ep.episode === episode())
  })
  const previousEpisode = createMemo<Episode | null>(() => {
    const idx = currentEpisodeIndex()
    return idx > 0 ? (sortedEpisodes()[idx - 1] ?? null) : null
  })
  const nextEpisode = createMemo<Episode | null>(() => {
    const idx = currentEpisodeIndex()
    return idx >= 0 ? (sortedEpisodes()[idx + 1] ?? null) : null
  })
  const sourceLabel = createMemo(() => {
    if (!isSeries()) return t('watch.movieLabel')
    return t('watch.seasonEpisode', { season: season() ?? 0, episode: episode() ?? 0 })
  })
  const isDirectVideo = createMemo(() => {
    const source = activeSource()
    if (!source) return false
    if (['direct', 'local', 'personal_library'].includes(source.provider_id)) return true
    if ((source as ResolveSource & { media_kind?: string }).media_kind === 'file') return true
    try {
      const url = new URL(source.url, window.location.origin)
      return /\.(mp4|webm|ogg|mov|m4v|m3u8)$/i.test(url.pathname)
    } catch {
      return false
    }
  })
  const directUrl = createMemo(() => {
    const source = activeSource()
    if (!source) return null
    return isDirectUrlAllowed(source.url)
  })

  function isDirectUrlAllowed(raw: string): string | null {
    try {
      const url = new URL(raw, window.location.origin)
      if (url.origin === window.location.origin) return url.toString()
      if (url.protocol === 'https:') return url.toString()
      if (url.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname)) return url.toString()
      return null
    } catch {
      return null
    }
  }

  function capabilitiesFor(source: ResolveSource): Capabilities {
    const adapter = getAdapter(source.provider_id)
    if (['direct', 'local', 'personal_library'].includes(source.provider_id)) {
      return source.capabilities ?? { progress: true, seek: true, resume: true, subtitles: false }
    }
    return (
      source.capabilities ?? adapter?.capabilities ?? { progress: false, seek: false, resume: false, subtitles: false }
    )
  }

  function destroyTracker(): void {
    if (tracker) {
      tracker.destroy()
      tracker = null
    }
  }

  function buildTracker(source: ResolveSource): void {
    destroyTracker()
    const caps = capabilitiesFor(source)
    if (!caps.progress) return
    tracker = new ProgressTracker({
      key: { titleRef: titleRef(), type: type(), season: season(), episode: episode() },
      providerId: source.provider_id,
      capabilities: caps,
      save: async (payload: ProgressPayload, options: { keepalive: boolean }) => {
        // Send the last server revision this client saw. The server skips the
        // write and returns newer progress (possibly another episode) if
        // another device has moved on, so a single request both saves and
        // reconciles.
        const result = await apiFetch<{ applied?: boolean; progress?: ProgressView | null }>('/progress', {
          method: 'PUT',
          body: {
            title_ref: payload.titleRef,
            type: payload.type,
            season: payload.season,
            episode: payload.episode,
            position_seconds: payload.position_seconds,
            duration_seconds: payload.duration_seconds,
            watched: payload.watched,
            provider_id: payload.provider_id,
            client_updated_at: payload.client_updated_at,
            base_updated_at: syncedProgressAt ?? '1970-01-01T00:00:00.000Z',
          },
          keepalive: options.keepalive,
        })
        if (result?.progress && result.applied === false) {
          const remote = result.progress
          if (remote.title_ref === payload.titleRef && progressStamp(remote) > syncedProgressStamp) {
            await applyRemoteProgress(remote)
            return { applied: false, progress: remote, cancelled: true }
          }
        } else if (result?.progress) {
          noteSyncedProgress(result.progress)
        }
        return result ? { applied: result.applied, progress: result.progress ?? undefined } : undefined
      },
    })
  }

  function selectSource(source: ResolveSource, mode: 'initial' | 'switch' = 'initial'): void {
    if (selectedProviderId() && selectedProviderId() !== source.provider_id) {
      destroyTracker()
    }
    setSelectedProviderId(source.provider_id)
    setActiveSource(source)
    const caps = capabilitiesFor(source)
    setActiveCapabilities(caps)
    const plan =
      mode === 'initial'
        ? planInitialResume(initialProgress(), caps, restartRequested())
        : planSwitchResume(initialProgress(), caps, latestPosition(), latestDuration(), restartRequested())
    setResumeUnsupported(plan.unsupported)
    setResumePosition(plan.position)
    if (plan.position > 0 && caps.resume && caps.seek) armResumeHold(plan.position)
    else clearResumeHold()
    if (plan.alreadyWatched) setWatchedLocally(true)
    buildTracker(source)
  }

  function trySelectInitial(keptProviderId?: string | null): void {
    if (!resolveData()) return
    const sources = playableSources()
    if (!sources.length) return
    const queryProvider = queryString(location.query.provider) ?? null
    const preferredProviderId = queryProvider ?? keptProviderId ?? resolveData()?.selected_provider_id ?? null
    const preferred = (preferredProviderId && sources.find((s) => s.provider_id === preferredProviderId)) || sources[0]
    selectSource(preferred, 'initial')
    if (initialProgress()?.watched) setWatchedLocally(true)
  }

  function onProviderFailed(providerId: string): void {
    if (providerId !== selectedProviderId()) return
    switchSeq += 1
    if (!failedProviderIds().includes(providerId)) {
      setFailedProviderIds((current) => [...current, providerId])
    }
    ui.notify(t('watch.providerFailed', { provider: serverLabel(providerId) }), 'info')
    destroyTracker()
    const next = pickNextSource(resolveData()?.sources ?? [], failedProviderIds())
    if (next) {
      selectSource(next, 'switch')
    } else {
      clearResumeHold()
      setSelectedProviderId(null)
      setActiveSource(null)
    }
  }

  function onPlayerEvent(event: PlayerEvent): void {
    if (manualUnwatchPosition !== null) {
      const atSameEnd =
        event.event !== 'ended' &&
        event.duration > 0 &&
        event.position / event.duration >= 0.9 &&
        Math.abs(event.position - manualUnwatchPosition) <= 1
      if (atSameEnd) return
      manualUnwatchPosition = null
      tracker?.resume()
    }
    if (resumeHoldTarget > 0) {
      if (isResumePositionReached(event.position, resumeHoldTarget, event.duration) || event.event === 'ended') {
        clearResumeHold()
      } else {
        // Hold progress writes until the newly selected provider finishes
        // seeking to the resume timestamp; otherwise its initial 0s events
        // would overwrite saved watch progress.
        return
      }
    }
    setLatestPosition(event.position)
    setLatestDuration(event.duration)
    if (event.event === 'ended' || (event.duration > 0 && event.position / event.duration >= 0.9))
      setWatchedLocally(true)
    tracker?.handleEvent(event)
  }

  function onReady(): void {
    if (resumePosition() > 0 && activeCapabilities().resume) {
      ui.notify(t('watch.resumingAt', { time: formatClock(resumePosition()) }), 'info')
    }
  }

  function onSourceChange(payload: { season?: number; episode?: number }): void {
    if (!isSeries() || !hasProgressSlot(payload.season, payload.episode)) return
    if (payload.season === season() && payload.episode === episode()) return
    progressSyncSeq += 1
    destroyTracker()
    const query = new URLSearchParams()
    for (const [key, value] of Object.entries(location.query)) {
      if (Array.isArray(value)) {
        for (const item of value) query.append(key, item)
      } else if (value !== undefined) {
        query.set(key, value)
      }
    }
    for (const [key, value] of Object.entries(progressQuery(payload.season, payload.episode))) {
      query.set(key, value)
    }
    const qs = query.toString()
    navigate(`/watch/${type()}/${simklId()}${qs ? `?${qs}` : ''}`, { replace: true })
  }

  function requestProgressSync(): void {
    if (progressSyncPromise) {
      progressSyncQueued = true
      return
    }
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return
    if (loading() || error() || !detail()) return
    progressSyncPromise = syncLatestProgress()
      .catch(() => {
        tracker?.resume()
      })
      .finally(() => {
        progressSyncPromise = null
        if (progressSyncQueued) {
          progressSyncQueued = false
          requestProgressSync()
        }
      })
  }

  async function syncLatestProgress(): Promise<void> {
    const seq = ++progressSyncSeq
    const targetTitle = titleRef()
    const targetType = type()
    tracker?.suspend()
    const remote = await findLatestProgressForTitle(targetTitle, targetType)
    if (
      seq !== progressSyncSeq ||
      targetTitle !== titleRef() ||
      targetType !== type() ||
      (typeof document !== 'undefined' && document.visibilityState === 'hidden')
    ) {
      return
    }
    if (!remote || remote.title_ref !== targetTitle || progressStamp(remote) <= syncedProgressStamp) {
      tracker?.resume()
      return
    }
    await applyRemoteProgress(remote)
  }

  async function applyRemoteProgress(remote: ProgressView): Promise<void> {
    if (
      isSeries() &&
      hasProgressSlot(remote.season, remote.episode) &&
      (remote.season !== season() || remote.episode !== episode())
    ) {
      noteSyncedProgress(remote)
      const query = new URLSearchParams()
      for (const [key, value] of Object.entries(location.query)) {
        if (Array.isArray(value)) {
          for (const item of value) query.append(key, item)
        } else if (value !== undefined) {
          query.set(key, value)
        }
      }
      query.delete('restart')
      query.set('season', String(remote.season))
      query.set('episode', String(remote.episode))
      const qs = query.toString()
      navigate(`/watch/${type()}/${encodeURIComponent(simklId())}${qs ? `?${qs}` : ''}`, { replace: true })
      return
    }

    noteSyncedProgress(remote)
    setInitialProgress(remote)
    setWatchedLocally(Boolean(remote.watched))
    setResumeUnsupported(false)
    const duration = remote.duration_seconds ?? 0
    if (duration > 0) setLatestDuration(duration)
    const position = remote.watched ? 0 : Math.max(0, remote.position_seconds ?? 0)
    setLatestPosition(position)
    setResumePosition(position)
    const source = activeSource()
    const caps = activeCapabilities()
    if (position > 0 && caps.resume && caps.seek) {
      armResumeHold(position)
      setSeekNonce((value) => value + 1)
    } else {
      clearResumeHold()
    }
    if (source) buildTracker(source)
  }

  async function switchProvider(source: ResolveSource): Promise<void> {
    if (source.provider_id === selectedProviderId() && !failedProviderIds().includes(source.provider_id)) return
    const seq = ++switchSeq
    destroyTracker()
    setFailedProviderIds((current) => current.filter((id) => id !== source.provider_id))
    try {
      const progress = await findProgressForEpisode(titleRef(), type(), season(), episode())
      if (seq !== switchSeq) return
      if (progress) {
        noteSyncedProgress(progress)
        setInitialProgress(progress)
      }
    } catch {
      /* use in-memory position */
      if (seq !== switchSeq) return
    }
    selectSource(source, 'switch')
  }

  function retryAllProviders(): void {
    setFailedProviderIds([])
    trySelectInitial()
  }

  async function toggleWatched(): Promise<void> {
    if (markBusy()) return
    setMarkBusy(true)
    try {
      const next = !watchedLocally()
      const existing = initialProgress()
      const currentPosition = latestPosition() > 0 ? latestPosition() : (existing?.position_seconds ?? null)
      const currentDuration = latestDuration() > 0 ? latestDuration() : (existing?.duration_seconds ?? null)
      const result = await apiFetch<{ applied?: boolean; progress?: ProgressView | null }>('/progress', {
        method: 'PUT',
        body: {
          title_ref: titleRef(),
          type: type(),
          season: season(),
          episode: episode(),
          position_seconds: next ? currentPosition : 0,
          duration_seconds: next ? currentDuration : null,
          watched: next,
          provider_id: selectedProviderId(),
          client_updated_at: new Date().toISOString(),
        },
      })
      if (!result?.progress) {
        ui.notify(t('watch.favoriteFirst'), 'error')
        return
      }
      noteSyncedProgress(result.progress)
      setInitialProgress(result.progress)
      setWatchedLocally(next)
      if (!next) {
        manualUnwatchPosition = currentPosition ?? 0
        setLatestPosition(0)
        setLatestDuration(0)
        setResumePosition(0)
        clearResumeHold()
        tracker?.suspend()
      } else {
        manualUnwatchPosition = null
        tracker?.resume()
      }
      ui.notify(next ? t('watch.watchedMarked') : t('watch.unwatchedMarked'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setMarkBusy(false)
    }
  }

  function resolveQuery(startAt?: number): Record<string, string | number> {
    const query: Record<string, string | number> = { title_ref: titleRef(), type: type() }
    if (isSeries()) {
      query.season = season() ?? 1
      query.episode = episode() ?? 1
      query.audio = audio()
    }
    if (startAt !== undefined && startAt > 0) query.start_at = startAt
    return query
  }

  async function loadResolve(): Promise<void> {
    const seq = ++resolveSeq
    setResolveLoading(true)
    try {
      const response = await api.get<ResolveResponse>('/providers/resolve', resolveQuery())
      if (seq !== resolveSeq) return
      setResolveData(response)
    } catch (err) {
      if (seq !== resolveSeq) return
      setError(translateError(t, err))
    } finally {
      if (seq === resolveSeq) setResolveLoading(false)
    }
  }

  async function changeAudio(next: AudioVariant): Promise<void> {
    if (audio() === next || audioBusy()) return
    const previous = audio()
    const seq = ++resolveSeq
    setAudio(next)
    setAudioBusy(true)
    try {
      const startAt = latestPosition() > 0 ? Math.floor(latestPosition()) : undefined
      const response = await api.get<ResolveResponse>('/providers/resolve', resolveQuery(startAt))
      if (seq !== resolveSeq) return
      setResolveData(response)
      const currentId = selectedProviderId()
      const nextSource = orderedPlayableSources(response.sources ?? [], failedProviderIds()).find(
        (source) => source.provider_id === currentId,
      )
      if (nextSource) {
        const nextCaps = capabilitiesFor(nextSource)
        setActiveSource(nextSource)
        setActiveCapabilities(nextCaps)
        if (startAt && nextCaps.resume && nextCaps.seek) armResumeHold(startAt)
      } else if (!error()) {
        trySelectInitial()
      }
    } catch (err) {
      if (seq !== resolveSeq) return
      setAudio(previous)
      ui.notify(translateError(t, err), 'error')
    } finally {
      setAudioBusy(false)
    }
  }

  async function loadEpisodeContext(): Promise<void> {
    const keptProvider = selectedProviderId()
    const seq = ++episodeSeq
    switchSeq += 1
    progressSyncSeq += 1
    syncedProgressStamp = 0
    syncedProgressAt = null
    manualUnwatchPosition = null
    destroyTracker()
    clearResumeHold()
    setError('')
    setFailedProviderIds([])
    setLatestPosition(0)
    setLatestDuration(0)
    setWatchedLocally(false)
    try {
      const [progressResult, latestResult] = await Promise.all([
        findProgressForEpisode(titleRef(), type(), season(), episode()),
        findLatestProgressForTitle(titleRef(), type()),
      ])
      if (seq !== episodeSeq) return
      // Baseline the title's latest server revision so an explicit episode
      // switch is treated as user intent rather than a stale write.
      noteSyncedProgress(progressResult)
      if (latestResult?.title_ref === titleRef()) noteSyncedProgress(latestResult)
      setInitialProgress(progressResult)
      await loadResolve()
      if (seq !== episodeSeq) return
      if (!error()) trySelectInitial(keptProvider)
    } catch (err) {
      if (seq !== episodeSeq) return
      setError(translateError(t, err))
    }
  }

  async function load(): Promise<void> {
    ++episodeSeq
    switchSeq += 1
    progressSyncSeq += 1
    syncedProgressStamp = 0
    syncedProgressAt = null
    manualUnwatchPosition = null
    destroyTracker()
    clearResumeHold()
    playerPointerInside = false
    audioSwitchFocused = false
    hideAudioSwitch()
    setLoading(true)
    setError('')
    setDetail(null)
    setResolveData(null)
    setInitialProgress(null)
    setSelectedProviderId(null)
    setActiveSource(null)
    setFailedProviderIds([])
    setLatestPosition(0)
    setLatestDuration(0)
    setWatchedLocally(false)
    try {
      const [detailResult, progressResult, latestResult] = await Promise.all([
        api.get<TitleDetail>(`/titles/${type()}/${encodeURIComponent(simklId())}`),
        findProgressForEpisode(titleRef(), type(), season(), episode()),
        findLatestProgressForTitle(titleRef(), type()),
        ensureProviderRegistry(),
      ])
      setDetail(detailResult)
      noteSyncedProgress(progressResult)
      if (latestResult?.title_ref === titleRef()) noteSyncedProgress(latestResult)
      setInitialProgress(progressResult)
      document.title = `${detailResult.title} | TosMerl`
      if (isSeries()) {
        try {
          const response = await api.get<{ items: Episode[] }>(
            `/titles/${type()}/${encodeURIComponent(simklId())}/episodes`,
          )
          setEpisodes(sortEpisodes(response.items ?? []))
        } catch {
          setEpisodes([])
        }
      }
      await loadResolve()
      if (!error()) trySelectInitial()
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  function episodeRoute(target: Episode): string {
    return `/watch/${type()}/${simklId()}?season=${target.season}&episode=${target.episode}`
  }

  function goPreviousEpisode(): void {
    const previous = previousEpisode()
    if (previous) navigate(episodeRoute(previous))
  }

  function goNextEpisode(): void {
    const next = nextEpisode()
    if (next) navigate(episodeRoute(next))
  }

  function goBackToTitle(): void {
    navigate(`/title/${type()}/${simklId()}`)
  }

  function onDocumentVisibilityChange(): void {
    if (document.visibilityState === 'hidden') {
      tracker?.suspend()
      lastWakeTick = Date.now()
      return
    }
    lastWakeTick = Date.now()
    requestProgressSync()
  }

  function onWakeSignal(): void {
    lastWakeTick = Date.now()
    requestProgressSync()
  }

  function checkWakeGap(): void {
    const now = Date.now()
    const elapsed = now - lastWakeTick
    lastWakeTick = now
    if (elapsed > WAKE_GAP_THRESHOLD_MS && document.visibilityState !== 'hidden') requestProgressSync()
  }

  onMount(() => {
    void load()
    lastWakeTick = Date.now()
    document.addEventListener('visibilitychange', onDocumentVisibilityChange)
    document.addEventListener('resume', onWakeSignal)
    window.addEventListener('focus', onWakeSignal)
    window.addEventListener('online', onWakeSignal)
    window.addEventListener('pageshow', onWakeSignal)
    wakeCheckTimer = setInterval(checkWakeGap, WAKE_CHECK_INTERVAL_MS)
  })
  createEffect(
    on(
      () => `${type()}/${simklId()}`,
      () => {
        void load()
      },
      { defer: true },
    ),
  )
  createEffect(
    on(
      () => `${season() ?? ''}/${episode() ?? ''}/${restartRequested()}`,
      () => {
        if (!detail() || loading()) return
        void loadEpisodeContext()
      },
      { defer: true },
    ),
  )
  onCleanup(() => {
    progressSyncSeq += 1
    destroyTracker()
    clearResumeHold()
    clearAudioSwitchTimer()
    if (wakeCheckTimer) clearInterval(wakeCheckTimer)
    wakeCheckTimer = null
    document.removeEventListener('visibilitychange', onDocumentVisibilityChange)
    document.removeEventListener('resume', onWakeSignal)
    window.removeEventListener('focus', onWakeSignal)
    window.removeEventListener('online', onWakeSignal)
    window.removeEventListener('pageshow', onWakeSignal)
  })

  return (
    <div class="fx-watch-page">
      <Show
        when={!loading()}
        fallback={
          <div class="fx-wrap mt-6">
            <StatePanel kind="loading" body={t('watch.loadingPlayer')} />
          </div>
        }
      >
        <Show
          when={!error()}
          fallback={
            <div class="fx-wrap mt-6">
              <StatePanel kind="error" body={error()} showRetry onRetry={() => void load()}>
                <Button variant="tonal" prependIcon={mdiArrowLeft} onClick={goBackToTitle}>
                  {t('watch.leaveWatch')}
                </Button>
              </StatePanel>
            </div>
          }
        >
          <Show when={detail()}>
            <div class="fx-wrap py-4 py-sm-6">
              <div class="d-flex flex-wrap align-center justify-space-between ga-3 mb-3">
                <Button variant="text" prependIcon={mdiArrowLeft} onClick={goBackToTitle}>
                  {t('watch.leaveWatch')}
                </Button>
                <div class="text-sm-right min-w-0">
                  <div class="font-weight-bold text-truncate fx-watch-title">{detail()!.title}</div>
                  <div class="text-caption text-medium-emphasis">{sourceLabel()}</div>
                </div>
              </div>

              <div class="d-flex flex-column flex-lg-row ga-4">
                <div class="flex-grow-1 min-w-0">
                  <Show when={allPlayableSources().length}>
                    <div class="fx-glass rounded-xl pa-3 pa-sm-4 mb-4 d-flex flex-column ga-3">
                      <div class="d-flex flex-wrap align-center justify-space-between ga-2">
                        <div class="d-flex flex-wrap align-center ga-2">
                          <span class="text-caption text-medium-emphasis">{t('watch.provider')}</span>
                          <For each={allPlayableSources()}>
                            {(source) => (
                              <Chip
                                color={
                                  failedProviderIds().includes(source.provider_id)
                                    ? 'error'
                                    : selectedProviderId() === source.provider_id
                                      ? 'primary'
                                      : undefined
                                }
                                variant={selectedProviderId() === source.provider_id ? 'flat' : 'outlined'}
                                size="small"
                                link
                                onClick={() => void switchProvider(source)}
                              >
                                {serverLabel(source.provider_id)}
                              </Chip>
                            )}
                          </For>
                          <For each={failedSources()}>
                            {(source) => (
                              <Chip
                                color="error"
                                variant="outlined"
                                size="small"
                                link
                                onClick={() => void switchProvider(source)}
                              >
                                {serverLabel(source.provider_id)}
                              </Chip>
                            )}
                          </For>
                        </div>
                        <div class="d-flex flex-wrap align-center ga-2">
                          <Show when={activeSource()}>
                            <Button
                              color={watchedLocally() ? 'success' : 'default'}
                              variant="tonal"
                              size="small"
                              rounded="pill"
                              loading={markBusy()}
                              prependIcon={watchedLocally() ? mdiCheckCircle : mdiCheckCircleOutline}
                              aria-label={watchedLocally() ? t('watch.markAsUnwatched') : t('watch.markAsWatched')}
                              aria-pressed={watchedLocally()}
                              onClick={() => void toggleWatched()}
                            >
                              {watchedLocally() ? t('title.watched') : t('watch.notWatched')}
                            </Button>
                          </Show>
                        </div>
                      </div>

                      <Show when={activeSource() && !activeCapabilities().progress}>
                        <Alert type="info" variant="tonal" density="compact">
                          {t('watch.noProgressHint')}
                        </Alert>
                      </Show>
                      <Show when={resumeUnsupported()}>
                        <Alert type="info" variant="tonal" density="compact">
                          {t('watch.resumeUnsupported')}
                        </Alert>
                      </Show>
                      <Show when={watchedLocally()}>
                        <div class="d-flex align-center ga-2 text-caption text-medium-emphasis">
                          <Icon icon={mdiCheckCircle} size={16} color="success" />
                          {t('title.watched')}
                        </div>
                      </Show>
                    </div>
                  </Show>

                  <Card
                    class="fx-player-shell overflow-hidden position-relative"
                    onPointerEnter={onPlayerPointerEnter}
                    onPointerMove={onPlayerPointerMove}
                    onPointerLeave={onPlayerPointerLeave}
                    onPointerDown={onPlayerPointerDown}
                  >
                    <Show
                      when={!resolveLoading() || activeSource()}
                      fallback={
                        <div class="fx-player-loading d-flex align-center justify-center">
                          <ProgressCircular indeterminate color="primary" />
                        </div>
                      }
                    >
                      <Switch
                        fallback={
                          <div class="pa-6 pa-sm-8">
                            <Show
                              when={failedProviderIds().length && !playableSources().length}
                              fallback={
                                <Show
                                  when={whereLinks().length}
                                  fallback={
                                    <StatePanel kind="empty" title={t('title.notAvailable')} body={t('watch.noSource')}>
                                      <Button variant="tonal" onClick={goBackToTitle}>
                                        {t('watch.leaveWatch')}
                                      </Button>
                                    </StatePanel>
                                  }
                                >
                                  <div class="d-flex flex-column ga-3">
                                    <h2 class="text-h6">{t('title.whereToWatch')}</h2>
                                    <div class="d-flex flex-wrap ga-2">
                                      <For each={whereLinks()}>
                                        {(link) => (
                                          <Button
                                            href={link.url}
                                            target="_blank"
                                            rel="noopener noreferrer"
                                            variant="tonal"
                                            rounded="pill"
                                          >
                                            {link.name}
                                          </Button>
                                        )}
                                      </For>
                                    </div>
                                    <Button variant="text" prependIcon={mdiArrowLeft} onClick={goBackToTitle}>
                                      {t('watch.leaveWatch')}
                                    </Button>
                                  </div>
                                </Show>
                              }
                            >
                              <StatePanel
                                kind="error"
                                title={t('watch.allProvidersFailed')}
                                body={t('watch.playbackError')}
                                showRetry
                                retryLabel={t('watch.retryProvider')}
                                onRetry={retryAllProviders}
                              >
                                <Button variant="tonal" onClick={goBackToTitle}>
                                  {t('watch.leaveWatch')}
                                </Button>
                              </StatePanel>
                            </Show>
                          </div>
                        }
                      >
                        <Match when={activeSource() && isDirectVideo()}>
                          <Show
                            when={directUrl()}
                            fallback={
                              <div class="pa-6">
                                <StatePanel kind="error" body={t('watch.playbackError')} />
                              </div>
                            }
                          >
                            <Show keyed when={activeSource()!.provider_id}>
                              {(_providerId) => (
                                <DirectVideoPlayer
                                  src={directUrl()!}
                                  poster={detail()!.fanart_url || detail()!.poster_url}
                                  title={detail()!.title}
                                  resumePosition={resumePosition()}
                                  seekNonce={seekNonce()}
                                  onPlayerEvent={onPlayerEvent}
                                  onReady={onReady}
                                />
                              )}
                            </Show>
                          </Show>
                        </Match>
                        <Match when={activeSource() && selectedProviderId()}>
                          <Show keyed when={selectedProviderId()}>
                            {(providerId) => (
                              <ProviderPlayer
                                providerId={providerId}
                                providerLabel={serverLabel(providerId)}
                                source={activeSource()!}
                                titleRef={titleRef()}
                                type={type()}
                                season={season()}
                                episode={episode()}
                                title={detail()!.title}
                                resumePosition={resumePosition()}
                                seekNonce={seekNonce()}
                                capabilities={activeCapabilities()}
                                onPlayerEvent={onPlayerEvent}
                                onSourceChange={onSourceChange}
                                onFailed={onProviderFailed}
                                onReady={onReady}
                              />
                            )}
                          </Show>
                        </Match>
                      </Switch>
                    </Show>
                    <Show when={!resolveLoading() && activeSource() && providerNeedsAudioSwitch()}>
                      <div
                        class="fx-player-audio-switch"
                        classList={{ 'is-visible': audioSwitchVisible() }}
                        role="group"
                        aria-label={t('watch.audioLanguage')}
                        onFocusIn={onAudioSwitchFocusIn}
                        onFocusOut={onAudioSwitchFocusOut}
                      >
                        <button
                          type="button"
                          class="fx-player-audio-btn"
                          classList={{ 'is-active': audio() === 'sub' }}
                          aria-pressed={audio() === 'sub'}
                          disabled={audioBusy()}
                          onClick={() => void changeAudio('sub')}
                        >
                          {t('watch.audioSub')}
                        </button>
                        <button
                          type="button"
                          class="fx-player-audio-btn"
                          classList={{ 'is-active': audio() === 'dub' }}
                          aria-pressed={audio() === 'dub'}
                          disabled={audioBusy()}
                          onClick={() => void changeAudio('dub')}
                        >
                          {t('watch.audioDub')}
                        </button>
                      </div>
                    </Show>
                  </Card>

                  <Show when={isSeries() && (previousEpisode() || nextEpisode())}>
                    <div class="fx-episode-nav d-flex align-center ga-3 mt-3">
                      <Show when={previousEpisode()}>
                        <Button
                          variant="tonal"
                          size="small"
                          rounded="pill"
                          prependIcon={mdiChevronLeft}
                          onClick={goPreviousEpisode}
                        >
                          {t('watch.previousEpisode')}
                        </Button>
                      </Show>
                      <div class="flex-grow-1" />
                      <Show when={nextEpisode()}>
                        <Button
                          color="primary"
                          variant="tonal"
                          size="small"
                          rounded="pill"
                          appendIcon={mdiChevronRight}
                          onClick={goNextEpisode}
                        >
                          {t('watch.nextEpisode')}
                        </Button>
                      </Show>
                    </div>
                  </Show>
                </div>

                <Show when={isSeries()}>
                  <aside class="fx-episode-aside flex-shrink-0">
                    <Card class="fx-glass rounded-xl pa-3">
                      <div class="d-flex align-center ga-2 mb-2 px-1">
                        <Icon icon={mdiFilmstrip} size={18} class="text-medium-emphasis" />
                        <h2 class="text-subtitle-1 font-weight-bold">{t('watch.episodeList')}</h2>
                      </div>
                      <div class="fx-watch-episodes overflow-y-auto">
                        <List density="compact">
                          <For each={episodes()}>
                            {(ep) => (
                              <ListItem
                                to={`/watch/${type()}/${simklId()}?season=${ep.season}&episode=${ep.episode}`}
                                active={ep.season === season() && ep.episode === episode()}
                                class="rounded-lg"
                              >
                                <span class="d-flex align-center ga-2 min-w-0 flex-grow-1">
                                  <Chip size="x-small" variant="tonal">
                                    {t('watch.episodeCode', { season: ep.season, episode: ep.episode })}
                                  </Chip>
                                  <span class="fx-list-item-title text-body-2 text-truncate">{ep.title}</span>
                                </span>
                              </ListItem>
                            )}
                          </For>
                        </List>
                      </div>
                    </Card>
                  </aside>
                </Show>
              </div>
            </div>
          </Show>
        </Show>
      </Show>
    </div>
  )
}
