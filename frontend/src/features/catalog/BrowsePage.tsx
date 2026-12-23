import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount } from 'solid-js'
import { mdiFilterVariant, mdiRefresh } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { refreshAos } from '@/plugins/aos'
import { usePreferencesStore } from '@/stores/preferences'
import StatePanel from '@/components/common/StatePanel'
import TitleCard from '@/components/common/TitleCard'
import TitleCardSkeleton from '@/components/common/TitleCardSkeleton'
import { Alert, Button, Card, Icon, Select } from '@/components/ui'
import type { MediaType, TitleCard as TitleCardType } from '@/lib/types'
import './BrowsePage.css'

interface BrowseResponse {
  items: TitleCardType[]
  page: number
  limit: number
  has_more?: boolean
  stale?: boolean
  source?: string
}

export interface BrowsePageProps {
  type: MediaType
}

export default function BrowsePage(props: BrowsePageProps) {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()

  const browseBaseKey = createMemo(() =>
    props.type === 'movie' ? 'catalog.movies' : props.type === 'tv' ? 'catalog.tv' : 'catalog.anime',
  )

  const [items, setItems] = createSignal<TitleCardType[]>([])
  const [loading, setLoading] = createSignal(true)
  const [loadingMore, setLoadingMore] = createSignal(false)
  const [error, setError] = createSignal('')
  const [loadMoreError, setLoadMoreError] = createSignal('')
  const [stale, setStale] = createSignal(false)
  const [page, setPage] = createSignal(1)
  const [hasMore, setHasMore] = createSignal(false)
  const limit = 24
  let loadMoreSentinel: HTMLDivElement | undefined
  let observer: IntersectionObserver | null = null
  let disposed = false

  const [genres, setGenres] = createSignal<Array<{ id: string | number; name: string }>>([])
  const [genre, setGenre] = createSignal('all')
  const [sort, setSort] = createSignal('popular-this-month')
  const [year, setYear] = createSignal('all')
  const [mode, setMode] = createSignal<'browse' | 'airing'>('browse')
  const [airingDate, setAiringDate] = createSignal<'today' | 'tomorrow'>('today')
  const [airingSort, setAiringSort] = createSignal('time')

  const yearOptions = createMemo(() => {
    const current = new Date().getFullYear() + 1
    const years: string[] = []
    for (let y = current; y >= 1950; y--) years.push(String(y))
    return years
  })

  const sortOptions = createMemo(() => [
    { value: 'popular-this-month', title: t('catalog.sortPopular') },
    { value: 'top-rated', title: t('catalog.sortTopRated') },
    { value: 'newest', title: t('catalog.sortNewest') },
  ])

  let requestSeq = 0

  async function loadGenres(): Promise<void> {
    try {
      const response = await api.get<{ items: Array<{ id: string | number; name: string }> }>('/genres', {
        type: props.type,
      })
      setGenres(response.items ?? [])
    } catch {
      setGenres([])
    }
  }

  function cardKey(item: TitleCardType): string {
    return `${item.type}-${item.simkl_id}`
  }

  function scheduleFill(): void {
    if (disposed || !hasMore() || loading() || loadingMore() || loadMoreError()) return
    window.requestAnimationFrame(() => {
      if (disposed || !hasMore() || loading() || loadingMore() || loadMoreError()) return
      const sentinel = loadMoreSentinel
      if (sentinel && sentinel.getBoundingClientRect().top <= window.innerHeight + 600) {
        void load(page() + 1, true)
      }
    })
  }

  async function load(pageNumber = 1, append = false, manual = false): Promise<void> {
    if (append) {
      if (loading() || loadingMore() || !hasMore()) return
      if (loadMoreError() && !manual) return
    }
    const seq = ++requestSeq
    if (append) {
      setLoadingMore(true)
      setLoadMoreError('')
    } else {
      setLoading(true)
      setError('')
      setLoadMoreError('')
    }
    try {
      let response: BrowseResponse
      if (mode() === 'airing' && props.type !== 'movie') {
        const airing = await api.get<{ items: TitleCardType[]; stale?: boolean }>('/airing', {
          type: props.type,
          date: airingDate(),
          sort: airingSort(),
        })
        response = { items: airing.items ?? [], page: 1, limit, has_more: false, stale: airing.stale }
      } else {
        response = await api.get<BrowseResponse>('/browse', {
          type: props.type,
          genre: genre(),
          country: 'all',
          network: 'all',
          year: year(),
          sort: sort(),
          page: pageNumber,
          limit,
        })
      }
      if (seq !== requestSeq) return
      const incoming = response.items ?? []
      if (append) {
        const seen = new Set(items().map(cardKey))
        setItems([...items(), ...incoming.filter((item) => !seen.has(cardKey(item)))])
      } else {
        setItems(incoming)
      }
      setPage(response.page ?? pageNumber)
      setHasMore(Boolean(response.has_more) && incoming.length > 0)
      setStale(Boolean(response.stale))
    } catch (err) {
      if (seq !== requestSeq) return
      if (append) {
        setLoadMoreError(translateError(t, err))
      } else {
        setError(translateError(t, err))
        setItems([])
      }
    } finally {
      if (seq === requestSeq) {
        setLoading(false)
        setLoadingMore(false)
      }
      await Promise.resolve()
      refreshAos(true)
      if (!append) setupObserver()
      scheduleFill()
    }
  }

  function applyFilters(): void {
    void load(1, false)
  }

  function setupObserver(): void {
    if (disposed || typeof window.IntersectionObserver === 'undefined' || !loadMoreSentinel || mode() === 'airing')
      return
    observer?.disconnect()
    observer = new window.IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          void load(page() + 1, true)
        }
      },
      { rootMargin: '600px 0px' },
    )
    observer.observe(loadMoreSentinel)
  }

  function selectGenre(value: unknown): void {
    const next = String(value ?? 'all')
    if (next === genre()) return
    setGenre(next)
    applyFilters()
  }

  function selectSort(value: unknown): void {
    const next = String(value ?? '')
    if (next === sort()) return
    setSort(next)
    applyFilters()
  }

  function selectYear(value: unknown): void {
    const next = String(value ?? 'all')
    if (next === year()) return
    setYear(next)
    applyFilters()
  }

  function selectMode(next: 'browse' | 'airing'): void {
    if (next === mode()) return
    setMode(next)
    if (next === 'airing' && props.type === 'movie') return
    applyFilters()
  }

  function selectAiringDate(next: 'today' | 'tomorrow'): void {
    if (next === airingDate()) return
    setAiringDate(next)
    applyFilters()
  }

  function selectAiringSort(value: unknown): void {
    const next = String(value ?? '')
    if (next === airingSort()) return
    setAiringSort(next)
    applyFilters()
  }

  createEffect(
    on(
      () => props.type,
      async () => {
        setPage(1)
        setGenre('all')
        setYear('all')
        setSort('popular-this-month')
        setMode('browse')
        await loadGenres()
        await load(1, false)
        await Promise.resolve()
        observer?.disconnect()
        setupObserver()
      },
      { defer: true },
    ),
  )

  onMount(async () => {
    await loadGenres()
    await load(1, false)
    await Promise.resolve()
    setupObserver()
  })

  onCleanup(() => {
    disposed = true
    observer?.disconnect()
    observer = null
  })

  void prefs

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="fx-browse-head d-flex flex-wrap align-end justify-space-between ga-3" data-aos="animate__fadeInUp">
        <div>
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{t(browseBaseKey())}</h1>
        </div>
        <Show when={props.type !== 'movie'}>
          <div class="fx-browse-toggle d-flex align-center ga-1" role="group" aria-label={t('catalog.airing')}>
            <Button
              variant={mode() === 'browse' ? 'flat' : 'outlined'}
              color="primary"
              size="small"
              rounded="pill"
              class="fx-browse-mode-btn"
              classList={{ 'is-active': mode() === 'browse' }}
              aria-pressed={mode() === 'browse'}
              onClick={() => selectMode('browse')}
            >
              {t(browseBaseKey())}
            </Button>
            <Button
              variant={mode() === 'airing' ? 'flat' : 'outlined'}
              color="primary"
              size="small"
              rounded="pill"
              class="fx-browse-mode-btn"
              classList={{ 'is-active': mode() === 'airing' }}
              aria-pressed={mode() === 'airing'}
              onClick={() => selectMode('airing')}
            >
              {t('catalog.airing')}
            </Button>
          </div>
        </Show>
      </div>

      <Card class="fx-glass pa-3 pa-sm-4">
        <div class="fx-filter-bar d-flex flex-wrap align-center ga-3">
          <Icon icon={mdiFilterVariant} class="fx-filter-icon text-medium-emphasis" />
          <Show
            when={mode() === 'browse' || props.type === 'movie'}
            fallback={
              <>
                <Button
                  variant={airingDate() === 'today' ? 'flat' : 'tonal'}
                  color={airingDate() === 'today' ? 'primary' : undefined}
                  size="small"
                  rounded="pill"
                  class="fx-airing-day"
                  onClick={() => selectAiringDate('today')}
                >
                  {t('catalog.airingToday')}
                </Button>
                <Button
                  variant={airingDate() === 'tomorrow' ? 'flat' : 'tonal'}
                  color={airingDate() === 'tomorrow' ? 'primary' : undefined}
                  size="small"
                  rounded="pill"
                  class="fx-airing-day"
                  onClick={() => selectAiringDate('tomorrow')}
                >
                  {t('catalog.airingTomorrow')}
                </Button>
                <Select
                  value={airingSort()}
                  onChange={selectAiringSort}
                  items={[
                    { value: 'time', title: t('catalog.sortTime') },
                    { value: 'rank', title: t('catalog.sortRank') },
                    { value: 'popularity', title: t('catalog.sortPopular') },
                  ]}
                  label={t('catalog.sort')}
                  density="compact"
                  hideDetails
                  class="fx-filter-select"
                />
              </>
            }
          >
            <Select
              value={genre()}
              onChange={selectGenre}
              items={[{ id: 'all', name: t('catalog.allGenres') }, ...genres()]}
              itemTitle="name"
              itemValue="id"
              label={t('catalog.genre')}
              density="compact"
              hideDetails
              class="fx-filter-select"
            />
            <Select
              value={sort()}
              onChange={selectSort}
              items={sortOptions()}
              label={t('catalog.sort')}
              density="compact"
              hideDetails
              class="fx-filter-select"
            />
            <Select
              value={year()}
              onChange={selectYear}
              items={[
                { value: 'all', title: t('catalog.allYears') },
                ...yearOptions().map((y) => ({ value: y, title: y })),
              ]}
              label={t('catalog.year')}
              density="compact"
              hideDetails
              class="fx-filter-select"
            />
          </Show>
          <Button
            variant="tonal"
            size="small"
            rounded="pill"
            class="fx-filter-refresh"
            prependIcon={mdiRefresh}
            aria-label={t('common.refresh')}
            onClick={() => void load(1, false)}
          >
            {t('common.refresh')}
          </Button>
        </div>
      </Card>

      <Show when={stale()}>
        <Alert type="info" variant="tonal" density="compact">
          {t('common.staleData')}
        </Alert>
      </Show>

      <Show
        when={!loading()}
        fallback={
          <StatePanel kind="loading" body={t('app.loading')}>
            <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6 w-full mt-4">
              <For each={Array.from({ length: 12 }, (_, index) => index)}>{() => <TitleCardSkeleton />}</For>
            </div>
          </StatePanel>
        }
      >
        <Show
          when={!error()}
          fallback={<StatePanel kind="error" body={error()} showRetry onRetry={() => void load(1, false)} />}
        >
          <Show when={items().length > 0} fallback={<StatePanel kind="empty" body={t('catalog.empty')} />}>
            <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6">
              <For each={items()}>{(item, index) => <TitleCard title={item} aosDelay={(index() % 6) * 50} />}</For>
            </div>
            <Show when={loadingMore()}>
              <div
                class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6"
                aria-hidden="true"
              >
                <For each={Array.from({ length: 6 }, (_, index) => index)}>{() => <TitleCardSkeleton />}</For>
              </div>
            </Show>
            <Show when={loadMoreError()}>
              <div class="d-flex flex-column align-center ga-3 py-4">
                <Alert type="error" variant="tonal" density="compact">
                  {loadMoreError()}
                </Alert>
                <Button variant="tonal" rounded="pill" onClick={() => void load(page() + 1, true, true)}>
                  {t('common.retry')}
                </Button>
              </div>
            </Show>
            <Show when={mode() !== 'airing'}>
              <div
                ref={(el) => {
                  loadMoreSentinel = el
                }}
                class="fx-load-more-sentinel"
                aria-hidden="true"
              />
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  )
}
