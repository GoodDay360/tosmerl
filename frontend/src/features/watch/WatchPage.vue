<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { mdiArrowLeft, mdiCheckCircle, mdiChevronRight, mdiFilmstrip, mdiPlay, mdiWeatherNight } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api, apiFetch } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatClock } from '@/lib/intl'
import {
  findProgressForEpisode,
  hasProgressSlot,
  progressQuery,
  providerDisplayName,
  sortEpisodes,
  titleRefFor,
} from '@/lib/endpoints'
import { ProgressTracker, planInitialResume, planSwitchResume, type ProgressPayload } from '@/lib/progress'
import { getAdapter, orderedPlayableSources, pickNextSource } from '@/providers/adapters/registry'
import { useUiStore } from '@/stores/ui'
import { useAuthStore } from '@/stores/auth'
import StatePanel from '@/components/common/StatePanel.vue'
import ProviderPlayer from '@/components/player/ProviderPlayer.vue'
import DirectVideoPlayer from '@/components/player/DirectVideoPlayer.vue'
import type {
  Capabilities,
  Episode,
  MediaType,
  ProgressView,
  ResolveResponse,
  ResolveSource,
  TitleDetail,
} from '@/lib/types'
import type { PlayerEvent } from '@/providers/adapters/types'

const route = useRoute()
const router = useRouter()
const { t } = useTypedI18n()
const ui = useUiStore()
const auth = useAuthStore()

const type = computed<MediaType>(() => {
  const value = String(route.params.type)
  return value === 'tv' || value === 'anime' ? value : 'movie'
})
const simklId = computed(() => String(route.params.simklId))
const titleRef = computed(() => titleRefFor(simklId.value))
const isSeries = computed(() => type.value !== 'movie')
const season = computed<number | null>(() => {
  if (!isSeries.value) return null
  const n = Number(route.query.season)
  return Number.isFinite(n) && n >= 0 ? Math.trunc(n) : 1
})
const episode = computed<number | null>(() => {
  if (!isSeries.value) return null
  const n = Number(route.query.episode)
  return Number.isFinite(n) && n >= 1 ? Math.trunc(n) : 1
})
const restartRequested = computed(() => route.query.restart === '1')

const detail = ref<TitleDetail | null>(null)
const episodes = ref<Episode[]>([])
const resolveData = ref<ResolveResponse | null>(null)
const initialProgress = ref<ProgressView | null>(null)
const loading = ref(true)
const error = ref('')
const resolveLoading = ref(false)

const selectedProviderId = ref<string | null>(null)
const failedProviderIds = ref<string[]>([])
const activeSource = ref<ResolveSource | null>(null)
const activeCapabilities = ref<Capabilities>({ progress: false, seek: false, resume: false, subtitles: false })
const latestPosition = ref(0)
const latestDuration = ref(0)
const resumePosition = ref(0)
const resumeUnsupported = ref(false)
const watchedLocally = ref(false)
const markBusy = ref(false)

const playerRef = ref<InstanceType<typeof ProviderPlayer> | null>(null)
let tracker: ProgressTracker | null = null
let resolveSeq = 0

const allPlayableSources = computed(() => orderedPlayableSources(resolveData.value?.sources ?? [], []))
const playableSources = computed(() =>
  orderedPlayableSources(resolveData.value?.sources ?? [], failedProviderIds.value),
)
const failedSources = computed(() =>
  (resolveData.value?.sources ?? []).filter((s) => failedProviderIds.value.includes(s.provider_id)),
)
const whereLinks = computed(() => resolveData.value?.where_to_watch ?? [])
const nextEpisode = computed<Episode | null>(() => {
  if (!isSeries.value || !episodes.value.length || season.value === null || episode.value === null) return null
  const sorted = sortEpisodes(episodes.value)
  const idx = sorted.findIndex((ep) => ep.season === season.value && ep.episode === episode.value)
  return idx >= 0 ? (sorted[idx + 1] ?? null) : null
})
const sourceLabel = computed(() => {
  if (!isSeries.value) return t('watch.movieLabel')
  return t('watch.seasonEpisode', { season: season.value ?? 0, episode: episode.value ?? 0 })
})
const isDirectVideo = computed(() => {
  const source = activeSource.value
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
    key: { titleRef: titleRef.value, type: type.value, season: season.value, episode: episode.value },
    providerId: source.provider_id,
    capabilities: caps,
    save: async (payload: ProgressPayload, options: { keepalive: boolean }) => {
      return apiFetch<{ applied?: boolean }>('/progress', {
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
        },
        keepalive: options.keepalive,
      })
    },
  })
}

