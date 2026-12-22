<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  mdiCalendar,
  mdiFilmstrip,
  mdiLayers,
  mdiLinkVariant,
  mdiMovieOpen,
  mdiOpenInNew,
  mdiPlay,
  mdiReplay,
} from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDate, formatNumber } from '@/lib/intl'
import {
  findProgressForEpisode,
  hasProgressSlot,
  progressQuery,
  providerDisplayName,
  seasonOrder,
  sortEpisodes,
  titleRefFor,
} from '@/lib/endpoints'
import { plainText } from '@/lib/text'
import { refreshAos } from '@/plugins/aos'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import FavoriteButton from '@/components/common/FavoriteButton.vue'
import TrailerDialog from '@/components/player/TrailerDialog.vue'
import type { Episode, MediaType, ProgressView, ResolveResponse, ResolveSource, TitleDetail } from '@/lib/types'

const route = useRoute()
const router = useRouter()
const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const ui = useUiStore()

const type = computed<MediaType>(() => {
  const value = String(route.params.type)
  return value === 'tv' || value === 'anime' ? value : 'movie'
})
const simklId = computed(() => String(route.params.simklId))
const titleRef = computed(() => titleRefFor(simklId.value))

const detail = ref<TitleDetail | null>(null)
const episodes = ref<Episode[]>([])
const loading = ref(true)
const error = ref('')
const episodesStale = ref(false)

const selectedSeason = ref<number>(1)
const selectedEpisode = ref<number>(1)
const episodeProgress = ref<ProgressView | null>(null)

const resolveData = ref<ResolveResponse | null>(null)
const resolveLoading = ref(false)
const resolveError = ref('')

const favorited = ref(false)
const trailerDialog = ref(false)
const activeTrailer = ref<ResolveSource | null>(null)
const episodesSection = ref<HTMLElement | null>(null)

const isSeries = computed(() => type.value === 'tv' || type.value === 'anime')
const seasons = computed(() => {
  const fromDetail = detail.value?.seasons ?? []
  if (fromDetail.length) return fromDetail.slice().sort((a, b) => seasonOrder(a.season) - seasonOrder(b.season))
  const set = new Set(episodes.value.map((ep) => ep.season))
  return [...set]
    .sort((a, b) => seasonOrder(a) - seasonOrder(b))
    .map((season) => ({
      season,
      episode_count: episodes.value.filter((ep) => ep.season === season).length,
    }))
})
const seasonEpisodes = computed(() => sortEpisodes(episodes.value.filter((ep) => ep.season === selectedSeason.value)))
const episodeCount = computed(() => {
  const fromSeasons = seasons.value.reduce((sum, s) => sum + (s.episode_count ?? 0), 0)
  if (fromSeasons > 0) return fromSeasons
  return episodes.value.length
})
const playableSources = computed(() =>
  (resolveData.value?.sources ?? []).filter((src) => !src.is_trailer && src.source_type === 'direct'),
)
const trailerSources = computed(() => (resolveData.value?.sources ?? []).filter((src) => src.is_trailer))
const whereLinks = computed(() => resolveData.value?.where_to_watch ?? [])
const showWhereToWatch = computed(() => playableSources.value.length === 0 && whereLinks.value.length > 0)
const showNotAvailable = computed(
  () =>
    !resolveLoading.value && !resolveError.value && playableSources.value.length === 0 && whereLinks.value.length === 0,
)

const heroImage = computed(() => detail.value?.fanart_url || detail.value?.poster_url || '')
const heroArtStyle = computed(() => (heroImage.value ? { backgroundImage: `url("${heroImage.value}")` } : undefined))

const castNames = computed(() => {
  const raw = detail.value?.cast
  if (!raw) return []
  return raw
    .map((entry) => (typeof entry === 'string' ? entry : (entry?.name ?? '')))
    .map((name) => name.trim())
    .filter(Boolean)
})
const directorName = computed(() => detail.value?.director?.trim() ?? '')

