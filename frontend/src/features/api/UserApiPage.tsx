import { For, Show, createMemo, createSignal, onMount } from 'solid-js'
import { mdiApi, mdiCheck, mdiClose, mdiContentCopy, mdiDelete, mdiOpenInNew, mdiPencil, mdiPlus } from '@mdi/js'
import { useTypedI18n, type MessageKey } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel'
import { Alert, Button, Card, Checkbox, Chip, Dialog, Icon, Select, TextField } from '@/components/ui'
import type { TokenMeta } from '@/lib/types'
import './UserApiPage.css'

interface ScopeOption {
  value: string
  key: MessageKey
}

const scopeOptions: ScopeOption[] = [
  { value: 'profile:read', key: 'apiAccess.scopeProfileRead' },
  { value: 'favorites:read', key: 'apiAccess.scopeFavoritesRead' },
  { value: 'favorites:write', key: 'apiAccess.scopeFavoritesWrite' },
  { value: 'categories:read', key: 'apiAccess.scopeCategoriesRead' },
  { value: 'categories:write', key: 'apiAccess.scopeCategoriesWrite' },
  { value: 'progress:read', key: 'apiAccess.scopeProgressRead' },
  { value: 'progress:write', key: 'apiAccess.scopeProgressWrite' },
]
const readOnlyScopes = ['profile:read', 'favorites:read', 'categories:read', 'progress:read']