function selectSource(source: ResolveSource, mode: 'initial' | 'switch' = 'initial'): void {
  if (selectedProviderId.value && selectedProviderId.value !== source.provider_id) {
    destroyTracker()
  }
  selectedProviderId.value = source.provider_id
  activeSource.value = source
  activeCapabilities.value = capabilitiesFor(source)
  const caps = activeCapabilities.value
  const plan =
    mode === 'initial'
      ? planInitialResume(initialProgress.value, caps, restartRequested.value)
      : planSwitchResume(
          initialProgress.value,
          caps,
          latestPosition.value,
          latestDuration.value,
          restartRequested.value,
        )
  resumeUnsupported.value = plan.unsupported
  resumePosition.value = plan.position
  if (plan.alreadyWatched) watchedLocally.value = true
  buildTracker(source)
}

function trySelectInitial(): void {
  if (!resolveData.value) return
  const sources = playableSources.value
  if (!sources.length) return
  const queryProvider = typeof route.query.provider === 'string' ? route.query.provider : null
  const preferred = (queryProvider && sources.find((s) => s.provider_id === queryProvider)) || sources[0]
  selectSource(preferred, 'initial')
  if (initialProgress.value?.watched) watchedLocally.value = true
}

function onProviderFailed(providerId: string): void {
  if (!failedProviderIds.value.includes(providerId)) failedProviderIds.value.push(providerId)
  ui.notify(t('watch.providerFailed', { provider: providerDisplayName(providerId) }), 'info')
  destroyTracker()
  const next = pickNextSource(resolveData.value?.sources ?? [], failedProviderIds.value)
  if (next) {
    selectSource(next, 'switch')
  } else {
    selectedProviderId.value = null
    activeSource.value = null
  }
}

function onPlayerEvent(event: PlayerEvent): void {
  latestPosition.value = event.position
  latestDuration.value = event.duration
  if (event.event === 'ended' || (event.duration > 0 && event.position / event.duration >= 0.9))
    watchedLocally.value = true
  tracker?.handleEvent(event)
}

function onReady(): void {
  if (resumePosition.value > 0 && activeCapabilities.value.resume) {
    ui.notify(t('watch.resumingAt', { time: formatClock(resumePosition.value) }), 'info')
  }
}

function onSourceChange(payload: { season?: number; episode?: number }): void {
  if (!isSeries.value || !hasProgressSlot(payload.season, payload.episode)) return
  if (payload.season === season.value && payload.episode === episode.value) return
  destroyTracker()
  void router.replace({
    name: 'watch',
    params: { type: type.value, simklId: simklId.value },
    query: { ...route.query, ...progressQuery(payload.season, payload.episode) },
  })
}

async function switchProvider(source: ResolveSource): Promise<void> {
  if (source.provider_id === selectedProviderId.value && !failedProviderIds.value.includes(source.provider_id)) return
  destroyTracker()
  failedProviderIds.value = failedProviderIds.value.filter((id) => id !== source.provider_id)
  try {
    const progress = await findProgressForEpisode(titleRef.value, type.value, season.value, episode.value)
    if (progress) initialProgress.value = progress
  } catch {
    /* use in-memory position */
  }
  selectSource(source, 'switch')
}

function retryAllProviders(): void {
  failedProviderIds.value = []
  trySelectInitial()
}