const metaLine = computed(() => {
  const d = detail.value
  if (!d) return ''
  const parts: string[] = []
  if (d.year) parts.push(String(d.year))
  if (d.genres?.length) parts.push(d.genres.join(', '))
  if (isSeries.value && episodeCount.value > 0) {
    parts.push(t('title.episodeCount', { count: formatNumber(episodeCount.value, prefs.locale) }))
  }
  if (d.quality) parts.push(d.quality)
  if (d.rating !== null && d.rating !== undefined) parts.push(formatNumber(d.rating, prefs.locale))
  return parts.join(' · ')
})

const hasResume = computed(() => {
  const pos = episodeProgress.value?.position_seconds ?? 0
  return pos > 0 && !episodeProgress.value?.watched
})
const progressPct = computed(() => {
  const p = episodeProgress.value
  if (!p || !p.duration_seconds || p.duration_seconds <= 0 || p.position_seconds === null) return 0
  return Math.max(0, Math.min(100, (p.position_seconds / p.duration_seconds) * 100))
})
const primaryCtaLabel = computed(() => {
  if (!hasResume.value) return t('title.watchNow')
  if (isSeries.value) {
    return t('title.resumeEpisode', { season: selectedSeason.value, episode: selectedEpisode.value })
  }
  return t('title.resumeMovie')
})

function seasonLabel(season: number): string {
  return season === 0 ? t('title.specials') : t('title.season', { season })
}

const seasonOptions = computed(() =>
  seasons.value.map((season) => {
    const count = season.episode_count ?? episodes.value.filter((ep) => ep.season === season.season).length
    return {
      value: season.season,
      title: seasonLabel(season.season),
      subtitle: count > 0 ? t('title.episodeCount', { count: formatNumber(count, prefs.locale) }) : undefined,
    }
  }),
)

function onSeasonSelect(value: number | null): void {
  if (typeof value !== 'number' || value === selectedSeason.value) return
  selectSeason(value)
}

let resolveSeq = 0
async function loadProviderResolve(): Promise<void> {
  if (!detail.value) return
  const seq = ++resolveSeq
  resolveLoading.value = true
  resolveError.value = ''
  try {
    const query: Record<string, string | number> = { title_ref: titleRef.value, type: type.value }
    if (isSeries.value) {
      query.season = selectedSeason.value
      query.episode = selectedEpisode.value
    }
    const response = await api.get<ResolveResponse>('/providers/resolve', query)
    if (seq !== resolveSeq) return
    resolveData.value = response
  } catch (err) {
    if (seq !== resolveSeq) return
    resolveError.value = translateError(t, err)
    resolveData.value = null
  } finally {
    if (seq === resolveSeq) resolveLoading.value = false
  }
}

async function loadEpisodeProgress(): Promise<void> {
  try {
    const progress = await findProgressForEpisode(
      titleRef.value,
      type.value,
      selectedSeason.value,
      selectedEpisode.value,
    )
    if (progress) {
      episodeProgress.value = progress
    } else if (detail.value?.user_state?.progress && matchesSelection(detail.value.user_state.progress)) {
      episodeProgress.value = detail.value.user_state.progress
    } else {
      episodeProgress.value = null
    }
  } catch {
    episodeProgress.value = null
  }
}

function matchesSelection(progress: ProgressView): boolean {
  if (progress.title_ref !== titleRef.value) return false
  if (!isSeries.value) return true
  return (progress.season ?? null) === selectedSeason.value && (progress.episode ?? null) === selectedEpisode.value
}