export default function UserApiPage() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [accessEnabled, setAccessEnabled] = createSignal(false)
  const [tokens, setTokens] = createSignal<TokenMeta[]>([])

  const [createOpen, setCreateOpen] = createSignal(false)
  const [tokenName, setTokenName] = createSignal('')
  const [selectedScopes, setSelectedScopes] = createSignal<string[]>(readOnlyScopes.slice())
  const [expiresDays, setExpiresDays] = createSignal<30 | 90 | 365>(90)
  const [creating, setCreating] = createSignal(false)

  const [revealOpen, setRevealOpen] = createSignal(false)
  const [createdToken, setCreatedToken] = createSignal('')

  const [renameOpen, setRenameOpen] = createSignal(false)
  const [renameTarget, setRenameTarget] = createSignal<TokenMeta | null>(null)
  const [renameName, setRenameName] = createSignal('')
  const [renameBusy, setRenameBusy] = createSignal(false)

  const [revokeOpen, setRevokeOpen] = createSignal(false)
  const [revokeTarget, setRevokeTarget] = createSignal<TokenMeta | null>(null)
  const [revokeBusy, setRevokeBusy] = createSignal(false)

  const expiresOptions = createMemo(() => [
    { value: 30, title: t('apiAccess.days30') },
    { value: 90, title: t('apiAccess.days90') },
    { value: 365, title: t('apiAccess.days365') },
  ])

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

  function scopeLabel(scope: string): string {
    const found = scopeOptions.find((s) => s.value === scope)
    return found ? t(found.key) : scope
  }

  function toggleScope(scope: string, checked: boolean): void {
    setSelectedScopes((current) => {
      if (checked) return current.includes(scope) ? current : [...current, scope]
      return current.filter((value) => value !== scope)
    })
  }

  async function load(): Promise<void> {
    setLoading(true)
    setError('')
    try {
      const [access, tokenList] = await Promise.all([
        api.get<{ enabled: boolean }>('/user/api-access'),
        api.get<{ items: TokenMeta[] }>('/user/tokens'),
      ])
      setAccessEnabled(Boolean(access.enabled))
      setTokens(tokenList.items ?? [])
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  function openCreate(): void {
    setTokenName('')
    setSelectedScopes(readOnlyScopes.slice())
    setExpiresDays(90)
    setCreateOpen(true)
  }

  async function createToken(): Promise<void> {
    const name = tokenName().trim()
    if (!name) {
      ui.notify(t('apiAccess.tokenNameRequired'), 'error')
      return
    }
    setCreating(true)
    try {
      const response = await api.post<{ token: string; token_meta: TokenMeta }>('/user/tokens', {
        name,
        scopes: selectedScopes(),
        expires_in_days: expiresDays(),
      })
      setCreatedToken(response.token)
      setCreateOpen(false)
      setRevealOpen(true)
      await loadTokens()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setCreating(false)
    }
  }

  async function loadTokens(): Promise<void> {
    try {
      const response = await api.get<{ items: TokenMeta[] }>('/user/tokens')
      setTokens(response.items ?? [])
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  }

  async function copyToken(): Promise<void> {
    try {
      await navigator.clipboard.writeText(createdToken())
      ui.notify(t('apiAccess.tokenCopied'), 'success')
    } catch {
      ui.notify(t('apiAccess.createdWarning'), 'info')
    }
  }

  function closeReveal(): void {
    setRevealOpen(false)
    setCreatedToken('')
  }

  function openRename(token: TokenMeta): void {
    setRenameTarget(token)
    setRenameName(token.name)
    setRenameOpen(true)
  }

  async function submitRename(): Promise<void> {
    if (!renameTarget()) return
    const name = renameName().trim()
    if (!name) return
    setRenameBusy(true)
    try {
      await api.patch<TokenMeta>(`/user/tokens/${renameTarget()!.id}`, { name })
      ui.notify(t('apiAccess.renamed'), 'success')
      setRenameOpen(false)
      await loadTokens()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setRenameBusy(false)
    }
  }

  function openRevoke(token: TokenMeta): void {
    setRevokeTarget(token)
    setRevokeOpen(true)
  }

  async function confirmRevoke(): Promise<void> {
    if (!revokeTarget()) return
    setRevokeBusy(true)
    try {
      await api.delete(`/user/tokens/${revokeTarget()!.id}`)
      ui.notify(t('apiAccess.revoked'), 'success')
      setRevokeOpen(false)
      setRevokeTarget(null)
      await loadTokens()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setRevokeBusy(false)
    }
  }

  onMount(() => {
    void load()
  })

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="d-flex flex-wrap align-end justify-space-between ga-3">
        <div>
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('apiAccess.title')}</h1>
          <p class="text-body-2 text-medium-emphasis mt-1">{t('dashboard.apiAccessHelp')}</p>
        </div>
        <Button variant="tonal" rounded="pill" appendIcon={mdiOpenInNew} to="/docs">
          {t('apiAccess.docsLink')}
        </Button>
      </div>

      <Show when={!loading()} fallback={<StatePanel kind="loading" body={t('app.loading')} />}>
        <Show
          when={!error()}
          fallback={<StatePanel kind="error" body={error()} showRetry onRetry={() => void load()} />}
        >
          <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
            <div class="d-flex flex-wrap align-center justify-space-between ga-3">
              <div class="d-flex align-center ga-3">
                <Icon icon={mdiApi} size={26} color={accessEnabled() ? 'success' : 'warning'} />
                <div>
                  <div class="font-weight-bold">
                    {accessEnabled() ? t('apiAccess.enabled') : t('apiAccess.disabled')}
                  </div>
                  <Show when={!accessEnabled()}>
                    <div class="text-body-2 text-medium-emphasis mt-1">{t('apiAccess.disabledHelp')}</div>
                  </Show>
                </div>
              </div>
              <Button
                color="primary"
                rounded="pill"
                prependIcon={mdiPlus}
                disabled={!accessEnabled()}
                onClick={openCreate}
              >
                {t('apiAccess.createToken')}
              </Button>
            </div>
            <p class="text-caption text-medium-emphasis mt-3">{t('apiAccess.limitNote')}</p>
          </Card>

          <Show when={tokens().length} fallback={<StatePanel kind="empty" body={t('apiAccess.noTokens')} />}>
            <div class="d-flex flex-column ga-2">
              <For each={tokens()}>
                {(token) => (
                  <Card class="fx-glass rounded-xl pa-4">
                    <div class="d-flex flex-wrap align-start justify-space-between ga-3">
                      <div class="min-w-0">
                        <div class="d-flex flex-wrap align-center ga-2">
                          <span class="font-weight-bold">{token.name}</span>
                          <Chip size="x-small" color={statusColor(token.status)} variant="tonal">
                            {statusLabel(token.status)}
                          </Chip>
                          <code class="fx-token-prefix">{token.prefix}…</code>
                        </div>
                        <div class="d-flex flex-wrap ga-1 mt-2">
                          <For each={token.scopes}>
                            {(scope) => (
                              <Chip size="x-small" variant="outlined">
                                {scopeLabel(scope)}
                              </Chip>
                            )}
                          </For>
                        </div>
                        <div class="fx-token-meta text-caption text-medium-emphasis mt-2 d-flex flex-wrap ga-3">
                          <span>
                            {t('apiAccess.createdAt')}: {formatDateTime(token.created_at, prefs.locale)}
                          </span>
                          <span>
                            {t('apiAccess.expiresAt')}: {formatDateTime(token.expires_at, prefs.locale)}
                          </span>
                          <span>
                            {t('apiAccess.lastUsed')}:{' '}
                            {token.last_used_at
                              ? formatDateTime(token.last_used_at, prefs.locale)
                              : t('apiAccess.never')}
                          </span>
                        </div>
                      </div>
                      <div class="fx-token-actions d-flex flex-wrap ga-1">
                        <Show when={token.status === 'active'}>
                          <Button
                            variant="tonal"
                            size="small"
                            rounded="pill"
                            prependIcon={mdiPencil}
                            onClick={() => openRename(token)}
                          >
                            {t('apiAccess.rename')}
                          </Button>
                        </Show>
                        <Show when={token.status === 'active'}>
                          <Button
                            variant="tonal"
                            color="error"
                            size="small"
                            rounded="pill"
                            prependIcon={mdiDelete}
                            onClick={() => openRevoke(token)}
                          >
                            {t('apiAccess.revoke')}
                          </Button>
                        </Show>
                      </div>
                    </div>
                  </Card>
                )}
              </For>
            </div>
          </Show>
        </Show>
      </Show>

      <Dialog open={createOpen()} onOpenChange={setCreateOpen} maxWidth={560}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <h2 class="text-h6 mb-4">{t('apiAccess.createToken')}</h2>
          <div class="d-flex flex-column ga-4">
            <TextField
              value={tokenName()}
              onValueChange={setTokenName}
              label={t('apiAccess.tokenName')}
              maxlength={50}
            />
            <div>
              <div class="text-subtitle-2 mb-2">{t('apiAccess.scopes')}</div>
              <div class="d-flex flex-column ga-1">
                <For each={scopeOptions}>
                  {(opt) => (
                    <Checkbox
                      checked={selectedScopes().includes(opt.value)}
                      onChange={(checked) => toggleScope(opt.value, checked)}
                      value={opt.value}
                      label={t(opt.key)}
                      hideDetails
                      density="compact"
                      color="primary"
                    />
                  )}
                </For>
              </div>
              <div class="text-caption text-medium-emphasis mt-2">{t('apiAccess.scopesHint')}</div>
            </div>
            <Select
              value={expiresDays()}
              items={expiresOptions()}
              label={t('apiAccess.expires')}
              onChange={(value) => setExpiresDays(value as 30 | 90 | 365)}
            />
          </div>
          <div class="d-flex justify-end ga-2 mt-5">
            <Button variant="text" onClick={() => setCreateOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={creating()} prependIcon={mdiPlus} onClick={() => void createToken()}>
              {t('apiAccess.create')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog
        open={revealOpen()}
        onOpenChange={(open) => {
          if (open) setRevealOpen(true)
          else closeReveal()
        }}
        maxWidth={560}
        persistent
      >
        <Card class="fx-glass-strong pa-5" disableRipple>
          <div class="d-flex align-center ga-2 mb-2">
            <Icon icon={mdiCheck} color="success" />
            <h2 class="text-h6">{t('apiAccess.createdTitle')}</h2>
          </div>
          <Alert type="warning" variant="tonal" density="compact" class="mb-4">
            {t('apiAccess.createdWarning')}
          </Alert>
          <div class="fx-token-reveal pa-3 rounded-lg mb-4">
            <code class="fx-token-code">{createdToken()}</code>
          </div>
          <div class="d-flex flex-wrap justify-end ga-2">
            <Button variant="tonal" prependIcon={mdiContentCopy} onClick={() => void copyToken()}>
              {t('apiAccess.copyToken')}
            </Button>
            <Button color="primary" prependIcon={mdiClose} onClick={closeReveal}>
              {t('common.close')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={renameOpen()} onOpenChange={setRenameOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <h2 class="text-h6 mb-4">{t('apiAccess.rename')}</h2>
          <TextField
            value={renameName()}
            onValueChange={setRenameName}
            label={t('apiAccess.renamePrompt')}
            maxlength={50}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void submitRename()
            }}
          />
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setRenameOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={renameBusy()} onClick={() => void submitRename()}>
              {t('common.save')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={revokeOpen()} onOpenChange={setRevokeOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <p class="text-body-1">
            {revokeTarget() ? t('apiAccess.revokeConfirm', { name: revokeTarget()!.name }) : ''}
          </p>
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setRevokeOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="error" loading={revokeBusy()} onClick={() => void confirmRevoke()}>
              {t('apiAccess.revoke')}
            </Button>
          </div>
        </Card>
      </Dialog>
    </div>
  )
}
