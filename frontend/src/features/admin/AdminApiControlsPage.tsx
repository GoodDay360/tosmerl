import { For, Show, createSignal, onMount } from 'solid-js'
import { mdiArrowLeft, mdiClose, mdiDelete, mdiEye, mdiRefresh } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel'
import { Button, Card, Chip, Dialog, Switch, Table, TextField } from '@/components/ui'
import type { AdminApiControl, AdminToken } from '@/lib/types'
import './AdminApiControlsPage.css'

interface PagedResponse<T> {
  items: T[]
  page?: number
  limit?: number
  has_more?: boolean
}

export default function AdminApiControlsPage() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [items, setItems] = createSignal<AdminApiControl[]>([])
  const [search, setSearch] = createSignal('')
  const [toggling, setToggling] = createSignal<string | null>(null)
  const [page, setPage] = createSignal(1)
  const [hasMore, setHasMore] = createSignal(false)
  const [loadingMore, setLoadingMore] = createSignal(false)

  const [tokensOpen, setTokensOpen] = createSignal(false)
  const [tokensTarget, setTokensTarget] = createSignal<AdminApiControl | null>(null)
  const [tokensLoading, setTokensLoading] = createSignal(false)
  const [tokensError, setTokensError] = createSignal('')
  const [tokens, setTokens] = createSignal<AdminToken[]>([])
  const [revokeBusy, setRevokeBusy] = createSignal<string | null>(null)

  const [confirmOpen, setConfirmOpen] = createSignal(false)
  const [confirmTarget, setConfirmTarget] = createSignal<AdminToken | null>(null)
  const [confirmBusy, setConfirmBusy] = createSignal(false)

  function statusColor(status: string): 'success' | 'warning' | 'error' | 'default' {
    if (status === 'active') return 'success'
    if (status === 'expired') return 'warning'
    if (status === 'revoked') return 'error'
    return 'default'
  }

  function statusLabel(status: string): string {
    if (status === 'active') return t('apiAccess.statusActive')
    if (status === 'expired') return t('apiAccess.statusExpired')
    if (status === 'revoked') return t('apiAccess.statusRevoked')
    return status
  }

  async function load(reset = true): Promise<void> {
    if (reset) {
      setLoading(true)
      setPage(1)
    } else {
      setLoadingMore(true)
    }
    setError('')
    try {
      const pageNumber = reset ? 1 : page() + 1
      const query: Record<string, string | number> = { page: pageNumber, limit: 50 }
      if (search().trim()) query.query = search().trim()
      const response = await api.get<PagedResponse<AdminApiControl>>('/admin/api-controls', query)
      const nextItems = response.items ?? []
      setItems(reset ? nextItems : [...items(), ...nextItems])
      setPage(response.page ?? pageNumber)
      setHasMore(Boolean(response.has_more))
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
      setLoadingMore(false)
    }
  }

  async function toggleAccess(item: AdminApiControl): Promise<void> {
    const next = !item.api_access_enabled
    setToggling(item.user_id)
    try {
      await api.put(`/admin/users/${item.user_id}/api-access`, { enabled: next })
      setItems((current) =>
        current.map((entry) => (entry.user_id === item.user_id ? { ...entry, api_access_enabled: next } : entry)),
      )
      ui.notify(t('admin.api.accessUpdated'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setToggling(null)
    }
  }

  async function openTokens(item: AdminApiControl): Promise<void> {
    setTokensTarget(item)
    setTokens([])
    setTokensOpen(true)
    setTokensLoading(true)
    setTokensError('')
    try {
      const response = await api.get<{ items: AdminToken[] }>(`/admin/users/${item.user_id}/tokens`)
      setTokens(response.items ?? [])
    } catch (err) {
      setTokensError(translateError(t, err))
    } finally {
      setTokensLoading(false)
    }
  }

  function askRevoke(token: AdminToken): void {
    setConfirmTarget(token)
    setConfirmOpen(true)
  }

  async function revokeToken(): Promise<void> {
    const target = confirmTarget()
    if (!target) return
    setConfirmBusy(true)
    setRevokeBusy(target.id)
    try {
      await api.delete(`/admin/tokens/${target.id}`)
      ui.notify(t('admin.api.revoked'), 'success')
      setConfirmOpen(false)
      setTokens((current) =>
        current.map((tk) =>
          tk.id === target.id ? { ...tk, status: 'revoked', revoked_at: new Date().toISOString() } : tk,
        ),
      )
      await load(true)
      const tokensTargetItem = tokensTarget()
      if (tokensTargetItem) {
        const refreshed = items().find((i) => i.user_id === tokensTargetItem.user_id)
        if (refreshed) await openTokens(refreshed)
      }
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setConfirmBusy(false)
      setRevokeBusy(null)
      setConfirmTarget(null)
    }
  }

  onMount(() => void load(true))

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="fx-page-header d-flex flex-wrap align-start justify-space-between ga-3">
        <div class="fx-page-heading d-flex align-start ga-2">
          <Button variant="text" icon={mdiArrowLeft} to="/admin" aria-label={t('admin.backToAdmin')} />
          <div class="min-w-0">
            <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('admin.api.title')}</h1>
            <p class="text-body-2 text-medium-emphasis mt-1">{t('admin.api.intro')}</p>
          </div>
        </div>
        <Button
          class="fx-page-action"
          variant="tonal"
          rounded="pill"
          prependIcon={mdiRefresh}
          onClick={() => void load(true)}
        >
          {t('common.refresh')}
        </Button>
      </div>

      <div class="d-flex flex-wrap align-center ga-2">
        <TextField
          value={search()}
          onValueChange={setSearch}
          label={t('admin.user.search')}
          hideDetails
          density="compact"
          class="fx-admin-search"
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              event.preventDefault()
              void load(true)
            }
          }}
        />
      </div>

      <Show when={loading()}>
        <StatePanel kind="loading" body={t('app.loading')} />
      </Show>
      <Show when={!loading() && error()}>
        <StatePanel kind="error" body={error()} showRetry onRetry={() => void load(true)} />
      </Show>
      <Show when={!loading() && !error() && !items().length}>
        <StatePanel kind="empty" body={t('admin.api.noUsers')} />
      </Show>
      <Show when={!loading() && !error() && items().length > 0}>
        <Card class="fx-glass overflow-x-auto fx-desktop-table" disableRipple>
          <Table class="bg-transparent fx-admin-table">
            <thead>
              <tr>
                <th>{t('admin.api.user')}</th>
                <th>{t('admin.api.access')}</th>
                <th>{t('admin.api.activeTokens')}</th>
                <th>{t('admin.api.totalRequests')}</th>
                <th>{t('admin.api.lastUsed')}</th>
                <th>{t('common.actions')}</th>
              </tr>
            </thead>
            <tbody>
              <For each={items()}>
                {(item) => (
                  <tr>
                    <td class="font-weight-bold">{item.username}</td>
                    <td>
                      <Switch
                        checked={item.api_access_enabled}
                        loading={toggling() === item.user_id}
                        ariaLabel={t('admin.api.toggleLabel', { username: item.username })}
                        label={item.api_access_enabled ? t('common.enabled') : t('common.disabled')}
                        color="primary"
                        hideDetails
                        inset
                        onChange={() => void toggleAccess(item)}
                      />
                    </td>
                    <td>{item.active_tokens}</td>
                    <td>{item.total_requests}</td>
                    <td class="text-caption">
                      {item.last_used_at ? formatDateTime(item.last_used_at, prefs.locale) : t('apiAccess.never')}
                    </td>
                    <td>
                      <Button
                        size="small"
                        variant="tonal"
                        rounded="pill"
                        prependIcon={mdiEye}
                        onClick={() => void openTokens(item)}
                      >
                        {t('admin.api.viewTokens')}
                      </Button>
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </Table>
        </Card>
        <div class="fx-mobile-list d-flex flex-column ga-3">
          <For each={items()}>
            {(item) => (
              <div class="fx-mobile-card fx-glass pa-4">
                <div class="d-flex flex-wrap align-center justify-space-between ga-2">
                  <span class="font-weight-bold text-break">{item.username}</span>
                  <Switch
                    checked={item.api_access_enabled}
                    loading={toggling() === item.user_id}
                    ariaLabel={t('admin.api.toggleLabel', { username: item.username })}
                    label={item.api_access_enabled ? t('common.enabled') : t('common.disabled')}
                    color="primary"
                    hideDetails
                    density="compact"
                    inset
                    onChange={() => void toggleAccess(item)}
                  />
                </div>
                <div class="fx-mobile-meta">
                  <div>
                    <span>{t('admin.api.activeTokens')}</span>
                    <strong>{item.active_tokens}</strong>
                  </div>
                  <div>
                    <span>{t('admin.api.totalRequests')}</span>
                    <strong>{item.total_requests}</strong>
                  </div>
                  <div>
                    <span>{t('admin.api.lastUsed')}</span>
                    <strong>
                      {item.last_used_at ? formatDateTime(item.last_used_at, prefs.locale) : t('apiAccess.never')}
                    </strong>
                  </div>
                </div>
                <Button
                  class="mt-3"
                  block
                  size="small"
                  variant="tonal"
                  rounded="pill"
                  prependIcon={mdiEye}
                  onClick={() => void openTokens(item)}
                >
                  {t('admin.api.viewTokens')}
                </Button>
              </div>
            )}
          </For>
        </div>
      </Show>
      <Show when={hasMore() && !loading()}>
        <div class="d-flex justify-center">
          <Button variant="tonal" rounded="pill" loading={loadingMore()} onClick={() => void load(false)}>
            {loadingMore() ? t('common.loadingMore') : t('common.loadMore')}
          </Button>
        </div>
      </Show>

      <Dialog open={tokensOpen()} onOpenChange={setTokensOpen} maxWidth={760}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <div class="d-flex align-center justify-space-between ga-3 mb-4">
            <h2 class="text-h6">
              {t('admin.api.tokens')} · {tokensTarget()?.username}
            </h2>
            <Button
              variant="text"
              icon={mdiClose}
              aria-label={t('common.close')}
              onClick={() => setTokensOpen(false)}
            />
          </div>
          <Show when={tokensLoading()}>
            <StatePanel kind="loading" body={t('app.loading')} />
          </Show>
          <Show when={!tokensLoading() && tokensError()}>
            <StatePanel kind="error" body={tokensError()} />
          </Show>
          <Show when={!tokensLoading() && !tokensError() && !tokens().length}>
            <StatePanel kind="empty" body={t('admin.api.noTokens')} />
          </Show>
          <Show when={!tokensLoading() && !tokensError() && tokens().length > 0}>
            <div class="d-flex flex-column ga-2">
              <For each={tokens()}>
                {(token) => (
                  <Card class="fx-token-row pa-3" disableRipple>
                    <div class="d-flex flex-wrap align-center justify-space-between ga-2">
                      <div class="min-w-0">
                        <div class="d-flex flex-wrap align-center ga-2">
                          <span class="font-weight-bold">{token.name}</span>
                          <Chip size="x-small" variant="tonal" color={statusColor(token.status ?? 'active')}>
                            {statusLabel(token.status ?? 'active')}
                          </Chip>
                          <code>{token.prefix}…</code>
                        </div>
                        <div class="text-caption text-medium-emphasis mt-1">
                          {token.request_count ?? 0} {t('admin.api.totalRequests')} · {t('admin.api.lastUsed')}:
                          {token.last_used_at ? formatDateTime(token.last_used_at, prefs.locale) : t('apiAccess.never')}
                        </div>
                      </div>
                      <Show when={token.status === 'active'}>
                        <Button
                          size="small"
                          variant="tonal"
                          color="error"
                          rounded="pill"
                          prependIcon={mdiDelete}
                          loading={revokeBusy() === token.id}
                          onClick={() => askRevoke(token)}
                        >
                          {t('admin.api.revoke')}
                        </Button>
                      </Show>
                    </div>
                  </Card>
                )}
              </For>
            </div>
          </Show>
        </Card>
      </Dialog>

      <Dialog open={confirmOpen()} onOpenChange={setConfirmOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <p class="text-body-1">
            {confirmTarget() ? t('admin.api.revokeConfirm', { name: confirmTarget()!.name }) : ''}
          </p>
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setConfirmOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="error" loading={confirmBusy()} onClick={() => void revokeToken()}>
              {t('admin.api.revoke')}
            </Button>
          </div>
        </Card>
      </Dialog>
    </div>
  )
}