let loadSeq = 0
async function load(): Promise<void> {
  const seq = ++loadSeq
  loading.value = true
  error.value = ''
  detail.value = null
  episodes.value = []
  resolveData.value = null
  episodeProgress.value = null
  try {
    const fetchedDetail = await api.get<TitleDetail>(`/titles/${type.value}/${encodeURIComponent(simklId.value)}`)
    if (seq !== loadSeq) return
    detail.value = fetchedDetail
    favorited.value = Boolean(fetchedDetail.user_state?.favorited)
    document.title = `${fetchedDetail.title} | TosMerl`

    if (type.value !== 'movie') {
      try {
        const response = await api.get<{ items: Episode[]; stale?: boolean }>(
          `/titles/${type.value}/${encodeURIComponent(simklId.value)}/episodes`,
        )
        if (seq !== loadSeq) return
        episodes.value = sortEpisodes(response.items ?? [])
        episodesStale.value = Boolean(response.stale)
      } catch {
        if (seq !== loadSeq) return
        episodes.value = []
      }
      const userProgress = fetchedDetail.user_state?.progress
      const matchingUserProgress = hasProgressSlot(userProgress?.season, userProgress?.episode)
        ? episodes.value.find((ep) => ep.season === userProgress?.season && ep.episode === userProgress?.episode)
        : undefined
      if (matchingUserProgress) {
        selectedSeason.value = userProgress?.season ?? 1
        selectedEpisode.value = userProgress?.episode ?? 1
      } else {
        const firstSeason = seasons.value[0]?.season ?? 1
        selectedSeason.value = firstSeason
        const firstEpisode = episodes.value.find((ep) => ep.season === firstSeason)
        selectedEpisode.value = firstEpisode?.episode ?? 1
      }
      await loadEpisodeProgress()
    } else {
      await loadEpisodeProgress()
    }
    await loadProviderResolve()
  } catch (err) {
    if (seq !== loadSeq) return
    error.value = translateError(t, err)
  } finally {
    if (seq === loadSeq) loading.value = false
    await nextTick()
    refreshAos(true)
  }
}

function selectSeason(season: number): void {
  selectedSeason.value = season
  const first = episodes.value.find((ep) => ep.season === season)
  selectedEpisode.value = first?.episode ?? 1
  void loadEpisodeProgress()
  void loadProviderResolve()
}

function watchEpisode(episode: Episode): void {
  selectedSeason.value = episode.season
  selectedEpisode.value = episode.episode
  goWatch(false)
}

function goWatch(restart = false): void {
  const query: Record<string, string> = isSeries.value ? progressQuery(selectedSeason.value, selectedEpisode.value) : {}
  if (restart) query.restart = '1'
  void router.push({
    name: 'watch',
    params: { type: type.value, simklId: simklId.value },
    query,
  })
}

function openTrailer(source: ResolveSource): void {
  activeTrailer.value = source
  trailerDialog.value = true
}

function onFavoriteUpdated(value: boolean): void {
  favorited.value = value
}

async function copyLink(): Promise<void> {
  try {
    await navigator.clipboard.writeText(window.location.href)
    ui.notify(t('title.linkCopied'), 'success')
  } catch {
    ui.notify(t('title.linkCopied'), 'info')
  }
}

function scrollToEpisodes(): void {
  if (!episodesSection.value) return
  const reduced = typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  episodesSection.value.scrollIntoView({ behavior: reduced ? 'auto' : 'smooth', block: 'start' })
}

watch(
  () => [route.params.type, route.params.simklId],
  () => {
    void load()
  },
)

onMounted(() => void load())
</script>

