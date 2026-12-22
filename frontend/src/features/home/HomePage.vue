<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { mdiChevronLeft, mdiChevronRight, mdiFilmstrip, mdiOpenInNew, mdiPlay, mdiReplay } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { formatClock, formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { refreshAos } from '@/plugins/aos'
import StatePanel from '@/components/common/StatePanel.vue'
import RailSection from '@/components/common/RailSection.vue'
import TitleCardSkeleton from '@/components/common/TitleCardSkeleton.vue'
import type { ProgressView, TitleCard } from '@/lib/types'
import { plainText } from '@/lib/text'
import { hasProgressSlot, progressQuery } from '@/lib/endpoints'

interface TrendingResponse {
  items: TitleCard[]
  fetched_at?: string
  stale?: boolean
  attribution?: { source?: string; label_code?: string }
}

const { t } = useTypedI18n()
const router = useRouter()
const prefs = usePreferencesStore()

const loading = ref(true)
const error = ref('')
const trendingMovies = ref<TitleCard[]>([])
const trendingTv = ref<TitleCard[]>([])
const trendingAnime = ref<TitleCard[]>([])
const continueWatching = ref<ProgressView[]>([])
const recommendations = ref<TitleCard[]>([])
const stale = ref(false)
const heroIndex = ref(0)
const heroDirection = ref<'next' | 'prev'>('next')
let heroTimer: ReturnType<typeof setInterval> | null = null

const heroItems = computed<TitleCard[]>(() => {
  const all = [...trendingMovies.value.slice(0, 5), ...trendingTv.value.slice(0, 4), ...trendingAnime.value.slice(0, 4)]
  const seen = new Set<string>()
  return all.filter((item) => {
    const key = `${item.type}-${item.simkl_id}`
    if (seen.has(key)) return false
    seen.add(key)
    return true
  })
})
const hero = computed<TitleCard | null>(
  () => heroItems.value[heroIndex.value % Math.max(heroItems.value.length, 1)] ?? null,
)
const heroBackdrop = computed(() => hero.value?.fanart_url || hero.value?.poster_url || '')
const heroProgress = computed<ProgressView | null>(() => {
  if (!hero.value) return null
  return continueWatching.value.find((p) => p.title_ref === hero.value?.title_ref) ?? null
})
const heroHasResume = computed(() => {
  const p = heroProgress.value
  return Boolean(p && (p.position_seconds ?? 0) > 0 && !p.watched)
})
const heroProgressPct = computed(() => {
  const p = heroProgress.value
  if (!p || !p.duration_seconds || p.duration_seconds <= 0 || p.position_seconds === null) return 0
  return Math.max(0, Math.min(100, (p.position_seconds / p.duration_seconds) * 100))
})
const heroPrimaryLabel = computed(() => {
  if (!heroHasResume.value || !heroProgress.value) return t('home.heroPlay')
  if (hasProgressSlot(heroProgress.value.season, heroProgress.value.episode)) {
    return t('title.resumeEpisode', { season: heroProgress.value.season, episode: heroProgress.value.episode })
  }
  return t('title.resumeMovie')
})
const heroMetaLine = computed(() => {
  const h = hero.value
  if (!h) return ''
  const parts: string[] = []
  if (h.year) parts.push(String(h.year))
  if (h.genres?.length) parts.push(h.genres.slice(0, 3).join(', '))
  if (h.rating !== null && h.rating !== undefined) parts.push(formatNumber(h.rating, prefs.locale))
  return parts.join(' · ')
})
const heroBackdropStyle = computed(() =>
  heroBackdrop.value ? { backgroundImage: `url("${heroBackdrop.value}")` } : undefined,
)
const heroArtStyle = computed(() =>
  heroBackdrop.value ? { backgroundImage: `url("${heroBackdrop.value}")` } : undefined,
)
const anyData = computed(
  () => heroItems.value.length > 0 || continueWatching.value.length > 0 || recommendations.value.length > 0,
)

function continueArt(item: ProgressView): string {
  return item.title?.fanart_url || item.title?.poster_url || ''
}

function progressPercent(item: ProgressView): number {
  if (!item.duration_seconds || item.duration_seconds <= 0 || item.position_seconds === null) return 0
  return Math.max(0, Math.min(100, (item.position_seconds / item.duration_seconds) * 100))
}

function continueLabel(item: ProgressView): string {
  if (hasProgressSlot(item.season, item.episode))
    return t('watch.seasonEpisode', { season: item.season, episode: item.episode })
  return t('watch.movieLabel')
}

function goWatchProgress(item: ProgressView): void {
  void router.push({
    name: 'watch',
    params: { type: item.type, simklId: String(item.title?.simkl_id ?? item.title_ref.replace('simkl:', '')) },
    query: progressQuery(item.season, item.episode),
  })
}

function goHeroTitle(): void {
  if (!hero.value) return
  void router.push({ name: 'title', params: { type: hero.value.type, simklId: String(hero.value.simkl_id) } })
}

function heroPrimaryAction(): void {
  if (heroHasResume.value && heroProgress.value) goWatchProgress(heroProgress.value)
  else goHeroTitle()
}

function heroPlayFromBeginning(): void {
  const p = heroProgress.value
  if (!p) return goHeroTitle()
  void router.push({
    name: 'watch',
    params: { type: p.type, simklId: String(p.title?.simkl_id ?? p.title_ref.replace('simkl:', '')) },
    query: { ...progressQuery(p.season, p.episode), restart: '1' },
  })
}

function nextHero(delta = 1): void {
  if (!heroItems.value.length) return
  heroDirection.value = delta > 0 ? 'next' : 'prev'
  heroIndex.value = (heroIndex.value + delta + heroItems.value.length) % heroItems.value.length
}

function startHeroTimer(): void {
  if (typeof window === 'undefined') return
  if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return
  if (heroItems.value.length < 2) return
  heroTimer = setInterval(() => nextHero(1), 9000)
}

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  const settled = await Promise.allSettled([
    api.get<TrendingResponse>('/trending', { type: 'movie', window: 'today' }),
    api.get<TrendingResponse>('/trending', { type: 'tv', window: 'today' }),
    api.get<TrendingResponse>('/trending', { type: 'anime', window: 'today' }),
    api.get<{ items: ProgressView[] }>('/progress', { view: 'continue', limit: 12, page: 1 }),
    api.get<{ items: TitleCard[] }>('/recommendations', { limit: 14 }),
  ])
  const [movies, tv, anime, progress, recs] = settled
  if (movies.status === 'fulfilled') trendingMovies.value = movies.value.items ?? []
  if (tv.status === 'fulfilled') trendingTv.value = tv.value.items ?? []
  if (anime.status === 'fulfilled') trendingAnime.value = anime.value.items ?? []
  if (progress.status === 'fulfilled') continueWatching.value = progress.value.items ?? []
  if (recs.status === 'fulfilled') recommendations.value = recs.value.items ?? []
  stale.value = [movies, tv, anime].some((r) => r.status === 'fulfilled' && Boolean(r.value.stale))
  if (!anyData.value) {
    const failure = settled.find((r) => r.status === 'rejected')
    if (failure && failure.status === 'rejected') error.value = t('common.error')
  }
  loading.value = false
  startHeroTimer()
  await nextTick()
  refreshAos(true)
}