async function markWatched(): Promise<void> {
  if (markBusy.value) return
  markBusy.value = true
  try {
    const position = latestPosition.value > 0 ? latestPosition.value : (initialProgress.value?.position_seconds ?? null)
    const duration = latestDuration.value > 0 ? latestDuration.value : (initialProgress.value?.duration_seconds ?? null)
    await apiFetch('/progress', {
      method: 'PUT',
      body: {
        title_ref: titleRef.value,
        type: type.value,
        season: season.value,
        episode: episode.value,
        position_seconds: position,
        duration_seconds: duration,
        watched: true,
        provider_id: selectedProviderId.value,
        client_updated_at: new Date().toISOString(),
      },
    })
    watchedLocally.value = true
    ui.notify(t('watch.watchedMarked'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    markBusy.value = false
  }
}

async function loadResolve(): Promise<void> {
  const seq = ++resolveSeq
  resolveLoading.value = true
  try {
    const query: Record<string, string | number> = { title_ref: titleRef.value, type: type.value }
    if (isSeries.value) {
      query.season = season.value ?? 1
      query.episode = episode.value ?? 1
    }
    const response = await api.get<ResolveResponse>('/providers/resolve', query)
    if (seq !== resolveSeq) return
    resolveData.value = response
  } catch (err) {
    if (seq !== resolveSeq) return
    error.value = translateError(t, err)
  } finally {
    if (seq === resolveSeq) resolveLoading.value = false
  }
}

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  detail.value = null
  resolveData.value = null
  initialProgress.value = null
  selectedProviderId.value = null
  activeSource.value = null
  failedProviderIds.value = []
  latestPosition.value = 0
  latestDuration.value = 0
  watchedLocally.value = false
  try {
    const [detailResult, progressResult] = await Promise.all([
      api.get<TitleDetail>(`/titles/${type.value}/${encodeURIComponent(simklId.value)}`),
      findProgressForEpisode(titleRef.value, type.value, season.value, episode.value),
    ])
    detail.value = detailResult
    initialProgress.value = progressResult
    document.title = `${detailResult.title} | TosMerl`
    if (isSeries.value) {
      try {
        const response = await api.get<{ items: Episode[] }>(
          `/titles/${type.value}/${encodeURIComponent(simklId.value)}/episodes`,
        )
        episodes.value = sortEpisodes(response.items ?? [])
      } catch {
        episodes.value = []
      }
    }
    await loadResolve()
    if (!error.value) trySelectInitial()
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
    await nextTick()
  }
}

function nextEpisodeRoute(): { name: string; params: Record<string, string>; query: Record<string, string> } | null {
  if (!nextEpisode.value) return null
  return {
    name: 'watch',
    params: { type: type.value, simklId: simklId.value },
    query: { season: String(nextEpisode.value.season), episode: String(nextEpisode.value.episode) },
  }
}

function goNextEpisode(): void {
  const target = nextEpisodeRoute()
  if (target) void router.push(target)
}

function goBackToTitle(): void {
  void router.push({ name: 'title', params: { type: type.value, simklId: simklId.value } })
}

function onVisibility(): void {
  if (document.visibilityState === 'hidden') void tracker?.flushNow(true)
}
function onPageHide(): void {
  void tracker?.flushNow(true)
}

onMounted(() => {
  void load()
  document.addEventListener('visibilitychange', onVisibility)
  window.addEventListener('pagehide', onPageHide)
})
onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', onVisibility)
  window.removeEventListener('pagehide', onPageHide)
  destroyTracker()
})
void auth
</script>

