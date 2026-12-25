import { For, Show, createEffect, createMemo, createSignal, on, onMount } from 'solid-js'
import { useNavigate, useParams } from '@solidjs/router'
import {
  mdiCalendar,
  mdiCheckCircle,
  mdiCheckCircleOutline,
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
  hasProgressSlot,
  listProgressForTitle,
  progressQuery,
  progressSlotKey,
  providerDisplayName,
  seasonOrder,
  setProgressWatched,
  sortEpisodes,
  titleRefFor,
} from '@/lib/endpoints'
import { plainText } from '@/lib/text'
import { ensureProviderRegistry } from '@/providers/adapters/registry'
import { refreshAos } from '@/plugins/aos'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel'
import FavoriteButton from '@/components/common/FavoriteButton'
import TrailerDialog from '@/components/player/TrailerDialog'
import { Alert, Button, Card, Chip, Icon, Img, ProgressCircular, Select, Tooltip } from '@/components/ui'
import type { Episode, MediaType, ProgressView, ResolveResponse, ResolveSource, TitleDetail } from '@/lib/types'
import './TitleDetailPage.css'

export default function TitleDetailPage() {
  const params = useParams()
  const navigate = useNavigate()
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const type = createMemo<MediaType>(() => {
    const value = String(params.type ?? '')
    return value === 'tv' || value === 'anime' ? value : 'movie'
  })
  const simklId = createMemo(() => String(params.simklId ?? ''))
  const titleRef = createMemo(() => titleRefFor(simklId()))

  const [detail, setDetail] = createSignal<TitleDetail | null>(null)
  const [episodes, setEpisodes] = createSignal<Episode[]>([])
  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [episodesStale, setEpisodesStale] = createSignal(false)
  const stale = createMemo(() => Boolean(detail()?.stale) || episodesStale())

  const [selectedSeason, setSelectedSeason] = createSignal<number>(1)
  const [selectedEpisode, setSelectedEpisode] = createSignal<number>(1)
  const [progressItems, setProgressItems] = createSignal<ProgressView[]>([])
  const [toggleBusyKey, setToggleBusyKey] = createSignal<string | null>(null)

  const [resolveData, setResolveData] = createSignal<ResolveResponse | null>(null)
  const [resolveLoading, setResolveLoading] = createSignal(false)
  const [resolveError, setResolveError] = createSignal('')

  const [favorited, setFavorited] = createSignal(false)
  const [trailerDialog, setTrailerDialog] = createSignal(false)
  const [activeTrailer, setActiveTrailer] = createSignal<ResolveSource | null>(null)
  let episodesSection: HTMLElement | undefined

  const isSeries = createMemo(() => type() === 'tv' || type() === 'anime')
  const seasons = createMemo(() => {
    const fromDetail = detail()?.seasons ?? []
    if (fromDetail.length) return fromDetail.slice().sort((a, b) => seasonOrder(a.season) - seasonOrder(b.season))
    const set = new Set(episodes().map((ep) => ep.season))
    return [...set]
      .sort((a, b) => seasonOrder(a) - seasonOrder(b))
      .map((season) => ({
        season,
        episode_count: episodes().filter((ep) => ep.season === season).length,
      }))
  })
  const seasonEpisodes = createMemo(() => sortEpisodes(episodes().filter((ep) => ep.season === selectedSeason())))
  const progressBySlot = createMemo(() => {
    const map = new Map<string, ProgressView>()
    for (const item of progressItems()) {
      if (item.title_ref !== titleRef() || item.type !== type()) continue
      map.set(progressSlotKey(item.season, item.episode), item)
    }
    return map
  })

  function progressForSlot(season: number | null, episode: number | null): ProgressView | null {
    const fromList = progressBySlot().get(progressSlotKey(season, episode))
    if (fromList) return fromList
    const fallback = detail()?.user_state?.progress
    if (!fallback) return null
    if (fallback.title_ref !== titleRef() || fallback.type !== type()) return null
    return progressSlotKey(fallback.season, fallback.episode) === progressSlotKey(season, episode) ? fallback : null
  }

  const episodeProgress = createMemo<ProgressView | null>(() =>
    isSeries() ? progressForSlot(selectedSeason(), selectedEpisode()) : progressForSlot(null, null),
  )

  const episodeCount = createMemo(() => {
    const fromSeasons = seasons().reduce((sum, s) => sum + (s.episode_count ?? 0), 0)
    if (fromSeasons > 0) return fromSeasons
    return episodes().length
  })
  const playableSources = createMemo(() =>
    (resolveData()?.sources ?? []).filter((src) => !src.is_trailer && src.source_type === 'direct'),
  )
  const trailerSources = createMemo(() => (resolveData()?.sources ?? []).filter((src) => src.is_trailer))
  const whereLinks = createMemo(() => resolveData()?.where_to_watch ?? [])
  const showWhereToWatch = createMemo(() => playableSources().length === 0 && whereLinks().length > 0)
  const showNotAvailable = createMemo(
    () => !resolveLoading() && !resolveError() && playableSources().length === 0 && whereLinks().length === 0,
  )

  const heroImage = createMemo(() => detail()?.fanart_url || detail()?.poster_url || '')
  const heroArtStyle = createMemo(() => (heroImage() ? { 'background-image': `url("${heroImage()}")` } : undefined))

  const castNames = createMemo(() => {
    const raw = detail()?.cast
    if (!raw) return []
    return raw
      .map((entry) => (typeof entry === 'string' ? entry : (entry?.name ?? '')))
      .map((name) => name.trim())
      .filter(Boolean)
  })
  const directorName = createMemo(() => detail()?.director?.trim() ?? '')

  const metaLine = createMemo(() => {
    const d = detail()
    if (!d) return ''
    const parts: string[] = []
    if (d.year) parts.push(String(d.year))
    if (d.genres?.length) parts.push(d.genres.join(', '))
    if (isSeries() && episodeCount() > 0) {
      parts.push(t('title.episodeCount', { count: formatNumber(episodeCount(), prefs.locale) }))
    }
    if (d.quality) parts.push(d.quality)
    if (d.rating !== null && d.rating !== undefined) parts.push(formatNumber(d.rating, prefs.locale))
    return parts.join(' · ')
  })

  const hasResume = createMemo(() => {
    const pos = episodeProgress()?.position_seconds ?? 0
    return pos > 0 && !episodeProgress()?.watched
  })
  const progressPct = createMemo(() => {
    const p = episodeProgress()
    if (!p || !p.duration_seconds || p.duration_seconds <= 0 || p.position_seconds === null) return 0
    return Math.max(0, Math.min(100, (p.position_seconds / p.duration_seconds) * 100))
  })
  const primaryCtaLabel = createMemo(() => {
    if (!hasResume()) return t('title.watchNow')
    if (isSeries()) {
      return t('title.resumeEpisode', { season: selectedSeason(), episode: selectedEpisode() })
    }
    return t('title.resumeMovie')
  })

  function seasonLabel(season: number): string {
    return season === 0 ? t('title.specials') : t('title.season', { season })
  }

  const seasonOptions = createMemo(() =>
    seasons().map((season) => {
      const count = season.episode_count ?? episodes().filter((ep) => ep.season === season.season).length
      return {
        value: season.season,
        title: seasonLabel(season.season),
        subtitle: count > 0 ? t('title.episodeCount', { count: formatNumber(count, prefs.locale) }) : undefined,
      }
    }),
  )

  function onSeasonSelect(value: unknown): void {
    if (typeof value !== 'number' || value === selectedSeason()) return
    selectSeason(value)
  }

  let resolveSeq = 0
  async function loadProviderResolve(): Promise<void> {
    if (!detail()) return
    const seq = ++resolveSeq
    setResolveLoading(true)
    setResolveError('')
    try {
      const query: Record<string, string | number> = { title_ref: titleRef(), type: type() }
      if (isSeries()) {
        query.season = selectedSeason()
        query.episode = selectedEpisode()
      }
      const response = await api.get<ResolveResponse>('/providers/resolve', query)
      if (seq !== resolveSeq) return
      setResolveData(response)
    } catch (err) {
      if (seq !== resolveSeq) return
      setResolveError(translateError(t, err))
      setResolveData(null)
    } finally {
      if (seq === resolveSeq) setResolveLoading(false)
    }
  }

  let progressSeq = 0
  async function loadTitleProgress(): Promise<void> {
    const seq = ++progressSeq
    try {
      const items = await listProgressForTitle(titleRef(), type())
      if (seq !== progressSeq) return
      setProgressItems(items)
    } catch {
      if (seq !== progressSeq) return
      setProgressItems([])
    }
  }

  const movieWatched = createMemo(() => Boolean(progressForSlot(null, null)?.watched))

  function isEpisodeWatched(season: number, episode: number): boolean {
    return Boolean(progressForSlot(season, episode)?.watched)
  }

  function slotBusy(season: number | null, episode: number | null): boolean {
    return toggleBusyKey() === progressSlotKey(season, episode)
  }

  async function toggleWatched(season: number | null, episode: number | null, watched: boolean): Promise<void> {
    if (toggleBusyKey()) return
    const key = progressSlotKey(season, episode)
    setToggleBusyKey(key)
    try {
      const existing = progressForSlot(season, episode)
      const record = await setProgressWatched({
        titleRef: titleRef(),
        type: type(),
        season,
        episode,
        watched,
        existing,
      })
      if (!record) {
        ui.notify(t('watch.favoriteFirst'), 'error')
        return
      }
      progressSeq += 1
      setProgressItems((items) => {
        const recordKey = progressSlotKey(record.season, record.episode)
        return [...items.filter((item) => progressSlotKey(item.season, item.episode) !== recordKey), record]
      })
      ui.notify(watched ? t('watch.watchedMarked') : t('watch.unwatchedMarked'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setToggleBusyKey((current) => (current === key ? null : current))
    }
  }

  let loadSeq = 0
  async function load(): Promise<void> {
    const seq = ++loadSeq
    progressSeq += 1
    setLoading(true)
    setError('')
    setDetail(null)
    setEpisodes([])
    setResolveData(null)
    setProgressItems([])
    try {
      const [fetchedDetail] = await Promise.all([
        api.get<TitleDetail>(`/titles/${type()}/${encodeURIComponent(simklId())}`),
        ensureProviderRegistry(),
      ])
      if (seq !== loadSeq) return
      setDetail(fetchedDetail)
      setFavorited(Boolean(fetchedDetail.user_state?.favorited))
      document.title = `${fetchedDetail.title} | TosMerl`

      if (type() !== 'movie') {
        try {
          const response = await api.get<{ items: Episode[]; stale?: boolean }>(
            `/titles/${type()}/${encodeURIComponent(simklId())}/episodes`,
          )
          if (seq !== loadSeq) return
          setEpisodes(sortEpisodes(response.items ?? []))
          setEpisodesStale(Boolean(response.stale))
        } catch {
          if (seq !== loadSeq) return
          setEpisodes([])
        }
        const userProgress = fetchedDetail.user_state?.progress
        const matchingUserProgress = hasProgressSlot(userProgress?.season, userProgress?.episode)
          ? episodes().find((ep) => ep.season === userProgress?.season && ep.episode === userProgress?.episode)
          : undefined
        if (matchingUserProgress) {
          setSelectedSeason(userProgress?.season ?? 1)
          setSelectedEpisode(userProgress?.episode ?? 1)
        } else {
          const firstSeason = seasons()[0]?.season ?? 1
          setSelectedSeason(firstSeason)
          const firstEpisode = episodes().find((ep) => ep.season === firstSeason)
          setSelectedEpisode(firstEpisode?.episode ?? 1)
        }
      }
      await loadTitleProgress()
      await loadProviderResolve()
    } catch (err) {
      if (seq !== loadSeq) return
      setError(translateError(t, err))
    } finally {
      if (seq === loadSeq) setLoading(false)
      await Promise.resolve()
      refreshAos(true)
    }
  }

  function selectSeason(season: number): void {
    setSelectedSeason(season)
    const first = episodes().find((ep) => ep.season === season)
    setSelectedEpisode(first?.episode ?? 1)
    void loadTitleProgress()
    void loadProviderResolve()
  }

  function watchEpisode(episode: Episode): void {
    setSelectedSeason(episode.season)
    setSelectedEpisode(episode.episode)
    goWatch(false)
  }

  function goWatch(restart = false): void {
    const query: Record<string, string> = isSeries() ? progressQuery(selectedSeason(), selectedEpisode()) : {}
    if (restart) query.restart = '1'
    const qs = new URLSearchParams(query).toString()
    navigate(`/watch/${type()}/${encodeURIComponent(simklId())}${qs ? `?${qs}` : ''}`)
  }

  function openTrailer(source: ResolveSource): void {
    setActiveTrailer(source)
    setTrailerDialog(true)
  }

  function onFavoriteUpdated(value: boolean): void {
    setFavorited(value)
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
    if (!episodesSection) return
    const reduced = typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    episodesSection.scrollIntoView?.({ behavior: reduced ? 'auto' : 'smooth', block: 'start' })
  }

  createEffect(
    on(
      () => `${String(params.type ?? '')}/${String(params.simklId ?? '')}`,
      () => {
        void load()
      },
      { defer: true },
    ),
  )

  onMount(() => void load())

  return (
    <div class="fx-title-page pb-8" classList={{ 'fx-title-page--movie': !isSeries() }}>
      <Show
        when={!loading()}
        fallback={
          <div class="fx-wrap mt-6">
            <StatePanel kind="loading" body={t('app.loading')} />
          </div>
        }
      >
        <Show
          when={!error()}
          fallback={
            <div class="fx-wrap mt-6">
              <StatePanel kind="error" body={error()} showRetry onRetry={() => void load()} />
            </div>
          }
        >
          <Show when={detail()} keyed>
            {(d) => (
              <>
                <section class="fx-title-hero position-relative overflow-hidden">
                  <div class="fx-title-hero-art" style={heroArtStyle()} aria-hidden="true" />
                  <div class="fx-title-hero-scrim" aria-hidden="true" />
                  <div class="fx-wrap fx-title-hero-content position-relative">
                    <div class="fx-title-hero-copy d-flex flex-column align-start">
                      <div class="d-flex flex-wrap align-center ga-2 mb-3">
                        <span class="fx-hero-kicker">{t(`type.${d.type}`)}</span>
                        <Show when={d.maturity_rating}>
                          <span class="fx-meta-badge">{d.maturity_rating}</span>
                        </Show>
                      </div>

                      <h1 class="fx-hero-title fx-detail-title">{d.title}</h1>

                      <Show when={metaLine()}>
                        <div class="fx-meta-line">{metaLine()}</div>
                      </Show>

                      <p class="fx-detail-overview">{plainText(d.overview) || t('title.noOverview')}</p>

                      <Show when={castNames().length > 0}>
                        <div class="fx-credit-line">
                          <span class="fx-credit-label">{t('title.cast')}</span>
                          <span>{castNames().slice(0, 5).join(', ')}</span>
                        </div>
                      </Show>
                      <Show when={directorName()}>
                        <div class="fx-credit-line">
                          <span class="fx-credit-label">{t('title.director')}</span>
                          <span>{directorName()}</span>
                        </div>
                      </Show>

                      <div class="fx-detail-icon-row d-flex align-center ga-1 my-4">
                        <FavoriteButton
                          titleRef={titleRef()}
                          type={type()}
                          titleName={d.title}
                          initialFavorited={favorited()}
                          size="small"
                          quiet
                          onUpdated={onFavoriteUpdated}
                        />
                        <Show when={trailerSources().length > 0}>
                          <Tooltip text={t('title.watchTrailer')} placement="top">
                            <Button
                              variant="text"
                              size="small"
                              icon={mdiMovieOpen}
                              class="fx-hero-icon-btn"
                              aria-label={t('title.watchTrailer')}
                              onClick={() => openTrailer(trailerSources()[0])}
                            />
                          </Tooltip>
                        </Show>
                        <Tooltip text={t('title.copyLink')} placement="top">
                          <Button
                            variant="text"
                            size="small"
                            icon={mdiLinkVariant}
                            class="fx-hero-icon-btn"
                            aria-label={t('title.copyLink')}
                            onClick={() => void copyLink()}
                          />
                        </Tooltip>
                        <Show when={d.simkl_url}>
                          <Tooltip text={t('common.viewOnSimkl')} placement="top">
                            <Button
                              href={d.simkl_url!}
                              target="_blank"
                              rel="noopener noreferrer"
                              variant="text"
                              size="small"
                              icon={mdiOpenInNew}
                              class="fx-hero-icon-btn"
                              aria-label={t('common.viewOnSimkl')}
                            />
                          </Tooltip>
                        </Show>
                      </div>

                      <div class="fx-hero-cta d-flex flex-column align-start ga-2">
                        <Show
                          when={playableSources().length > 0 && !resolveLoading()}
                          fallback={
                            <Show
                              when={resolveLoading()}
                              fallback={
                                <Show
                                  when={resolveError()}
                                  fallback={
                                    <Show
                                      when={showWhereToWatch()}
                                      fallback={
                                        <Show when={showNotAvailable()}>
                                          <div class="d-flex align-center ga-2 text-body-2 fx-hero-quiet-text">
                                            <Icon icon={mdiFilmstrip} size={18} />
                                            {t('title.notAvailable')}
                                          </div>
                                        </Show>
                                      }
                                    >
                                      <div class="d-flex flex-column ga-2">
                                        <span class="text-caption fx-hero-quiet-text">{t('title.whereToWatch')}</span>
                                        <div class="d-flex flex-wrap ga-2">
                                          <For each={whereLinks()}>
                                            {(link) => (
                                              <Button
                                                href={link.url}
                                                target="_blank"
                                                rel="noopener noreferrer"
                                                variant="tonal"
                                                size="small"
                                                rounded="pill"
                                                appendIcon={mdiOpenInNew}
                                              >
                                                {link.name}
                                              </Button>
                                            )}
                                          </For>
                                        </div>
                                      </div>
                                    </Show>
                                  }
                                >
                                  <Alert type="error" variant="tonal" density="compact">
                                    {resolveError()}
                                  </Alert>
                                </Show>
                              }
                            >
                              <div class="d-flex align-center ga-2 text-body-2 fx-hero-quiet-text">
                                <ProgressCircular indeterminate size={18} color="primary" />
                                {t('app.loading')}
                              </div>
                            </Show>
                          }
                        >
                          <Button
                            class="fx-pill-cta fx-cta-responsive fx-cta-primary"
                            variant="flat"
                            rounded="pill"
                            size="large"
                            onClick={() => goWatch(false)}
                          >
                            <Icon icon={mdiPlay} size={22} />
                            <span>{primaryCtaLabel()}</span>
                            <Show when={hasResume()}>
                              <span class="fx-cta-progress" aria-hidden="true">
                                <span class="fx-cta-fill" style={{ width: `${progressPct()}%` }} />
                              </span>
                            </Show>
                          </Button>
                          <Show when={hasResume()}>
                            <Button
                              variant="text"
                              rounded="pill"
                              class="fx-hero-quiet-btn"
                              prependIcon={mdiReplay}
                              onClick={() => goWatch(true)}
                            >
                              {t('title.playFromBeginning')}
                            </Button>
                          </Show>
                        </Show>

                        <Show when={!isSeries()}>
                          <Button
                            variant="text"
                            rounded="pill"
                            class="fx-hero-quiet-btn"
                            color={movieWatched() ? 'success' : undefined}
                            prependIcon={movieWatched() ? mdiCheckCircle : mdiCheckCircleOutline}
                            loading={slotBusy(null, null)}
                            aria-label={movieWatched() ? t('watch.markAsUnwatched') : t('watch.markAsWatched')}
                            aria-pressed={movieWatched()}
                            onClick={() => void toggleWatched(null, null, !movieWatched())}
                          >
                            {movieWatched() ? t('title.watched') : t('watch.notWatched')}
                          </Button>
                        </Show>

                        <Show when={isSeries() && episodes().length > 0}>
                          <Button
                            variant="text"
                            rounded="pill"
                            class="fx-hero-quiet-btn"
                            prependIcon={mdiLayers}
                            onClick={scrollToEpisodes}
                          >
                            {t('title.moreEpisodes')}
                          </Button>
                        </Show>
                      </div>
                    </div>
                  </div>
                </section>

                <Show when={stale()}>
                  <div class="fx-wrap pt-4">
                    <Alert type="info" variant="tonal" density="compact">
                      {t('common.staleData')}
                    </Alert>
                  </div>
                </Show>

                <Show when={isSeries()}>
                  <div class="fx-wrap pt-7 d-flex flex-column ga-7">
                    <section
                      ref={(el) => {
                        episodesSection = el
                      }}
                      data-aos="animate__fadeInUp"
                      data-aos-delay="50"
                    >
                      <div class="fx-episodes-head d-flex flex-wrap align-center justify-space-between ga-3 mb-4">
                        <h2 class="text-h6 text-sm-h5">{t('title.episodes')}</h2>
                        <Select
                          value={selectedSeason()}
                          onChange={onSeasonSelect}
                          items={seasonOptions()}
                          itemTitle="title"
                          itemValue="value"
                          label={t('title.seasonFilter')}
                          density="compact"
                          variant="outlined"
                          rounded="pill"
                          hideDetails
                          class="fx-season-select"
                        />
                      </div>
                      <Show
                        when={seasonEpisodes().length > 0}
                        fallback={<StatePanel kind="empty" body={t('title.noEpisodes')} />}
                      >
                        <div class="d-flex flex-column ga-2">
                          <For each={seasonEpisodes()}>
                            {(episode) => (
                              <Card
                                class={`fx-episode-row pa-2 pa-sm-3${
                                  episode.episode === selectedEpisode() && episode.season === selectedSeason()
                                    ? ' fx-episode-selected'
                                    : ''
                                }`}
                                ripple
                                onClick={() => watchEpisode(episode)}
                              >
                                <div class="fx-episode-row-inner d-flex align-center ga-3">
                                  <div class="fx-episode-thumb flex-shrink-0 rounded-lg overflow-hidden d-flex align-center justify-center">
                                    <Show
                                      when={episode.still_url}
                                      fallback={<Icon icon={mdiFilmstrip} size={22} class="text-medium-emphasis" />}
                                    >
                                      <Img src={episode.still_url!} alt={episode.title} cover />
                                    </Show>
                                  </div>
                                  <div class="fx-episode-copy min-w-0 flex-grow-1">
                                    <div class="fx-episode-meta d-flex flex-wrap align-center ga-2">
                                      <Chip size="x-small" color="primary" variant="tonal">
                                        {t('title.episode', { episode: episode.episode })}
                                      </Chip>
                                      <Show when={episode.air_date}>
                                        <span class="text-caption text-medium-emphasis">
                                          <Icon icon={mdiCalendar} size={13} class="mr-1" />
                                          {formatDate(episode.air_date, prefs.locale)}
                                        </span>
                                      </Show>
                                      <Show when={episode.runtime}>
                                        <span class="text-caption text-medium-emphasis">
                                          {t('title.runtime', { minutes: String(episode.runtime) })}
                                        </span>
                                      </Show>
                                      <Show when={isEpisodeWatched(episode.season, episode.episode)}>
                                        <Chip size="x-small" color="success" variant="tonal">
                                          {t('title.watched')}
                                        </Chip>
                                      </Show>
                                    </div>
                                    <div class="fx-episode-title font-weight-bold text-truncate mt-1">
                                      {episode.title}
                                    </div>
                                    <Show when={episode.overview}>
                                      <div class="fx-episode-overview text-caption text-medium-emphasis text-truncate mt-1">
                                        {plainText(episode.overview)}
                                      </div>
                                    </Show>
                                  </div>
                                  <Tooltip
                                    text={
                                      isEpisodeWatched(episode.season, episode.episode)
                                        ? t('watch.markAsUnwatched')
                                        : t('watch.markAsWatched')
                                    }
                                    placement="top"
                                  >
                                    <Button
                                      class="fx-episode-watched"
                                      color={isEpisodeWatched(episode.season, episode.episode) ? 'success' : undefined}
                                      variant={isEpisodeWatched(episode.season, episode.episode) ? 'tonal' : 'text'}
                                      rounded="pill"
                                      size="small"
                                      icon={
                                        isEpisodeWatched(episode.season, episode.episode)
                                          ? mdiCheckCircle
                                          : mdiCheckCircleOutline
                                      }
                                      loading={slotBusy(episode.season, episode.episode)}
                                      aria-label={
                                        isEpisodeWatched(episode.season, episode.episode)
                                          ? t('watch.markAsUnwatched')
                                          : t('watch.markAsWatched')
                                      }
                                      aria-pressed={isEpisodeWatched(episode.season, episode.episode)}
                                      onClick={(event) => {
                                        event.stopPropagation()
                                        void toggleWatched(
                                          episode.season,
                                          episode.episode,
                                          !isEpisodeWatched(episode.season, episode.episode),
                                        )
                                      }}
                                    />
                                  </Tooltip>
                                  <Button
                                    class="fx-episode-play"
                                    color="primary"
                                    variant="tonal"
                                    rounded="pill"
                                    size="small"
                                    icon={mdiPlay}
                                    aria-label={t('title.watchNow')}
                                    onClick={(event) => {
                                      event.stopPropagation()
                                      watchEpisode(episode)
                                    }}
                                  />
                                </div>
                              </Card>
                            )}
                          </For>
                        </div>
                      </Show>
                    </section>

                    <Show when={trailerSources().length > 0}>
                      <section data-aos="animate__fadeInUp" data-aos-delay="100">
                        <h2 class="text-h6 text-sm-h5 mb-3">{t('title.trailers')}</h2>
                        <div class="d-flex flex-wrap ga-2">
                          <For each={trailerSources()}>
                            {(source) => (
                              <Button
                                variant="tonal"
                                rounded="pill"
                                prependIcon={mdiPlay}
                                onClick={() => openTrailer(source)}
                              >
                                {t('title.watchTrailer')} · {providerDisplayName(source.provider_id)}
                              </Button>
                            )}
                          </For>
                        </div>
                      </section>
                    </Show>
                  </div>
                </Show>
              </>
            )}
          </Show>
        </Show>
      </Show>

      <TrailerDialog
        open={trailerDialog()}
        onOpenChange={setTrailerDialog}
        source={activeTrailer()}
        titleRef={titleRef()}
        type={type()}
        title={detail()?.title}
      />
    </div>
  )
}