onMounted(() => void load())
onBeforeUnmount(() => {
  if (heroTimer) clearInterval(heroTimer)
})
</script>

<template>
  <div class="fx-home">
    <div v-if="loading" class="fx-wrap py-6 d-flex flex-column ga-8">
      <div class="fx-hero-skeleton" aria-hidden="true">
        <div class="fx-hero-skeleton-art fx-skeleton" />
        <div class="fx-hero-skeleton-scrim" />
        <div class="fx-hero-skeleton-copy">
          <div class="fx-hero-skel-bar" style="width: 84px; height: 24px; border-radius: 999px" />
          <div class="fx-hero-skel-bar" style="width: min(440px, 75%); height: 52px; border-radius: 14px" />
          <div class="fx-hero-skel-bar" style="width: min(520px, 88%); height: 16px" />
          <div class="fx-hero-skel-bar" style="width: min(420px, 70%); height: 16px" />
          <div class="fx-hero-skel-bar" style="width: 200px; height: 52px; border-radius: 999px; margin-top: 10px" />
        </div>
      </div>
      <div class="d-flex flex-column ga-3">
        <div class="fx-skeleton fx-skeleton-heading" />
        <div class="fx-rail fx-skeleton-rail">
          <TitleCardSkeleton v-for="i in 5" :key="i" class="fx-skeleton-rail-card flex-shrink-0" />
        </div>
      </div>
    </div>

    <template v-else>
      <StatePanel v-if="error && !anyData" kind="error" :body="error" show-retry class="fx-wrap my-8" @retry="load" />

      <template v-else>
        <section v-if="hero" class="fx-hero" :aria-label="t('home.featured')">
          <div class="fx-hero-backdrop" :style="heroBackdropStyle" />
          <div v-if="heroBackdrop" class="fx-hero-art" :style="heroArtStyle" />
          <div class="fx-hero-scrim" />
          <div class="fx-wrap fx-hero-content d-flex flex-column justify-end">
            <Transition :name="heroDirection === 'next' ? 'hero-next' : 'hero-prev'" mode="out-in">
              <div :key="`${hero.type}-${hero.simkl_id}`" class="fx-hero-copy d-flex flex-column align-start ga-4">
                <div class="d-flex flex-wrap align-center ga-2">
                  <span class="fx-glass-chip fx-hero-chip">{{ t(`type.${hero.type}`) }}</span>
                </div>
                <h1 class="fx-hero-title text-h4 text-sm-h2 text-md-h1">{{ hero.title }}</h1>
                <p v-if="hero.overview" class="fx-hero-overview text-body-2 text-sm-body-1 text-medium-emphasis">
                  {{ plainText(hero.overview) }}
                </p>
                <div v-if="heroMetaLine" class="fx-hero-meta-line">{{ heroMetaLine }}</div>
                <div class="d-flex flex-column align-start ga-2 pt-1 fx-hero-cta-wrap">
                  <v-btn
                    class="fx-pill-cta fx-cta-responsive"
                    variant="flat"
                    rounded="pill"
                    size="large"
                    @click="heroPrimaryAction"
                  >
                    <template #default>
                      <v-icon :icon="mdiPlay" size="22" />
                      <span>{{ heroPrimaryLabel }}</span>
                      <span v-if="heroHasResume" class="fx-cta-progress" aria-hidden="true">
                        <span class="fx-cta-fill" :style="{ width: `${heroProgressPct}%` }" />
                      </span>
                    </template>
                  </v-btn>
                  <div class="d-flex flex-wrap align-center ga-2">
                    <v-btn
                      v-if="heroHasResume"
                      variant="text"
                      rounded="pill"
                      class="fx-hero-quiet-btn"
                      :prepend-icon="mdiReplay"
                      @click="heroPlayFromBeginning"
                    >
                      {{ t('title.playFromBeginning') }}
                    </v-btn>
                    <v-btn
                      v-else-if="hero.simkl_url"
                      :href="hero.simkl_url"
                      target="_blank"
                      rel="noopener noreferrer"
                      variant="text"
                      rounded="pill"
                      class="fx-hero-quiet-btn"
                      :prepend-icon="mdiOpenInNew"
                    >
                      {{ t('common.viewOnSimkl') }}
                    </v-btn>
                    <v-btn
                      v-if="heroHasResume && hero.simkl_url"
                      :href="hero.simkl_url"
                      target="_blank"
                      rel="noopener noreferrer"
                      variant="text"
                      rounded="pill"
                      class="fx-hero-quiet-btn"
                      :prepend-icon="mdiOpenInNew"
                    >
                      {{ t('common.viewOnSimkl') }}
                    </v-btn>
                  </div>
                </div>
              </div>
            </Transition>
            <div class="fx-hero-nav d-flex align-center justify-end ga-3 pt-6 pb-7">
              <div v-if="heroItems.length > 1" class="d-flex align-center ga-2">
                <v-btn
                  variant="text"
                  size="small"
                  class="fx-hero-arrow"
                  :icon="mdiChevronLeft"
                  :aria-label="t('home.heroPrev')"
                  @click="nextHero(-1)"
                />
                <div class="fx-hero-dots d-flex align-center ga-1">
                  <v-btn
                    v-for="(item, index) in heroItems"
                    :key="`${item.type}-${item.simkl_id}`"
                    variant="text"
                    size="x-small"
                    class="fx-hero-dot-btn"
                    :aria-label="t('home.heroNext')"
                    @click="heroIndex = index"
                  >
                    <span class="fx-hero-dot" :class="{ 'is-active': index === heroIndex }" />
                  </v-btn>
                </div>
                <v-btn
                  variant="text"
                  size="small"
                  class="fx-hero-arrow"
                  :icon="mdiChevronRight"
                  :aria-label="t('home.heroNext')"
                  @click="nextHero(1)"
                />
              </div>
            </div>
          </div>
        </section>

        <div class="fx-wrap d-flex flex-column ga-8 mt-6">
          <v-alert v-if="stale" type="info" variant="tonal" density="compact">{{ t('common.staleData') }}</v-alert>

          <section v-if="continueWatching.length" data-aos="animate__fadeInUp" data-aos-delay="0">
            <div class="d-flex align-center justify-space-between mb-3">
              <h2 class="text-h6 text-sm-h5 font-weight-bold">{{ t('home.continueWatching') }}</h2>
              <v-btn variant="text" size="small" to="/dashboard">{{ t('common.seeAll') }}</v-btn>
            </div>
            <div class="fx-rail">
              <v-card
                v-for="item in continueWatching"
                :key="item.id"
                class="fx-continue-card overflow-hidden"
                elevation="0"
                v-ripple
                tabindex="0"
                role="button"
                @click="goWatchProgress(item)"
                @keydown.enter="goWatchProgress(item)"
                @keydown.space.prevent="goWatchProgress(item)"
              >
                <div class="fx-continue-art position-relative">
                  <v-img
                    v-if="continueArt(item)"
                    :src="continueArt(item)"
                    :alt="item.title?.title ?? ''"
                    class="fx-continue-img"
                    cover
                  />
                  <div v-else class="fx-continue-fallback d-flex align-center justify-center">
                    <v-icon :icon="mdiFilmstrip" size="36" />
                  </div>
                  <div class="fx-continue-scrim position-absolute" />
                  <v-chip size="x-small" class="fx-continue-chip position-absolute">{{ continueLabel(item) }}</v-chip>
                  <div class="fx-continue-play position-absolute d-flex align-center justify-center">
                    <div class="fx-continue-play-disc d-flex align-center justify-center">
                      <v-icon :icon="mdiPlay" size="24" />
                    </div>
                  </div>
                  <div class="fx-continue-info position-absolute">
                    <div class="fx-continue-title">{{ item.title?.title ?? item.title_ref }}</div>
                    <div class="fx-continue-sub">
                      <template v-if="item.position_seconds !== null">
                        {{ formatClock(item.position_seconds) }} ·
                      </template>
                      {{ t('home.continueWatching') }}
                    </div>
                  </div>
                  <div class="fx-progress-track position-absolute fx-continue-progress">
                    <div class="fx-progress-fill" :style="{ width: `${progressPercent(item)}%` }" />
                  </div>
                </div>
              </v-card>
            </div>
          </section>
          <section
            v-else
            data-aos="animate__fadeInUp"
            data-aos-delay="0"
            class="fx-empty-continue fx-glass rounded-xl pa-5 text-center text-body-2 text-medium-emphasis"
          >
            {{ t('home.emptyContinue') }}
          </section>

          <RailSection
            v-if="trendingMovies.length"
            :title="t('home.trendingMovies')"
            :items="trendingMovies"
            aos-animation="animate__fadeInLeft"
          />
          <RailSection
            v-if="trendingTv.length"
            :title="t('home.trendingTv')"
            :items="trendingTv"
            aos-animation="animate__fadeInLeft"
          />
          <RailSection
            v-if="trendingAnime.length"
            :title="t('home.trendingAnime')"
            :items="trendingAnime"
            aos-animation="animate__fadeInLeft"
          />
          <RailSection
            v-if="recommendations.length"
            :title="t('home.recommendations')"
            :items="recommendations"
            aos-animation="animate__fadeInLeft"
          />
          <v-sheet
            v-else-if="!recommendations.length && heroItems.length"
            color="transparent"
            class="text-center text-body-2 text-medium-emphasis py-4"
          >
            {{ t('home.emptyRecommendations') }}
          </v-sheet>
        </div>
      </template>
    </template>
  </div>
