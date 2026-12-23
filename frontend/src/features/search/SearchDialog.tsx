import { For, Match, Show, Switch, createEffect, createSignal, on, onCleanup, onMount } from 'solid-js'
import { useNavigate } from '@solidjs/router'
import { mdiClose, mdiFilmstrip, mdiMagnify, mdiStar } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import type { MediaType, Paged, TitleCard } from '@/lib/types'
import {
  Alert,
  Button,
  Card,
  Chip,
  Dialog,
  Divider,
  Icon,
  Img,
  List,
  ListItem,
  ProgressCircular,
  TextField,
} from '@/components/ui'
import './SearchDialog.css'

interface SearchResponseLike extends Paged<TitleCard> {
  query?: string
  stale?: boolean
}

type SearchType = 'all' | MediaType

export interface SearchDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

const typeOptions: Array<{ value: SearchType; labelKey: 'search.typeAll' | 'type.movie' | 'type.tv' | 'type.anime' }> =
  [
    { value: 'all', labelKey: 'search.typeAll' },
    { value: 'movie', labelKey: 'type.movie' },
    { value: 'tv', labelKey: 'type.tv' },
    { value: 'anime', labelKey: 'type.anime' },
  ]

export default function SearchDialog(props: SearchDialogProps) {
  const { t } = useTypedI18n()
  const navigate = useNavigate()
  const prefs = usePreferencesStore()

  const [query, setQuery] = createSignal('')
  const [type, setType] = createSignal<SearchType>('all')
  const [results, setResults] = createSignal<SearchResponseLike['items']>([])
  const [loading, setLoading] = createSignal(false)
  const [error, setError] = createSignal('')
  const [searched, setSearched] = createSignal(false)
  const [stale, setStale] = createSignal(false)
  let inputRef: HTMLInputElement | undefined

  let debounceTimer: ReturnType<typeof setTimeout> | null = null
  let controller: AbortController | null = null
  let requestSeq = 0

  function cancelPending(): void {
    if (debounceTimer) clearTimeout(debounceTimer)
    debounceTimer = null
    if (controller) controller.abort()
    controller = null
  }

  async function runSearch(term: string, searchType: SearchType): Promise<void> {
    const cleaned = term.trim()
    if (cleaned.length < 2) {
      requestSeq++
      cancelPending()
      setResults([])
      setSearched(false)
      setLoading(false)
      setError('')
      setStale(false)
      return
    }
    cancelPending()
    const requestId = ++requestSeq
    const currentController = new AbortController()
    controller = currentController
    setLoading(true)
    setError('')
    setStale(false)
    try {
      const response = await api.get<SearchResponseLike>(
        '/search',
        { q: cleaned, type: searchType, page: 1, limit: 24 },
        currentController.signal,
      )
      if (requestId !== requestSeq) return
      setResults(response.items)
      setStale(Boolean(response.stale))
      setSearched(true)
    } catch (err) {
      if ((err as Error)?.name === 'AbortError') return
      if (requestId !== requestSeq) return
      setError(translateError(t, err))
      setResults([])
      setSearched(true)
    } finally {
      if (requestId === requestSeq) setLoading(false)
    }
  }

  createEffect(
    on(
      [query, type],
      ([term, searchType]) => {
        if (debounceTimer) clearTimeout(debounceTimer)
        requestSeq++
        cancelPending()
        setLoading(false)
        setError('')
        setStale(false)
        const cleaned = term.trim()
        if (cleaned.length < 2) {
          setResults([])
          setSearched(false)
          return
        }
        debounceTimer = setTimeout(() => void runSearch(cleaned, searchType), 400)
      },
      { defer: true },
    ),
  )

  createEffect(
    on(
      () => props.open,
      (value) => {
        if (value) {
          queueMicrotask(() => inputRef?.focus?.())
        } else {
          cancelPending()
        }
      },
    ),
  )

  function goToResult(item: SearchResponseLike['items'][number]): void {
    props.onOpenChange(false)
    navigate(`/title/${item.type}/${item.simkl_id}`)
  }

  function retry(): void {
    void runSearch(query(), type())
  }

  function onKeydown(event: KeyboardEvent): void {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault()
      props.onOpenChange(true)
    }
  }

  onMount(() => window.addEventListener('keydown', onKeydown))
  onCleanup(() => {
    window.removeEventListener('keydown', onKeydown)
    requestSeq++
    cancelPending()
  })

  return (
    <Dialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      maxWidth={760}
      scrollable
      class="fx-search-dialog"
      transition={false}
    >
      <Card class="fx-glass-strong overflow-hidden">
        <div class="d-flex align-center ga-2 pa-3 pa-sm-4">
          <TextField
            ref={(el) => (inputRef = el)}
            class="fx-search-field"
            value={query()}
            onValueChange={setQuery}
            placeholder={t('search.placeholder')}
            ariaLabel={t('search.title')}
            prependInnerIcon={mdiMagnify}
            appendInnerIcon={query() ? mdiClose : undefined}
            onAppendClick={() => setQuery('')}
            hideDetails
            autofocus
          />
          <Button
            variant="text"
            icon={mdiClose}
            aria-label={t('search.closeSearch')}
            onClick={() => props.onOpenChange(false)}
          />
        </div>
        <div class="px-4 pb-3 d-flex flex-wrap align-center ga-2">
          <For each={typeOptions}>
            {(opt) => (
              <Chip
                color={type() === opt.value ? 'primary' : undefined}
                variant={type() === opt.value ? 'flat' : 'outlined'}
                size="small"
                link
                selected={type() === opt.value}
                onClick={() => setType(opt.value)}
              >
                {t(opt.labelKey)}
              </Chip>
            )}
          </For>
          <div class="flex-grow-1" />
          <span class="text-caption text-medium-emphasis">{t('search.shortcut')}</span>
        </div>
        <Divider class="fx-search-divider" />

        <div class="fx-search-body overflow-y-auto">
          <Show when={stale()}>
            <Alert type="info" variant="tonal" density="compact" class="ma-3">
              {t('common.staleData')}
            </Alert>
          </Show>
          <Switch>
            <Match when={query().trim().length < 2}>
              <div class="pa-6 text-center text-body-2 text-medium-emphasis">{t('search.hint')}</div>
            </Match>
            <Match when={loading()}>
              <div class="pa-6 d-flex justify-center">
                <ProgressCircular indeterminate color="primary" />
              </div>
            </Match>
            <Match when={error()}>
              <div class="pa-4 d-flex flex-column align-stretch ga-2">
                <Alert type="error" variant="tonal" density="compact" class="fx-search-error">
                  {error()}
                </Alert>
                <Button size="small" variant="tonal" rounded="pill" block onClick={retry}>
                  {t('common.retry')}
                </Button>
              </div>
            </Match>
            <Match when={searched() && !results().length}>
              <div class="pa-6 text-center text-body-2 text-medium-emphasis">
                {t('search.empty', { query: query().trim() })}
              </div>
            </Match>
            <Match when={results().length > 0}>
              <List class="fx-search-list">
                <For each={results()}>
                  {(item) => (
                    <ListItem class="fx-search-result" onClick={() => goToResult(item)}>
                      <div class="fx-search-poster">
                        <Show
                          when={item.poster_url}
                          fallback={
                            <div class="fx-search-fallback d-flex align-center justify-center">
                              <Icon icon={mdiFilmstrip} size={20} />
                            </div>
                          }
                        >
                          <Img
                            src={item.poster_url!}
                            alt={item.title}
                            width={64}
                            height={96}
                            cover
                            rounded="md"
                            class="flex-grow-0"
                          />
                        </Show>
                      </div>
                      <div class="min-w-0 flex-grow-1">
                        <div class="fx-list-item-title font-weight-bold">{item.title}</div>
                        <div class="fx-list-item-subtitle d-flex flex-wrap align-center ga-2 mt-1">
                          <span>{t(`type.${item.type}`)}</span>
                          <Show when={item.year}>
                            <span>· {item.year}</span>
                          </Show>
                          <Show when={item.rating !== null && item.rating !== undefined}>
                            <span class="d-inline-flex align-center ga-1">
                              · <Icon icon={mdiStar} size={13} color="warning" />
                              {formatNumber(item.rating!, prefs.locale)}
                            </span>
                          </Show>
                        </div>
                      </div>
                    </ListItem>
                  )}
                </For>
              </List>
            </Match>
          </Switch>
        </div>
      </Card>
    </Dialog>
  )
}