<template>
  <div class="fx-title-page pb-8" :class="{ 'fx-title-page--movie': !isSeries }">
    <StatePanel v-if="loading" kind="loading" :body="t('app.loading')" class="fx-wrap mt-6" />

    <div v-else-if="error" class="fx-wrap mt-6">
      <StatePanel kind="error" :body="error" show-retry @retry="load" />
    </div>

    <template v-else-if="detail">
      <section class="fx-title-hero position-relative overflow-hidden">
        <div class="fx-title-hero-art" :style="heroArtStyle" aria-hidden="true" />
        <div class="fx-title-hero-scrim" aria-hidden="true" />
        <div class="fx-wrap fx-title-hero-content position-relative">
          <div class="fx-title-hero-copy d-flex flex-column align-start">
            <div class="d-flex flex-wrap align-center ga-2 mb-3">
              <span class="fx-hero-kicker">{{ t(`type.${detail.type}`) }}</span>
              <span v-if="detail.maturity_rating" class="fx-meta-badge">{{ detail.maturity_rating }}</span>
            </div>

            <h1 class="fx-hero-title fx-detail-title">{{ detail.title }}</h1>

            <div v-if="metaLine" class="fx-meta-line">{{ metaLine }}</div>

            <p class="fx-detail-overview">{{ plainText(detail.overview) || t('title.noOverview') }}</p>

            <div v-if="castNames.length" class="fx-credit-line">
              <span class="fx-credit-label">{{ t('title.cast') }}</span>
              <span>{{ castNames.slice(0, 5).join(', ') }}</span>
            </div>
            <div v-if="directorName" class="fx-credit-line">
              <span class="fx-credit-label">{{ t('title.director') }}</span>
              <span>{{ directorName }}</span>
            </div>

            <div class="fx-detail-icon-row d-flex align-center ga-1 my-4">
              <FavoriteButton
                :key="`fav-${titleRef}`"
                :title-ref="titleRef"
                :type="type"
                :title-name="detail?.title"
                :initial-favorited="favorited"
                size="small"
                quiet
                @updated="onFavoriteUpdated"
              />
              <v-tooltip v-if="trailerSources.length" :text="t('title.watchTrailer')" location="top">
                <template #activator="{ props }">
                  <v-btn
                    v-bind="props"
                    variant="text"
                    size="small"
                    :icon="mdiMovieOpen"
                    class="fx-hero-icon-btn"
                    :aria-label="t('title.watchTrailer')"
                    @click="openTrailer(trailerSources[0])"
                  />
                </template>
              </v-tooltip>
              <v-tooltip :text="t('title.copyLink')" location="top">
                <template #activator="{ props }">
                  <v-btn
                    v-bind="props"
                    variant="text"
                    size="small"
                    :icon="mdiLinkVariant"
                    class="fx-hero-icon-btn"
                    :aria-label="t('title.copyLink')"
                    @click="copyLink"
                  />
                </template>
              </v-tooltip>
              <v-tooltip v-if="detail.simkl_url" :text="t('common.viewOnSimkl')" location="top">
                <template #activator="{ props }">
                  <v-btn
                    v-bind="props"
                    :href="detail.simkl_url"
                    target="_blank"
                    rel="noopener noreferrer"
                    variant="text"
                    size="small"
                    :icon="mdiOpenInNew"
                    class="fx-hero-icon-btn"
                    :aria-label="t('common.viewOnSimkl')"
                  />
                </template>
              </v-tooltip>
            </div>

            <div class="fx-hero-cta d-flex flex-column align-start ga-2">
              <template v-if="playableSources.length && !resolveLoading">
                <v-btn
                  class="fx-pill-cta fx-cta-responsive fx-cta-primary"
                  variant="flat"
                  rounded="pill"
                  size="large"
                  @click="goWatch(false)"
                >
                  <template #default>
                    <v-icon :icon="mdiPlay" size="22" />
                    <span>{{ primaryCtaLabel }}</span>
                    <span v-if="hasResume" class="fx-cta-progress" aria-hidden="true">
                      <span class="fx-cta-fill" :style="{ width: `${progressPct}%` }" />
                    </span>
                  </template>
                </v-btn>
                <v-btn
                  v-if="hasResume"
                  variant="text"
                  rounded="pill"
                  class="fx-hero-quiet-btn"
                  :prepend-icon="mdiReplay"
                  @click="goWatch(true)"
                >
                  {{ t('title.playFromBeginning') }}
                </v-btn>
              </template>

              <div v-else-if="resolveLoading" class="d-flex align-center ga-2 text-body-2 fx-hero-quiet-text">
                <v-progress-circular indeterminate size="18" color="primary" />
                {{ t('app.loading') }}
              </div>

              <v-alert v-else-if="resolveError" type="error" variant="tonal" density="compact">{{
                resolveError
              }}</v-alert>

              <template v-else>
                <div v-if="showWhereToWatch" class="d-flex flex-column ga-2">
                  <span class="text-caption fx-hero-quiet-text">{{ t('title.whereToWatch') }}</span>
                  <div class="d-flex flex-wrap ga-2">
                    <v-btn
                      v-for="link in whereLinks"
                      :key="link.url"
                      :href="link.url"
                      target="_blank"
                      rel="noopener noreferrer"
                      variant="tonal"
                      size="small"
                      rounded="pill"
                      :append-icon="mdiOpenInNew"
                    >
                      {{ link.name }}
                    </v-btn>
                  </div>
                </div>
                <div v-else-if="showNotAvailable" class="d-flex align-center ga-2 text-body-2 fx-hero-quiet-text">
                  <v-icon :icon="mdiFilmstrip" size="18" />
                  {{ t('title.notAvailable') }}
                </div>
              </template>

              <v-btn
                v-if="isSeries && episodes.length"
                variant="text"
                rounded="pill"
                class="fx-hero-quiet-btn"
                :prepend-icon="mdiLayers"
                @click="scrollToEpisodes"
              >
                {{ t('title.moreEpisodes') }}
              </v-btn>
            </div>
          </div>
        </div>
      </section>

      <div v-if="detail.stale" class="fx-wrap pt-4">
        <v-alert type="info" variant="tonal" density="compact">{{ t('common.staleData') }}</v-alert>
      </div>

      <div v-if="isSeries" class="fx-wrap pt-7 d-flex flex-column ga-7">
        <section ref="episodesSection" data-aos="animate__fadeInUp" data-aos-delay="50">
          <div class="fx-episodes-head d-flex flex-wrap align-center justify-space-between ga-3 mb-4">
            <h2 class="text-h6 text-sm-h5">{{ t('title.episodes') }}</h2>
            <v-autocomplete
              :model-value="selectedSeason"
              :items="seasonOptions"
              item-title="title"
              item-value="value"
              :label="t('title.seasonFilter')"
              :menu-props="{ maxHeight: 280, contentClass: 'fx-season-menu' }"
              :list-props="{ density: 'compact' }"
              density="compact"
              variant="outlined"
              rounded="pill"
              hide-details
              auto-select-first
              class="fx-season-select"
              @update:model-value="onSeasonSelect"
            />
          </div>
          <v-alert v-if="episodesStale" type="info" variant="tonal" density="compact" class="mb-3">{{
            t('common.staleData')
          }}</v-alert>
          <StatePanel v-if="!seasonEpisodes.length" kind="empty" :body="t('title.noEpisodes')" />
          <div v-else class="d-flex flex-column ga-2">
            <v-card
              v-for="episode in seasonEpisodes"
              :key="`${episode.season}-${episode.episode}`"
              class="fx-episode-row pa-2 pa-sm-3"
              :class="{
                'fx-episode-selected': episode.episode === selectedEpisode && episode.season === selectedSeason,
              }"
              elevation="0"
              v-ripple
              @click="watchEpisode(episode)"
            >
              <div class="fx-episode-row-inner d-flex align-center ga-3">
                <div
                  class="fx-episode-thumb flex-shrink-0 rounded-lg overflow-hidden d-flex align-center justify-center"
                >
                  <v-img v-if="episode.still_url" :src="episode.still_url" :alt="episode.title" cover />
                  <v-icon v-else :icon="mdiFilmstrip" size="22" class="text-medium-emphasis" />
                </div>
                <div class="fx-episode-copy min-w-0 flex-grow-1">
                  <div class="fx-episode-meta d-flex flex-wrap align-center ga-2">
                    <v-chip size="x-small" color="primary" variant="tonal">{{
                      t('title.episode', { episode: episode.episode })
                    }}</v-chip>
                    <span v-if="episode.air_date" class="text-caption text-medium-emphasis">
                      <v-icon :icon="mdiCalendar" size="13" class="mr-1" />{{
                        formatDate(episode.air_date, prefs.locale)
                      }}
                    </span>
                    <span v-if="episode.runtime" class="text-caption text-medium-emphasis">
                      {{ t('title.runtime', { minutes: String(episode.runtime) }) }}
                    </span>
                  </div>
                  <div class="fx-episode-title font-weight-bold text-truncate mt-1">{{ episode.title }}</div>
                  <div
                    v-if="episode.overview"
                    class="fx-episode-overview text-caption text-medium-emphasis text-truncate mt-1"
                  >
                    {{ plainText(episode.overview) }}
                  </div>
                </div>
                <v-btn
                  class="fx-episode-play"
                  color="primary"
                  variant="tonal"
                  rounded="pill"
                  size="small"
                  :icon="mdiPlay"
                  :aria-label="t('title.watchNow')"
                  @click.stop="watchEpisode(episode)"
                />
              </div>
            </v-card>
          </div>
        </section>

        <section v-if="trailerSources.length" data-aos="animate__fadeInUp" data-aos-delay="100">
          <h2 class="text-h6 text-sm-h5 mb-3">{{ t('title.trailers') }}</h2>
          <div class="d-flex flex-wrap ga-2">
            <v-btn
              v-for="(source, idx) in trailerSources"
              :key="`${source.provider_id}-${idx}`"
              variant="tonal"
              rounded="pill"
              :prepend-icon="mdiPlay"
              @click="openTrailer(source)"
            >
              {{ t('title.watchTrailer') }} · {{ providerDisplayName(source.provider_id) }}
            </v-btn>
          </div>
        </section>
      </div>
    </template>

    <TrailerDialog
      v-model="trailerDialog"
      :source="activeTrailer"
      :title-ref="titleRef"
      :type="type"
      :title="detail?.title"
    />
  </div>
