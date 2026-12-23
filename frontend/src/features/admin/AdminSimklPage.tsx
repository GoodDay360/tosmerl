import { For, Match, Show, Switch, createMemo, createSignal, onMount } from 'solid-js'
import { mdiArrowLeft, mdiDelete, mdiRefresh, mdiServer } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime, formatNumber, formatPercent } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel'
import { Button, Card, Chip, Dialog, Select, TextField } from '@/components/ui'
import type { SimklStatus } from '@/lib/types'
import './AdminSimklPage.css'

export default function AdminSimklPage() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const [status, setStatus] = createSignal<SimklStatus | null>(null)
  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')

  const [refreshType, setRefreshType] = createSignal<'movie' | 'tv' | 'anime'>('movie')
  const [refreshId, setRefreshId] = createSignal('')
  const [refreshError, setRefreshError] = createSignal('')
  const [refreshBusy, setRefreshBusy] = createSignal(false)
  const [clearBusy, setClearBusy] = createSignal(false)

  const [confirmClearOpen, setConfirmClearOpen] = createSignal(false)

  const cacheCards = createMemo(() => {
    const c = status()?.cache
    if (!c) return []
    return [
      { label: t('admin.simkl.cacheHitRate'), value: formatPercent(c.hit_rate ?? null, prefs.locale) },
      { label: t('admin.simkl.hits'), value: formatNumber(c.hits ?? 0, prefs.locale) },
      { label: t('admin.simkl.misses'), value: formatNumber(c.misses ?? 0, prefs.locale) },
      { label: t('admin.simkl.memoryEntries'), value: formatNumber(c.memory_entries ?? 0, prefs.locale) },
      { label: t('admin.simkl.dbRows'), value: formatNumber(c.db_rows ?? 0, prefs.locale) },
      { label: t('admin.simkl.callsToday'), value: formatNumber(status()?.calls_today ?? 0, prefs.locale) },
    ]
  })

  async function load(): Promise<void> {
    setLoading(true)
    setError('')
    try {
      setStatus(await api.get<SimklStatus>('/admin/simkl/status'))
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  async function refreshTitle(): Promise<void> {
    const id = refreshId().trim()
    setRefreshError('')
    if (!/^\d+$/.test(id)) {
      setRefreshError(t('admin.simkl.refreshIdInvalid'))
      return
    }
    setRefreshBusy(true)
    try {
      await api.post('/admin/simkl/refresh', { type: refreshType(), simkl_id: id })
      ui.notify(t('admin.simkl.refreshDone'), 'success')
      await load()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setRefreshBusy(false)
    }
  }

  function askClearCache(): void {
    setConfirmClearOpen(true)
  }

  async function clearCache(): Promise<void> {
    setConfirmClearOpen(false)
    setClearBusy(true)
    try {
      const response = await api.post<{ cleared_memory_entries?: number; cleared_db_rows?: number }>(
        '/admin/simkl/cache/clear',
        { scope: 'all' },
      )
      ui.notify(
        t('admin.simkl.cleared', {
          memory: String(response.cleared_memory_entries ?? 0),
          rows: String(response.cleared_db_rows ?? 0),
        }),
        'success',
      )
      await load()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setClearBusy(false)
    }
  }

  onMount(() => void load())

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="fx-page-header d-flex flex-wrap align-start justify-space-between ga-3">
        <div class="fx-page-heading d-flex align-start ga-2">
          <Button variant="text" icon={mdiArrowLeft} to="/admin" aria-label={t('admin.backToAdmin')} />
          <div class="min-w-0">
            <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('admin.simkl.title')}</h1>
          </div>
        </div>
        <Button
          class="fx-page-action"
          variant="tonal"
          rounded="pill"
          prependIcon={mdiRefresh}
          onClick={() => void load()}
        >
          {t('common.refresh')}
        </Button>
      </div>

      <Switch>
        <Match when={loading()}>
          <StatePanel kind="loading" body={t('admin.simkl.loading')} />
        </Match>
        <Match when={error()}>
          <StatePanel kind="error" body={error()} showRetry onRetry={() => void load()} />
        </Match>
        <Match when={status()}>
          <div class="d-flex flex-wrap align-center ga-3">
            <Chip color={status()!.configured ? 'success' : 'error'} variant="tonal" prependIcon={mdiServer}>
              {status()!.configured ? t('admin.simkl.configured') : t('admin.simkl.notConfigured')}
            </Chip>
            <Chip color={status()!.paused_until ? 'warning' : 'default'} variant="tonal">
              {status()!.paused_until
                ? `${t('admin.simkl.pausedUntil')}: ${formatDateTime(status()!.paused_until, prefs.locale)}`
                : t('admin.simkl.notPaused')}
            </Chip>
            <span class="text-caption text-medium-emphasis">
              {t('admin.simkl.lastSuccess')}:
              {status()!.last_success_at ? formatDateTime(status()!.last_success_at, prefs.locale) : '—'}
            </span>
          </div>

          <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3 sm:gap-4">
            <For each={cacheCards()}>
              {(card) => (
                <Card class="fx-glass rounded-xl pa-3 pa-sm-4" disableRipple>
                  <div class="fx-stat-label text-caption text-medium-emphasis">{card.label}</div>
                  <div class="text-h6 font-weight-bold mt-2">{card.value}</div>
                </Card>
              )}
            </For>
          </div>

          <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
            <Card class="fx-glass rounded-xl pa-4 pa-sm-5" disableRipple>
              <h2 class="text-subtitle-1 font-weight-bold mb-3">{t('admin.simkl.refreshTitle')}</h2>
              <div class="fx-simkl-form d-flex flex-column flex-sm-row ga-3 align-start">
                <Select
                  value={refreshType()}
                  onChange={(value) => setRefreshType(value as 'movie' | 'tv' | 'anime')}
                  label={t('admin.simkl.refreshType')}
                  items={[
                    { value: 'movie', title: t('type.movie') },
                    { value: 'tv', title: t('type.tv') },
                    { value: 'anime', title: t('type.anime') },
                  ]}
                  density="compact"
                  hideDetails
                  class="fx-simkl-type"
                />
                <TextField
                  value={refreshId()}
                  onValueChange={(value) => {
                    setRefreshId(value)
                    setRefreshError('')
                  }}
                  label={t('admin.simkl.refreshId')}
                  errorMessages={refreshError()}
                  density="compact"
                  class="fx-simkl-id"
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') {
                      event.preventDefault()
                      void refreshTitle()
                    }
                  }}
                />
                <Button
                  class="fx-simkl-refresh-btn"
                  color="primary"
                  rounded="pill"
                  loading={refreshBusy()}
                  prependIcon={mdiRefresh}
                  onClick={() => void refreshTitle()}
                >
                  {t('admin.simkl.refresh')}
                </Button>
              </div>
            </Card>

            <Card class="fx-glass rounded-xl pa-4 pa-sm-5" disableRipple>
              <div class="d-flex flex-wrap align-center justify-space-between ga-3">
                <div>
                  <h2 class="text-subtitle-1 font-weight-bold">{t('admin.simkl.clearCache')}</h2>
                  <p class="text-body-2 text-medium-emphasis mt-1">
                    {t('admin.simkl.recent429')}: {status()!.recent_429?.count ?? 0}
                  </p>
                </div>
                <Button
                  color="error"
                  variant="tonal"
                  rounded="pill"
                  loading={clearBusy()}
                  prependIcon={mdiDelete}
                  onClick={askClearCache}
                >
                  {t('admin.simkl.clearCache')}
                </Button>
              </div>
              <Show when={status()!.recent_429?.events?.length}>
                <div class="d-flex flex-column ga-1 mt-3">
                  <For each={(status()!.recent_429?.events ?? []).slice(0, 5)}>
                    {(evt) => (
                      <div class="text-caption text-medium-emphasis">
                        {evt.at ? formatDateTime(evt.at, prefs.locale) : '—'} · {evt.endpoint ?? '—'} ·
                        {evt.retry_after_seconds ?? 0}s
                      </div>
                    )}
                  </For>
                </div>
              </Show>
            </Card>
          </div>

          <Show when={status()!.capabilities}>
            <Card class="fx-glass rounded-xl pa-4" disableRipple>
              <h2 class="text-subtitle-2 font-weight-bold mb-2">{t('admin.simkl.capabilities')}</h2>
              <div class="d-flex flex-wrap ga-2">
                <For each={Object.entries(status()!.capabilities ?? {})}>
                  {([key, value]) => (
                    <Chip size="small" variant="outlined">
                      {key}: {String(value)}
                    </Chip>
                  )}
                </For>
              </div>
            </Card>
          </Show>
        </Match>
      </Switch>

      <Dialog open={confirmClearOpen()} onOpenChange={setConfirmClearOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <p class="text-body-1">{t('admin.simkl.clearCacheConfirm')}</p>
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setConfirmClearOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="error" loading={clearBusy()} onClick={() => void clearCache()}>
              {t('admin.simkl.clearCache')}
            </Button>
          </div>
        </Card>
      </Dialog>
    </div>
  )
}
