import { For, Show, createMemo, createSignal, onCleanup, onMount } from 'solid-js'
import { useNavigate } from '@solidjs/router'
import { mdiChevronLeft, mdiChevronRight, mdiFilmstrip, mdiOpenInNew, mdiPlay, mdiReplay } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { formatClock, formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { refreshAos } from '@/plugins/aos'
import StatePanel from '@/components/common/StatePanel'
import RailSection from '@/components/common/RailSection'
import TitleCardSkeleton from '@/components/common/TitleCardSkeleton'
import { Alert, Button, Card, Chip, Icon, Img } from '@/components/ui'
import type { ProgressView, TitleCard } from '@/lib/types'
import { plainText } from '@/lib/text'
import { hasProgressSlot, progressQuery } from '@/lib/endpoints'
import './HomePage.css'

interface TrendingResponse {
  items: TitleCard[]
  fetched_at?: string
  stale?: boolean
  attribution?: { source?: string; label_code?: string }
}

export default function HomePage() {
  const { t } = useTypedI18n()
  const navigate = useNavigate()
  const prefs = usePreferencesStore()

  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [trendingMovies, setTrendingMovies] = createSignal<TitleCard[]>([])
  const [trendingTv, setTrendingTv] = createSignal<TitleCard[]>([])
  const [trendingAnime, setTrendingAnime] = createSignal<TitleCard[]>([])
  const [continueWatching, setContinueWatching] = createSignal<ProgressView[]>([])
  const [recommendations, setRecommendations] = createSignal<TitleCard[]>([])
  const [stale, setStale] = createSignal(false)
  const [heroIndex, setHeroIndex] = createSignal(0)
  const [heroDirection, setHeroDirection] = createSignal<'next' | 'prev'>('next')
  let heroTimer: ReturnType<typeof setInterval> | null = null

  const heroItems = createMemo<TitleCard[]>(() => {
    const all = [...trendingMovies().slice(0, 5), ...trendingTv().slice(0, 4), ...trendingAnime().slice(0, 4)]
    const seen = new Set<string>()
    return all.filter((item) => {
      const key = `${item.type}-${item.simkl_id}`
      if (seen.has(key)) return false
      seen.add(key)
      return true
    })
  })
  const hero = createMemo<TitleCard | null>(() => heroItems()[heroIndex() % Math.max(heroItems().length, 1)] ?? null)
  const heroBackdrop = createMemo(() => hero()?.fanart_url || hero()?.poster_url || '')
  const heroProgress = createMemo<ProgressView | null>(() => {
    const current = hero()
    if (!current) return null
    return continueWatching().find((p) => p.title_ref === current.title_ref) ?? null
  })
  const heroHasResume = createMemo(() => {
    const p = heroProgress()
    return Boolean(p && (p.position_seconds ?? 0) > 0 && !p.watched)
  })
  const heroProgressPct = createMemo(() => {
    const p = heroProgress()
    if (!p || !p.duration_seconds || p.duration_seconds <= 0 || p.position_seconds === null) return 0
    return Math.max(0, Math.min(100, (p.position_seconds / p.duration_seconds) * 100))
  })
  const heroPrimaryLabel = createMemo(() => {
    const p = heroProgress()
    if (!heroHasResume() || !p) return t('home.heroPlay')
    if (hasProgressSlot(p.season, p.episode)) {
      return t('title.resumeEpisode', { season: p.season, episode: p.episode })
    }
    return t('title.resumeMovie')
  })
  const heroMetaLine = createMemo(() => {
    const h = hero()
    if (!h) return ''
    const parts: string[] = []
    if (h.year) parts.push(String(h.year))
    if (h.genres?.length) parts.push(h.genres.slice(0, 3).join(', '))
    if (h.rating !== null && h.rating !== undefined) parts.push(formatNumber(h.rating, prefs.locale))
    return parts.join(' · ')
  })
  const heroBackdropStyle = createMemo(() =>
    heroBackdrop() ? { 'background-image': `url("${heroBackdrop()}")` } : undefined,
  )
  const heroArtStyle = createMemo(() =>
    heroBackdrop() ? { 'background-image': `url("${heroBackdrop()}")` } : undefined,
  )
  const anyData = createMemo(
    () => heroItems().length > 0 || continueWatching().length > 0 || recommendations().length > 0,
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

  function progressSimklId(item: ProgressView): string {
    return String(item.title?.simkl_id ?? item.title_ref.replace('simkl:', ''))
  }

  function goWatchProgress(item: ProgressView): void {
    const query = progressQuery(item.season, item.episode)
    const qs = new URLSearchParams(query).toString()
    navigate(`/watch/${item.type}/${progressSimklId(item)}${qs ? `?${qs}` : ''}`)
  }

  function goHeroTitle(): void {
    const h = hero()
    if (!h) return
    navigate(`/title/${h.type}/${h.simkl_id}`)
  }

  function heroPrimaryAction(): void {
    const p = heroProgress()
    if (heroHasResume() && p) goWatchProgress(p)
    else goHeroTitle()
  }

  function heroPlayFromBeginning(): void {
    const p = heroProgress()
    if (!p) return goHeroTitle()
    const query = { ...progressQuery(p.season, p.episode), restart: '1' }
    const qs = new URLSearchParams(query).toString()
    navigate(`/watch/${p.type}/${progressSimklId(p)}?${qs}`)
  }

  function nextHero(delta = 1): void {
    if (!heroItems().length) return
    setHeroDirection(delta > 0 ? 'next' : 'prev')
    setHeroIndex((heroIndex() + delta + heroItems().length) % heroItems().length)
  }

  function startHeroTimer(): void {
    if (typeof window === 'undefined') return
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return
    if (heroItems().length < 2) return
    if (heroTimer) clearInterval(heroTimer)
    heroTimer = setInterval(() => nextHero(1), 9000)
  }

  async function load(): Promise<void> {
    setLoading(true)
    setError('')
    const settled = await Promise.allSettled([
      api.get<TrendingResponse>('/trending', { type: 'movie', window: 'today' }),
      api.get<TrendingResponse>('/trending', { type: 'tv', window: 'today' }),
      api.get<TrendingResponse>('/trending', { type: 'anime', window: 'today' }),
      api.get<{ items: ProgressView[] }>('/progress', { view: 'continue', limit: 12, page: 1 }),
      api.get<{ items: TitleCard[] }>('/recommendations', { limit: 14 }),
    ])
    const [movies, tv, anime, progress, recs] = settled
    if (movies.status === 'fulfilled') setTrendingMovies(movies.value.items ?? [])
    if (tv.status === 'fulfilled') setTrendingTv(tv.value.items ?? [])
    if (anime.status === 'fulfilled') setTrendingAnime(anime.value.items ?? [])
    if (progress.status === 'fulfilled') setContinueWatching(progress.value.items ?? [])
    if (recs.status === 'fulfilled') setRecommendations(recs.value.items ?? [])
    setStale([movies, tv, anime].some((r) => r.status === 'fulfilled' && Boolean(r.value.stale)))
    if (!anyData()) {
      const failure = settled.find((r) => r.status === 'rejected')
      if (failure && failure.status === 'rejected') setError(t('common.error'))
    }
    setLoading(false)
    startHeroTimer()
    await Promise.resolve()
    refreshAos(true)
  }

  onMount(() => void load())
  onCleanup(() => {
    if (heroTimer) clearInterval(heroTimer)
    heroTimer = null
  })

  return (
    <div class="fx-home">
      <Show
        when={!loading()}
        fallback={
          <div class="fx-wrap py-6 d-flex flex-column ga-8">
            <div class="fx-hero-skeleton" aria-hidden="true">
              <div class="fx-hero-skeleton-art fx-skeleton" />
              <div class="fx-hero-skeleton-scrim" />
              <div class="fx-hero-skeleton-copy">
                <div class="fx-hero-skel-bar fx-hero-skel-chip" />
                <div class="fx-hero-skel-bar fx-hero-skel-title" />
                <div class="fx-hero-skel-bar fx-hero-skel-line-1" />
                <div class="fx-hero-skel-bar fx-hero-skel-line-2" />
                <div class="fx-hero-skel-bar fx-hero-skel-cta" />
              </div>
            </div>
            <div class="d-flex flex-column ga-3">
              <div class="fx-skeleton fx-skeleton-heading" />
              <div class="fx-rail fx-skeleton-rail">
                <For each={[1, 2, 3, 4, 5]}>
                  {() => (
                    <div class="fx-skeleton-rail-card flex-shrink-0" aria-hidden="true">
                      <TitleCardSkeleton />
                    </div>
                  )}
                </For>
              </div>
            </div>
          </div>
        }
      >
        <Show
          when={error() && !anyData()}
          fallback={
            <>
              <Show when={hero()} keyed>
                {(item) => (
                  <section class="fx-hero" aria-label={t('home.featured')}>
                    <div class="fx-hero-backdrop" style={heroBackdropStyle()} />
                    <Show when={heroBackdrop()}>
                      <div class="fx-hero-art" style={heroArtStyle()} />
                    </Show>
                    <div class="fx-hero-scrim" />
                    <div class="fx-wrap fx-hero-content d-flex flex-column justify-end">
                      <div
                        class={`fx-hero-copy d-flex flex-column align-start ga-4 ${
                          heroDirection() === 'next' ? 'hero-next' : 'hero-prev'
                        }`}
                      >
                        <div class="d-flex flex-wrap align-center ga-2">
                          <span class="fx-glass-chip fx-hero-chip">{t(`type.${item.type}`)}</span>
                        </div>
                        <h1 class="fx-hero-title text-h4 text-sm-h2 text-md-h1">{item.title}</h1>
                        <Show when={item.overview}>
                          <p class="fx-hero-overview text-body-2 text-sm-body-1 text-medium-emphasis">
                            {plainText(item.overview)}
                          </p>
                        </Show>
                        <Show when={heroMetaLine()}>
                          <div class="fx-hero-meta-line">{heroMetaLine()}</div>
                        </Show>
                        <div class="d-flex flex-column align-start ga-2 pt-1 fx-hero-cta-wrap">
                          <Button
                            class="fx-pill-cta fx-cta-responsive"
                            variant="flat"
                            rounded="pill"
                            size="large"
                            onClick={heroPrimaryAction}
                          >
                            <Icon icon={mdiPlay} size={22} />
                            <span>{heroPrimaryLabel()}</span>
                            <Show when={heroHasResume()}>
                              <span class="fx-cta-progress" aria-hidden="true">
                                <span class="fx-cta-fill" style={{ width: `${heroProgressPct()}%` }} />
                              </span>
                            </Show>
                          </Button>
                          <div class="d-flex flex-wrap align-center ga-2">
                            <Show
                              when={heroHasResume()}
                              fallback={
                                <Show when={item.simkl_url}>
                                  <Button
                                    href={item.simkl_url!}
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    variant="text"
                                    rounded="pill"
                                    class="fx-hero-quiet-btn"
                                    prependIcon={mdiOpenInNew}
                                  >
                                    {t('common.viewOnSimkl')}
                                  </Button>
                                </Show>
                              }
                            >
                              <Button
                                variant="text"
                                rounded="pill"
                                class="fx-hero-quiet-btn"
                                prependIcon={mdiReplay}
                                onClick={heroPlayFromBeginning}
                              >
                                {t('title.playFromBeginning')}
                              </Button>
                              <Show when={item.simkl_url}>
                                <Button
                                  href={item.simkl_url!}
                                  target="_blank"
                                  rel="noopener noreferrer"
                                  variant="text"
                                  rounded="pill"
                                  class="fx-hero-quiet-btn"
                                  prependIcon={mdiOpenInNew}
                                >
                                  {t('common.viewOnSimkl')}
                                </Button>
                              </Show>
                            </Show>
                          </div>
                        </div>
                      </div>
                      <div class="fx-hero-nav d-flex align-center justify-end ga-3 pt-6 pb-7">
                        <Show when={heroItems().length > 1}>
                          <div class="d-flex align-center ga-2">
                            <Button
                              variant="text"
                              size="small"
                              class="fx-hero-arrow"
                              icon={mdiChevronLeft}
                              aria-label={t('home.heroPrev')}
                              onClick={() => nextHero(-1)}
                            />
                            <div class="fx-hero-dots d-flex align-center ga-1">
                              <For each={heroItems()}>
                                {(dot, index) => (
                                  <Button
                                    variant="text"
                                    size="x-small"
                                    class="fx-hero-dot-btn"
                                    aria-label={t('home.heroNext')}
                                    onClick={() => setHeroIndex(index())}
                                  >
                                    <span class="fx-hero-dot" classList={{ 'is-active': index() === heroIndex() }} />
                                  </Button>
                                )}
                              </For>
                            </div>
                            <Button
                              variant="text"
                              size="small"
                              class="fx-hero-arrow"
                              icon={mdiChevronRight}
                              aria-label={t('home.heroNext')}
                              onClick={() => nextHero(1)}
                            />
                          </div>
                        </Show>
                      </div>
                    </div>
                  </section>
                )}
              </Show>

              <div class="fx-wrap d-flex flex-column ga-8 mt-6">
                <Show when={stale()}>
                  <Alert type="info" variant="tonal" density="compact">
                    {t('common.staleData')}
                  </Alert>
                </Show>

                <Show
                  when={continueWatching().length > 0}
                  fallback={
                    <section
                      data-aos="animate__fadeInUp"
                      data-aos-delay="0"
                      class="fx-empty-continue fx-glass rounded-xl pa-5 text-center text-body-2 text-medium-emphasis"
                    >
                      {t('home.emptyContinue')}
                    </section>
                  }
                >
                  <section data-aos="animate__fadeInUp" data-aos-delay="0">
                    <div class="d-flex align-center justify-space-between mb-3">
                      <h2 class="text-h6 text-sm-h5 font-weight-bold">{t('home.continueWatching')}</h2>
                      <Button variant="text" size="small" to="/dashboard">
                        {t('common.seeAll')}
                      </Button>
                    </div>
                    <div class="fx-rail">
                      <For each={continueWatching()}>
                        {(item) => (
                          <Card
                            class="fx-continue-card overflow-hidden"
                            tabIndex={0}
                            role="button"
                            onClick={() => goWatchProgress(item)}
                            onKeyDown={(event) => {
                              if (event.key === 'Enter') {
                                goWatchProgress(item)
                              } else if (event.key === ' ' || event.key === 'Spacebar' || event.key === 'Space') {
                                event.preventDefault()
                                goWatchProgress(item)
                              }
                            }}
                          >
                            <div class="fx-continue-art position-relative">
                              <Show
                                when={continueArt(item)}
                                fallback={
                                  <div class="fx-continue-fallback d-flex align-center justify-center">
                                    <Icon icon={mdiFilmstrip} size={36} />
                                  </div>
                                }
                              >
                                <Img
                                  src={continueArt(item)}
                                  alt={item.title?.title ?? ''}
                                  class="fx-continue-img"
                                  cover
                                />
                              </Show>
                              <div class="fx-continue-scrim position-absolute" />
                              <Chip size="x-small" class="fx-continue-chip position-absolute">
                                {continueLabel(item)}
                              </Chip>
                              <div class="fx-continue-play position-absolute d-flex align-center justify-center">
                                <div class="fx-continue-play-disc d-flex align-center justify-center">
                                  <Icon icon={mdiPlay} size={24} />
                                </div>
                              </div>
                              <div class="fx-continue-info position-absolute">
                                <div class="fx-continue-title">{item.title?.title ?? item.title_ref}</div>
                                <div class="fx-continue-sub">
                                  <Show when={item.position_seconds !== null}>
                                    {formatClock(item.position_seconds!)} ·
                                  </Show>{' '}
                                  {t('home.continueWatching')}
                                </div>
                              </div>
                              <div class="fx-progress-track position-absolute fx-continue-progress">
                                <div class="fx-progress-fill" style={{ width: `${progressPercent(item)}%` }} />
                              </div>
                            </div>
                          </Card>
                        )}
                      </For>
                    </div>
                  </section>
                </Show>

                <Show when={trendingMovies().length > 0}>
                  <RailSection
                    title={t('home.trendingMovies')}
                    items={trendingMovies()}
                    aosAnimation="animate__fadeInLeft"
                  />
                </Show>
                <Show when={trendingTv().length > 0}>
                  <RailSection title={t('home.trendingTv')} items={trendingTv()} aosAnimation="animate__fadeInLeft" />
                </Show>
                <Show when={trendingAnime().length > 0}>
                  <RailSection
                    title={t('home.trendingAnime')}
                    items={trendingAnime()}
                    aosAnimation="animate__fadeInLeft"
                  />
                </Show>
                <Show
                  when={recommendations().length > 0}
                  fallback={
                    <Show when={heroItems().length > 0}>
                      <div class="text-center text-body-2 text-medium-emphasis py-4">
                        {t('home.emptyRecommendations')}
                      </div>
                    </Show>
                  }
                >
                  <RailSection
                    title={t('home.recommendations')}
                    items={recommendations()}
                    aosAnimation="animate__fadeInLeft"
                  />
                </Show>
              </div>
            </>
          }
        >
          <div class="fx-wrap my-8">
            <StatePanel kind="error" body={error()} showRetry onRetry={() => void load()} />
          </div>
        </Show>
      </Show>
    </div>
  )
}
