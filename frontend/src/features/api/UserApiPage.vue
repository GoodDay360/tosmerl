<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { mdiApi, mdiCheck, mdiClose, mdiContentCopy, mdiDelete, mdiOpenInNew, mdiPencil, mdiPlus } from '@mdi/js'
import { useTypedI18n, type MessageKey } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import type { TokenMeta } from '@/lib/types'

interface ScopeOption {
  value: string
  key: MessageKey
}

const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const ui = useUiStore()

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

const loading = ref(true)
const error = ref('')
const accessEnabled = ref(false)
const tokens = ref<TokenMeta[]>([])

const createOpen = ref(false)
const tokenName = ref('')
const selectedScopes = ref<string[]>(readOnlyScopes.slice())
const expiresDays = ref<30 | 90 | 365>(90)
const creating = ref(false)

const revealOpen = ref(false)
const createdToken = ref('')

const renameOpen = ref(false)
const renameTarget = ref<TokenMeta | null>(null)
const renameName = ref('')
const renameBusy = ref(false)

const revokeOpen = ref(false)
const revokeTarget = ref<TokenMeta | null>(null)
const revokeBusy = ref(false)

const expiresOptions = computed(() => [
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

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    const [access, tokenList] = await Promise.all([
      api.get<{ enabled: boolean }>('/user/api-access'),
      api.get<{ items: TokenMeta[] }>('/user/tokens'),
    ])
    accessEnabled.value = Boolean(access.enabled)
    tokens.value = tokenList.items ?? []
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}

function openCreate(): void {
  tokenName.value = ''
  selectedScopes.value = readOnlyScopes.slice()
  expiresDays.value = 90
  createOpen.value = true
}

async function createToken(): Promise<void> {
  const name = tokenName.value.trim()
  if (!name) {
    ui.notify(t('apiAccess.tokenNameRequired'), 'error')
    return
  }
  creating.value = true
  try {
    const response = await api.post<{ token: string; token_meta: TokenMeta }>('/user/tokens', {
      name,
      scopes: selectedScopes.value,
      expires_in_days: expiresDays.value,
    })
    createdToken.value = response.token
    createOpen.value = false
    revealOpen.value = true
    await loadTokens()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    creating.value = false
  }
}

async function loadTokens(): Promise<void> {
  try {
    const response = await api.get<{ items: TokenMeta[] }>('/user/tokens')
    tokens.value = response.items ?? []
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  }
}

async function copyToken(): Promise<void> {
  try {
    await navigator.clipboard.writeText(createdToken.value)
    ui.notify(t('apiAccess.tokenCopied'), 'success')
  } catch {
    ui.notify(t('apiAccess.createdWarning'), 'info')
  }
}

function closeReveal(): void {
  revealOpen.value = false
  createdToken.value = ''
}

function openRename(token: TokenMeta): void {
  renameTarget.value = token
  renameName.value = token.name
  renameOpen.value = true
}

async function submitRename(): Promise<void> {
  if (!renameTarget.value) return
  const name = renameName.value.trim()
  if (!name) return
  renameBusy.value = true
  try {
    await api.patch<TokenMeta>(`/user/tokens/${renameTarget.value.id}`, { name })
    ui.notify(t('apiAccess.renamed'), 'success')
    renameOpen.value = false
    await loadTokens()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    renameBusy.value = false
  }
}

function openRevoke(token: TokenMeta): void {
  revokeTarget.value = token
  revokeOpen.value = true
}

async function confirmRevoke(): Promise<void> {
  if (!revokeTarget.value) return
  revokeBusy.value = true
  try {
    await api.delete(`/user/tokens/${revokeTarget.value.id}`)
    ui.notify(t('apiAccess.revoked'), 'success')
    revokeOpen.value = false
    revokeTarget.value = null
    await loadTokens()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    revokeBusy.value = false
  }
}

onMounted(() => void load())
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="d-flex flex-wrap align-end justify-space-between ga-3">
      <div>
        <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('apiAccess.title') }}</h1>
        <p class="text-body-2 text-medium-emphasis mt-1">{{ t('dashboard.apiAccessHelp') }}</p>
      </div>
      <v-btn variant="tonal" rounded="pill" :append-icon="mdiOpenInNew" to="/docs">{{ t('apiAccess.docsLink') }}</v-btn>
    </div>

    <StatePanel v-if="loading" kind="loading" :body="t('app.loading')" />
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="load" />

    <template v-else>
      <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
        <div class="d-flex flex-wrap align-center justify-space-between ga-3">
          <div class="d-flex align-center ga-3">
            <v-icon :icon="mdiApi" size="26" :color="accessEnabled ? 'success' : 'warning'" />
            <div>
              <div class="font-weight-bold">{{ accessEnabled ? t('apiAccess.enabled') : t('apiAccess.disabled') }}</div>
              <div v-if="!accessEnabled" class="text-body-2 text-medium-emphasis mt-1">
                {{ t('apiAccess.disabledHelp') }}
              </div>
            </div>
          </div>
          <v-btn color="primary" rounded="pill" :prepend-icon="mdiPlus" :disabled="!accessEnabled" @click="openCreate">
            {{ t('apiAccess.createToken') }}
          </v-btn>
        </div>
        <p class="text-caption text-medium-emphasis mt-3">{{ t('apiAccess.limitNote') }}</p>
      </v-card>

      <StatePanel v-if="!tokens.length" kind="empty" :body="t('apiAccess.noTokens')" />

      <div v-else class="d-flex flex-column ga-2">
        <v-card v-for="token in tokens" :key="token.id" class="fx-glass rounded-xl pa-4" elevation="0">
          <div class="d-flex flex-wrap align-start justify-space-between ga-3">
            <div class="min-w-0">
              <div class="d-flex flex-wrap align-center ga-2">
                <span class="font-weight-bold">{{ token.name }}</span>
                <v-chip size="x-small" :color="statusColor(token.status)" variant="tonal">{{
                  statusLabel(token.status)
                }}</v-chip>
                <code class="fx-token-prefix">{{ token.prefix }}…</code>
              </div>
              <div class="d-flex flex-wrap ga-1 mt-2">
                <v-chip v-for="scope in token.scopes" :key="scope" size="x-small" variant="outlined">{{
                  scopeLabel(scope)
                }}</v-chip>
              </div>
              <div class="fx-token-meta text-caption text-medium-emphasis mt-2 d-flex flex-wrap ga-3">
                <span>{{ t('apiAccess.createdAt') }}: {{ formatDateTime(token.created_at, prefs.locale) }}</span>
                <span>{{ t('apiAccess.expiresAt') }}: {{ formatDateTime(token.expires_at, prefs.locale) }}</span>
                <span
                  >{{ t('apiAccess.lastUsed') }}:
                  {{
                    token.last_used_at ? formatDateTime(token.last_used_at, prefs.locale) : t('apiAccess.never')
                  }}</span
                >
              </div>
            </div>
            <div class="fx-token-actions d-flex flex-wrap ga-1">
              <v-btn
                v-if="token.status === 'active'"
                variant="tonal"
                size="small"
                rounded="pill"
                :prepend-icon="mdiPencil"
                @click="openRename(token)"
              >
                {{ t('apiAccess.rename') }}
              </v-btn>
              <v-btn
                v-if="token.status === 'active'"
                variant="tonal"
                color="error"
                size="small"
                rounded="pill"
                :prepend-icon="mdiDelete"
                @click="openRevoke(token)"
              >
                {{ t('apiAccess.revoke') }}
              </v-btn>
            </div>
          </div>
        </v-card>
      </div>
    </template>

    <v-dialog v-model="createOpen" max-width="560">
      <v-card class="fx-glass-strong pa-5">
        <h2 class="text-h6 mb-4">{{ t('apiAccess.createToken') }}</h2>
        <div class="d-flex flex-column ga-4">
          <v-text-field v-model="tokenName" :label="t('apiAccess.tokenName')" maxlength="50" />
          <div>
            <div class="text-subtitle-2 mb-2">{{ t('apiAccess.scopes') }}</div>
            <div class="d-flex flex-column ga-1">
              <v-checkbox
                v-for="opt in scopeOptions"
                :key="opt.value"
                v-model="selectedScopes"
                :value="opt.value"
                :label="t(opt.key)"
                hide-details
                density="compact"
                color="primary"
              />
            </div>
            <div class="text-caption text-medium-emphasis mt-2">{{ t('apiAccess.scopesHint') }}</div>
          </div>
          <v-select v-model="expiresDays" :items="expiresOptions" :label="t('apiAccess.expires')" />
        </div>
        <div class="d-flex justify-end ga-2 mt-5">
          <v-btn variant="text" @click="createOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="creating" :prepend-icon="mdiPlus" @click="createToken">{{
            t('apiAccess.create')
          }}</v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="revealOpen" max-width="560" persistent>
      <v-card class="fx-glass-strong pa-5">
        <div class="d-flex align-center ga-2 mb-2">
          <v-icon :icon="mdiCheck" color="success" />
          <h2 class="text-h6">{{ t('apiAccess.createdTitle') }}</h2>
        </div>
        <v-alert type="warning" variant="tonal" density="compact" class="mb-4">{{
          t('apiAccess.createdWarning')
        }}</v-alert>
        <div class="fx-token-reveal pa-3 rounded-lg mb-4">
          <code class="fx-token-code">{{ createdToken }}</code>
        </div>
        <div class="d-flex flex-wrap justify-end ga-2">
          <v-btn variant="tonal" :prepend-icon="mdiContentCopy" @click="copyToken">{{
            t('apiAccess.copyToken')
          }}</v-btn>
          <v-btn color="primary" :prepend-icon="mdiClose" @click="closeReveal">{{ t('common.close') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="renameOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <h2 class="text-h6 mb-4">{{ t('apiAccess.rename') }}</h2>
        <v-text-field
          v-model="renameName"
          :label="t('apiAccess.renamePrompt')"
          maxlength="50"
          @keyup.enter="submitRename"
        />
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="renameOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="renameBusy" @click="submitRename">{{ t('common.save') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="revokeOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <p class="text-body-1">{{ revokeTarget ? t('apiAccess.revokeConfirm', { name: revokeTarget.name }) : '' }}</p>
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="revokeOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="error" :loading="revokeBusy" @click="confirmRevoke">{{ t('apiAccess.revoke') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>
  </div>
</template>

<style scoped>
.fx-token-prefix {
  font-size: 12px;
  color: rgb(var(--v-theme-subtext0));
  padding: 2px 6px;
  border-radius: 6px;
  background: rgba(var(--v-theme-surface0), 0.6);
}
.fx-token-reveal {
  background: rgba(var(--v-theme-crust), 0.65);
  border: 1px solid rgba(var(--v-theme-primary), 0.35);
  overflow-x: auto;
}
.fx-token-code {
  font-size: 13px;
  word-break: break-all;
  user-select: all;
}
@media (max-width: 599px) {
  .fx-token-meta {
    flex-direction: column;
    gap: 2px !important;
    font-size: 0.72rem;
    line-height: 1.5;
  }
  .fx-token-actions {
    width: 100%;
  }
  .fx-token-actions .v-btn {
    flex: 1 1 0;
  }
}
</style>