</template>

<style scoped>
.fx-hero {
  min-height: min(72vh, 620px);
  display: flex;
}
.fx-hero-content {
  position: relative;
  z-index: 1;
  padding-top: 32px;
  justify-content: flex-end;
}
.fx-hero-copy {
  max-width: 680px;
}
.fx-hero-chip {
  display: inline-flex;
  align-items: center;
  padding: 5px 12px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}
html[lang='km'] .fx-hero-chip {
  letter-spacing: 0;
  text-transform: none;
}
.fx-hero-rating {
  font-size: 13px;
  font-weight: 700;
  color: rgb(var(--v-theme-text));
}
.fx-hero-overview {
  max-width: 58ch;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.fx-hero-cta-wrap {
  width: 100%;
}
.fx-hero-meta-line {
  font-size: 0.92rem;
  font-weight: 500;
  color: rgb(var(--v-theme-subtext1));
}
.fx-hero-dot-btn {
  min-width: 0;
  padding: 0 2px;
}
@media (max-width: 599px) {
  .fx-hero {
    min-height: clamp(480px, 74svh, 600px);
  }
  .fx-hero-content {
    padding-top: 20px;
  }
  .fx-hero-nav {
    padding-top: 14px !important;
    padding-bottom: 18px !important;
  }
  .fx-hero-dots {
    gap: 0 !important;
  }
  .fx-hero-dot-btn.v-btn {
    width: 14px !important;
    min-width: 14px !important;
    height: 28px;
    padding: 0 !important;
  }
  .fx-hero-dot {
    width: 8px;
  }
  .fx-hero-dot.is-active {
    width: 16px;
  }
  .fx-hero-arrow.v-btn {
    width: 30px !important;
    height: 30px !important;
  }
  .fx-hero-title {
    font-size: clamp(1.75rem, 9vw, 2.25rem) !important;
    line-height: 1.12;
  }
  .fx-hero-overview {
    font-size: 0.88rem;
    line-height: 1.5;
  }
  .fx-hero-meta-line {
    font-size: 0.82rem;
    line-height: 1.45;
  }
  .fx-continue-card {
    width: min(340px, 82vw);
  }
  .fx-hero-skeleton {
    min-height: 340px;
  }
  .fx-hero-skeleton-copy {
    padding: 20px;
  }
}
.fx-hero-dot {
  display: block;
  width: 18px;
  height: 4px;
  border-radius: 999px;
  background: rgba(var(--v-theme-text), 0.25);
  transition:
    width 0.2s ease,
    background-color 0.2s ease;
}
.fx-hero-dot.is-active {
  width: 34px;
  background: rgb(var(--v-theme-primary));
}
.fx-hero-skeleton {
  position: relative;
  display: flex;
  align-items: flex-end;
  min-height: clamp(340px, 44vw, 480px);
  overflow: hidden;
  border-radius: 20px;
  border: 1px solid rgba(var(--v-theme-overlay0), 0.24);
  background: rgb(var(--v-theme-surface));
}
.fx-hero-skeleton-art {
  position: absolute;
  inset: 0;
  opacity: 0.55;
}
.fx-hero-skeleton-scrim {
  position: absolute;
  inset: 0;
  background: linear-gradient(
    to right,
    rgba(var(--v-theme-base), 0.92) 0%,
    rgba(var(--v-theme-base), 0.45) 55%,
    rgba(var(--v-theme-base), 0.05) 100%
  );
}
.fx-hero-skeleton-copy {
  position: relative;
  z-index: 1;
  display: flex;
  flex-direction: column;
  gap: 14px;
  width: 100%;
  max-width: 680px;
  padding: 32px;
}
.fx-hero-skel-bar {
  border-radius: 8px;
  background: linear-gradient(
    90deg,
    rgba(var(--v-theme-text), 0.07) 25%,
    rgba(var(--v-theme-text), 0.15) 37%,
    rgba(var(--v-theme-text), 0.07) 63%
  );
  background-size: 400% 100%;
  animation: fx-shimmer 1.4s ease infinite;
}
.fx-skeleton-heading {
  width: 190px;
  height: 24px;
  border-radius: 8px;
}
.fx-skeleton-rail {
  --fx-rail-card-width: 216px;
}
.fx-skeleton-rail-card {
  width: var(--fx-rail-card-width);
}
@media (max-width: 599px) {
  .fx-skeleton-rail {
    --fx-rail-card-width: 168px;
  }
}
.fx-continue-card {
  width: 340px;
  cursor: pointer;
  border-radius: 16px;
  background: rgb(var(--v-theme-surface));
  border: 1px solid rgba(var(--v-theme-overlay0), 0.28);
  transition:
    transform 0.25s ease,
    border-color 0.25s ease,
    box-shadow 0.3s ease;
}
.fx-continue-card:hover,
.fx-continue-card:focus-visible {
  transform: translateY(-3px);
  border-color: rgba(var(--v-theme-primary), 0.55);
  box-shadow: 0 18px 40px -20px rgba(var(--v-theme-crust), 0.95);
}
.fx-continue-art {
  aspect-ratio: 16 / 9;
  width: 100%;
  overflow: hidden;
  background: rgb(var(--v-theme-surface0));
}
.fx-continue-img {
  display: block;
  width: 100%;
  height: 100%;
  transition: transform 0.45s cubic-bezier(0.25, 1, 0.5, 1);
}
.fx-continue-card:hover .fx-continue-img,
.fx-continue-card:focus-visible .fx-continue-img {
  transform: scale(1.04);
}
.fx-continue-fallback {
  width: 100%;
  height: 100%;
  background: linear-gradient(160deg, rgba(var(--v-theme-surface1), 0.9), rgba(var(--v-theme-mantle), 0.95));
}
.fx-continue-scrim {
  inset: 0;
  background: linear-gradient(
    to top,
    rgba(var(--v-theme-crust), 0.92) 0%,
    rgba(var(--v-theme-crust), 0.4) 45%,
    rgba(var(--v-theme-crust), 0.05) 75%
  );
  pointer-events: none;
}
.fx-continue-chip {
  left: 12px;
  top: 12px;
  z-index: 3;
  background: rgba(var(--v-theme-crust), 0.78);
  color: rgb(var(--v-theme-text));
  backdrop-filter: blur(8px);
}
.fx-continue-play {
  inset: 0;
  z-index: 2;
  pointer-events: none;
}
.fx-continue-play-disc {
  width: 52px;
  height: 52px;
  border-radius: 999px;
  background: rgb(var(--v-theme-text));
  color: rgb(var(--v-theme-base));
  box-shadow: 0 12px 28px rgba(var(--v-theme-crust), 0.55);
  transition: transform 0.2s ease;
}
.fx-continue-card:hover .fx-continue-play-disc,
.fx-continue-card:focus-visible .fx-continue-play-disc {
  transform: scale(1.06);
}
.fx-continue-info {
  left: 14px;
  right: 14px;
  bottom: 16px;
  z-index: 3;
  pointer-events: none;
}
.fx-continue-title {
  font-size: 16px;
  font-weight: 700;
  line-height: 1.3;
  color: rgb(var(--v-theme-text));
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fx-continue-sub {
  margin-top: 2px;
  font-size: 12.5px;
  color: rgba(var(--v-theme-text), 0.72);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fx-continue-progress {
  left: 0;
  right: 0;
  bottom: 0;
  height: 4px;
  border-radius: 0;
  background: rgba(var(--v-theme-text), 0.18);
  z-index: 4;
}
.fx-continue-progress .fx-progress-fill {
  border-radius: 0;
}
.fx-empty-continue {
  border-radius: var(--fx-radius-panel);
}
.hero-next-enter-active,
.hero-next-leave-active,
.hero-prev-enter-active,
.hero-prev-leave-active {
  transition:
    opacity 0.3s ease,
    transform 0.3s ease;
}
.hero-next-enter-from {
  opacity: 0;
  transform: translateX(16px);
}
.hero-next-leave-to {
  opacity: 0;
  transform: translateX(-16px);
}
.hero-prev-enter-from {
  opacity: 0;
  transform: translateX(-16px);
}
.hero-prev-leave-to {
  opacity: 0;
  transform: translateX(16px);
}
</style>