</template>

<style scoped>
.fx-title-hero {
  isolation: isolate;
  min-height: clamp(480px, 68vh, 700px);
  display: flex;
  align-items: flex-start;
}
/* Movies have no content below the hero: fit the viewport without an extra scrollbar. */
.fx-title-page--movie .fx-title-hero {
  min-height: clamp(480px, calc(100svh - 136px), 820px);
}
.fx-title-hero-art {
  position: absolute;
  inset: 0;
  z-index: -2;
  background-size: cover;
  background-position: center 20%;
  background-repeat: no-repeat;
  transform: scale(1.02);
}
.fx-title-hero-scrim {
  position: absolute;
  inset: 0;
  z-index: -1;
  pointer-events: none;
  background:
    linear-gradient(to bottom, rgba(var(--v-theme-base), 0.55) 0%, transparent 20%),
    linear-gradient(
      to top,
      rgb(var(--v-theme-base)) 0%,
      rgba(var(--v-theme-base), 0.84) 17%,
      rgba(var(--v-theme-base), 0.28) 50%,
      transparent 78%
    ),
    linear-gradient(
      to right,
      rgba(var(--v-theme-base), 0.94) 0%,
      rgba(var(--v-theme-base), 0.7) 34%,
      rgba(var(--v-theme-base), 0.16) 64%,
      transparent 82%
    );
}
.fx-title-hero-content {
  padding-top: clamp(88px, 12vh, 128px);
  padding-bottom: clamp(32px, 6vh, 64px);
}
.fx-title-hero-copy {
  max-width: 680px;
  width: 100%;
}
.fx-hero-cta {
  width: 100%;
}
.fx-hero-kicker {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.12em;
  text-transform: uppercase;
  color: rgb(var(--v-theme-subtext1));
}
html[lang='km'] .fx-hero-kicker {
  letter-spacing: 0;
  text-transform: none;
}
.fx-meta-badge {
  font-size: 10px;
  font-weight: 700;
  padding: 2px 8px;
  border-radius: 4px;
  border: 1px solid rgba(var(--v-theme-text), 0.35);
  color: rgb(var(--v-theme-text));
}
.fx-detail-title {
  font-size: clamp(2.1rem, 5.2vw, 4.2rem);
  line-height: 1.03;
  letter-spacing: -0.035em;
  font-weight: 700;
  margin: 0 0 12px;
  color: rgb(var(--v-theme-text));
  text-shadow: 0 4px 32px rgba(var(--v-theme-crust), 0.55);
}
html[lang='km'] .fx-detail-title {
  line-height: 1.45;
  letter-spacing: 0;
}
.fx-meta-line {
  font-size: 0.95rem;
  font-weight: 500;
  color: rgb(var(--v-theme-subtext1));
  margin-bottom: 14px;
}
.fx-detail-overview {
  max-width: 56ch;
  margin: 0 0 12px;
  font-size: 0.95rem;
  line-height: 1.65;
  color: rgba(var(--v-theme-text), 0.9);
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
html[lang='km'] .fx-detail-overview {
  line-height: 1.8;
}
.fx-credit-line {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  font-size: 0.82rem;
  color: rgb(var(--v-theme-subtext0));
  margin-top: 2px;
}
.fx-credit-label {
  color: rgba(var(--v-theme-text), 0.72);
  font-weight: 600;
}
.fx-detail-icon-row {
  flex-wrap: wrap;
}
.fx-hero-quiet-text {
  color: rgba(var(--v-theme-text), 0.8);
}
.fx-episode-row {
  cursor: pointer;
  border: 1px solid rgba(var(--v-theme-overlay0), 0.2);
  background: rgba(var(--v-theme-surface), 0.62);
  border-radius: 16px;
  transition:
    border-color 0.2s ease,
    background-color 0.2s ease;
}
.fx-season-select {
  flex: 0 0 172px;
  width: 172px;
  max-width: 100%;
}
.fx-season-select :deep(.v-field__input) {
  font-size: 0.875rem;
}
.fx-episode-selected {
  border-color: rgba(var(--v-theme-primary), 0.7);
  background: rgba(var(--v-theme-primary), 0.08);
}
.fx-episode-thumb {
  width: 160px;
  aspect-ratio: 16 / 9;
  background: rgb(var(--v-theme-surface0));
}
@media (max-width: 599px) {
  .fx-title-hero {
    min-height: 0;
  }
  .fx-title-page--movie .fx-title-hero {
    min-height: clamp(460px, calc(100svh - 168px), 760px);
  }
  .fx-title-hero-art {
    background-position: center 22%;
  }
  .fx-title-hero-scrim {
    background:
      linear-gradient(
        to top,
        rgb(var(--v-theme-base)) 0%,
        rgba(var(--v-theme-base), 0.9) 28%,
        rgba(var(--v-theme-base), 0.35) 60%,
        rgba(var(--v-theme-base), 0.15) 80%
      ),
      linear-gradient(
        to right,
        rgba(var(--v-theme-base), 0.82) 0%,
        rgba(var(--v-theme-base), 0.25) 70%,
        transparent 100%
      );
  }
  .fx-title-hero-content {
    padding-top: 34px;
    padding-bottom: 26px;
  }
  .fx-detail-title {
    font-size: clamp(1.85rem, 9vw, 2.4rem);
    margin-bottom: 8px;
  }
  .fx-detail-overview {
    font-size: 0.88rem;
    line-height: 1.55;
  }
  .fx-meta-line {
    font-size: 0.84rem;
    line-height: 1.45;
    margin-bottom: 10px;
  }
  .fx-detail-icon-row {
    margin-top: 8px !important;
    margin-bottom: 8px !important;
  }
  .fx-episode-row {
    padding: 8px !important;
  }
  .fx-episode-row-inner {
    gap: 10px !important;
  }
  .fx-episode-thumb {
    width: 84px;
    border-radius: 8px;
  }
  .fx-episode-copy {
    flex: 1 1 0;
  }
  .fx-episode-meta {
    gap: 4px 6px !important;
  }
  .fx-episode-meta .text-caption {
    font-size: 11px;
  }
  .fx-episode-title {
    font-size: 0.9rem;
    line-height: 1.3;
    white-space: normal;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .fx-episode-overview {
    font-size: 0.75rem;
    line-height: 1.45;
    white-space: normal;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .fx-episode-play.v-btn {
    width: 34px !important;
    height: 34px !important;
  }
  .fx-season-select {
    flex: 0 0 140px;
    width: 140px;
  }
}
@media (max-width: 359px) {
  .fx-episode-play.v-btn {
    display: none;
  }
  .fx-episode-thumb {
    width: 80px;
  }
}
</style>

<style>
.fx-season-menu .v-list-item-title {
  font-size: 0.875rem;
}
.fx-season-menu .v-list-item-subtitle {
  font-size: 0.75rem;
}
</style>