<template>
  <div class="fx-watch-page">
    <StatePanel v-if="loading" kind="loading" :body="t('watch.loadingPlayer')" class="fx-wrap mt-6" />
    <div v-else-if="error" class="fx-wrap mt-6">
      <StatePanel kind="error" :body="error" show-retry @retry="load">
        <v-btn variant="tonal" :prepend-icon="mdiArrowLeft" @click="goBackToTitle">{{ t('watch.leaveWatch') }}</v-btn>
      </StatePanel>
    </div>

    <template v-else-if="detail">
      <div class="fx-wrap py-4 py-sm-6">
        <div class="d-flex flex-wrap align-center justify-space-between ga-3 mb-3">
          <v-btn variant="text" :prepend-icon="mdiArrowLeft" @click="goBackToTitle">{{ t('watch.leaveWatch') }}</v-btn>
          <div class="text-sm-right min-w-0">
            <div class="font-weight-bold text-truncate fx-watch-title">{{ detail.title }}</div>
            <div class="text-caption text-medium-emphasis">{{ sourceLabel }}</div>
          </div>
        </div>

        <div class="d-flex flex-column flex-lg-row ga-4">
          <div class="flex-grow-1 min-w-0">
            <div v-if="allPlayableSources.length" class="fx-glass rounded-xl pa-3 pa-sm-4 mb-4 d-flex flex-column ga-3">
              <div class="d-flex flex-wrap align-center justify-space-between ga-2">
                <div class="d-flex flex-wrap align-center ga-2">
                  <span class="text-caption text-medium-emphasis">{{ t('watch.provider') }}</span>
                  <v-chip
                    v-for="source in allPlayableSources"
                    :key="source.provider_id"
                    :color="
                      failedProviderIds.includes(source.provider_id)
                        ? 'error'
                        : selectedProviderId === source.provider_id
                          ? 'primary'
                          : undefined
                    "
                    :variant="selectedProviderId === source.provider_id ? 'flat' : 'outlined'"
                    size="small"
                    @click="switchProvider(source)"
                  >
                    {{ providerDisplayName(source.provider_id) }}
                  </v-chip>
                  <v-chip
                    v-for="source in failedSources"
                    :key="`failed-${source.provider_id}`"
                    color="error"
                    variant="outlined"
                    size="small"
                    @click="switchProvider(source)"
                  >
                    {{ providerDisplayName(source.provider_id) }}
                  </v-chip>
                </div>
                <div class="d-flex flex-wrap align-center ga-2">
                  <v-btn
                    v-if="!activeCapabilities.progress && activeSource"
                    color="primary"
                    variant="tonal"
                    size="small"
                    rounded="pill"
                    :loading="markBusy"
                    :prepend-icon="mdiCheckCircle"
                    @click="markWatched"
                  >
                    {{ t('watch.markAsWatched') }}
                  </v-btn>
                  <v-btn
                    v-if="nextEpisode"
                    color="primary"
                    variant="tonal"
                    size="small"
                    rounded="pill"
                    :append-icon="mdiChevronRight"
                    @click="goNextEpisode"
                  >
                    {{ t('watch.nextEpisode') }}
                  </v-btn>
                </div>
              </div>

              <v-alert
                v-if="activeSource && !activeCapabilities.progress"
                type="info"
                variant="tonal"
                density="compact"
              >
                {{ t('watch.noProgressHint') }}
              </v-alert>
              <v-alert v-if="resumeUnsupported" type="info" variant="tonal" density="compact">
                {{ t('watch.resumeUnsupported') }}
              </v-alert>
              <div v-if="watchedLocally" class="d-flex align-center ga-2 text-caption text-medium-emphasis">
                <v-icon :icon="mdiCheckCircle" size="16" color="success" />
                {{ t('title.watched') }}
              </div>
            </div>
            <v-card class="fx-player-shell overflow-hidden" elevation="0">
              <div v-if="resolveLoading" class="fx-player-loading d-flex align-center justify-center">
                <v-progress-circular indeterminate color="primary" />
              </div>

              <template v-else-if="activeSource && isDirectVideo">
                <DirectVideoPlayer
                  v-if="isDirectUrlAllowed(activeSource.url)"
                  :key="`${activeSource.provider_id}-${activeSource.url}-${resumePosition}`"
                  :src="isDirectUrlAllowed(activeSource.url) as string"
                  :poster="detail.fanart_url || detail.poster_url"
                  :title="detail.title"
                  :resume-position="resumePosition"
                  @player-event="onPlayerEvent"
                  @ready="onReady"
                />
                <div v-else class="pa-6">
                  <StatePanel kind="error" :body="t('watch.playbackError')" />
                </div>
              </template>

              <template v-else-if="activeSource && selectedProviderId">
                <ProviderPlayer
                  ref="playerRef"
                  :key="`${selectedProviderId}-${activeSource.url}-${resumePosition}`"
                  :provider-id="selectedProviderId"
                  :source="activeSource"
                  :title-ref="titleRef"
                  :type="type"
                  :season="season"
                  :episode="episode"
                  :title="detail.title"
                  :resume-position="resumePosition"
                  :capabilities="activeCapabilities"
                  @player-event="onPlayerEvent"
                  @source-change="onSourceChange"
                  @failed="onProviderFailed"
                  @ready="onReady"
                />
              </template>

              <div v-else class="pa-6 pa-sm-8">
                <StatePanel
                  v-if="failedProviderIds.length && !playableSources.length"
                  kind="error"
                  :title="t('watch.allProvidersFailed')"
                  :body="t('watch.playbackError')"
                  show-retry
                  :retry-label="t('watch.retryProvider')"
                  @retry="retryAllProviders"
                >
                  <v-btn variant="tonal" @click="goBackToTitle">{{ t('watch.leaveWatch') }}</v-btn>
                </StatePanel>
                <div v-else-if="whereLinks.length" class="d-flex flex-column ga-3">
                  <h2 class="text-h6">{{ t('title.whereToWatch') }}</h2>
                  <div class="d-flex flex-wrap ga-2">
                    <v-btn
                      v-for="link in whereLinks"
                      :key="link.url"
                      :href="link.url"
                      target="_blank"
                      rel="noopener noreferrer"
                      variant="tonal"
                      rounded="pill"
                    >
                      {{ link.name }}
                    </v-btn>
                  </div>
                  <v-btn variant="text" :prepend-icon="mdiArrowLeft" @click="goBackToTitle">{{
                    t('watch.leaveWatch')
                  }}</v-btn>
                </div>
                <StatePanel v-else kind="empty" :title="t('title.notAvailable')" :body="t('watch.noSource')">
                  <v-btn variant="tonal" @click="goBackToTitle">{{ t('watch.leaveWatch') }}</v-btn>
                </StatePanel>
              </div>
            </v-card>
          </div>

          <aside v-if="isSeries" class="fx-episode-aside flex-shrink-0">
            <v-card class="fx-glass rounded-xl pa-3" elevation="0">
              <div class="d-flex align-center ga-2 mb-2 px-1">
                <v-icon :icon="mdiFilmstrip" size="18" class="text-medium-emphasis" />
                <h2 class="text-subtitle-1 font-weight-bold">{{ t('watch.episodeList') }}</h2>
              </div>
              <div class="fx-watch-episodes overflow-y-auto">
                <v-list density="compact" bg-color="transparent" nav>
                  <v-list-item
                    v-for="ep in episodes"
                    :key="`${ep.season}-${ep.episode}`"
                    :to="{
                      name: 'watch',
                      params: { type, simklId: simklId },
                      query: { season: String(ep.season), episode: String(ep.episode) },
                    }"
                    :active="ep.season === season && ep.episode === episode"
                    rounded="lg"
                    color="primary"
                  >
                    <template #prepend>
                      <v-chip size="x-small" variant="tonal">{{
                        t('watch.episodeCode', { season: ep.season, episode: ep.episode })
                      }}</v-chip>
                    </template>
                    <v-list-item-title class="text-body-2 text-truncate">{{ ep.title }}</v-list-item-title>
                  </v-list-item>
                </v-list>
              </div>
            </v-card>
          </aside>
        </div>

        <div v-if="nextEpisode" class="mt-4">
          <v-card
            class="fx-glass rounded-xl pa-4 d-flex flex-wrap align-center justify-space-between ga-3"
            elevation="0"
          >
            <div class="d-flex align-center ga-3 min-w-0">
              <div class="fx-next-thumb rounded-lg overflow-hidden flex-shrink-0">
                <v-img v-if="nextEpisode.still_url" :src="nextEpisode.still_url" :alt="nextEpisode.title" cover />
                <div v-else class="d-flex align-center justify-center h-full">
                  <v-icon :icon="mdiWeatherNight" size="22" class="text-medium-emphasis" />
                </div>
              </div>
              <div class="min-w-0">
                <div class="text-caption text-medium-emphasis">{{ t('watch.nextEpisode') }}</div>
                <div class="font-weight-bold text-truncate">{{ nextEpisode.title }}</div>
              </div>
            </div>
            <v-btn color="primary" rounded="pill" :prepend-icon="mdiPlay" @click="goNextEpisode">
              {{ t('watch.nextEpisode') }}
            </v-btn>
          </v-card>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.fx-player-shell {
  background: rgb(var(--v-theme-crust));
  border-radius: 18px;
  border: 1px solid rgba(var(--v-theme-overlay0), 0.28);
  box-shadow: 0 24px 60px -24px rgba(var(--v-theme-crust), 0.9);
}
.fx-player-shell :deep(.fx-player-frame),
.fx-player-shell :deep(.fx-direct-frame) {
  border: 0;
  border-radius: 0;
}
.fx-player-loading {
  aspect-ratio: 16 / 9;
}
.fx-episode-aside {
  width: 100%;
}
@media (min-width: 1280px) {
  .fx-episode-aside {
    width: 320px;
  }
}
.fx-watch-episodes {
  max-height: 520px;
}
.fx-next-thumb {
  width: 96px;
  aspect-ratio: 16 / 9;
  background: rgb(var(--v-theme-surface0));
}
.fx-watch-title {
  max-width: 70vw;
}
</style>
