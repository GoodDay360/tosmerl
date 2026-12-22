<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { mdiArrowLeft, mdiDelete, mdiEye, mdiRefresh } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import type { AdminApiControl, AdminToken } from '@/lib/types'

interface PagedResponse<T> {
  items: T[]
  page?: number
  limit?: number
  has_more?: boolean
}

const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const ui = useUiStore()

const loading = ref(true)
const error = ref('')
const items = ref<AdminApiControl[]>([])
const search = ref('')
const toggling = ref<string | null>(null)
const page = ref(1)
const hasMore = ref(false)
const loadingMore = ref(false)

const tokensOpen = ref(false)
const tokensTarget = ref<AdminApiControl | null>(null)
const tokensLoading = ref(false)
const tokensError = ref('')
const tokens = ref<AdminToken[]>([])
const revokeBusy = ref<string | null>(null)

const confirmOpen = ref(false)
const confirmTarget = ref<AdminToken | null>(null)
const confirmBusy = ref(false)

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
    loading.value = true
    page.value = 1
  } else {
    loadingMore.value = true
  }
  error.value = ''
  try {
    const pageNumber = reset ? 1 : page.value + 1
    const query: Record<string, string | number> = { page: pageNumber, limit: 50 }
    if (search.value.trim()) query.query = search.value.trim()
    const response = await api.get<PagedResponse<AdminApiControl>>('/admin/api-controls', query)
    const nextItems = response.items ?? []
    items.value = reset ? nextItems : [...items.value, ...nextItems]
    page.value = response.page ?? pageNumber
    hasMore.value = Boolean(response.has_more)
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
    loadingMore.value = false
  }
}

async function toggleAccess(item: AdminApiControl): Promise<void> {
  const next = !item.api_access_enabled
  toggling.value = item.user_id
  try {
    await api.put(`/admin/users/${item.user_id}/api-access`, { enabled: next })
    item.api_access_enabled = next
    ui.notify(t('admin.api.accessUpdated'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    toggling.value = null
  }
}

async function openTokens(item: AdminApiControl): Promise<void> {
  tokensTarget.value = item
  tokens.value = []
  tokensOpen.value = true
  tokensLoading.value = true
  tokensError.value = ''
  try {
    const response = await api.get<{ items: AdminToken[] }>(`/admin/users/${item.user_id}/tokens`)
    tokens.value = response.items ?? []
  } catch (err) {
    tokensError.value = translateError(t, err)
  } finally {
    tokensLoading.value = false
  }
}

function askRevoke(token: AdminToken): void {
  confirmTarget.value = token
  confirmOpen.value = true
}

async function revokeToken(): Promise<void> {
  if (!confirmTarget.value) return
  confirmBusy.value = true
  revokeBusy.value = confirmTarget.value.id
  try {
    await api.delete(`/admin/tokens/${confirmTarget.value.id}`)
    ui.notify(t('admin.api.revoked'), 'success')
    confirmOpen.value = false
    tokens.value = tokens.value.map((tk) =>
      tk.id === confirmTarget.value?.id ? { ...tk, status: 'revoked', revoked_at: new Date().toISOString() } : tk,
    )
    await load(true)
    if (tokensTarget.value) {
      const target = items.value.find((i) => i.user_id === tokensTarget.value?.user_id)
      if (target) await openTokens(target)
    }
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    confirmBusy.value = false
    revokeBusy.value = null
    confirmTarget.value = null
  }
}

onMounted(() => void load(true))
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="fx-page-header d-flex flex-wrap align-start justify-space-between ga-3">
      <div class="fx-page-heading d-flex align-start ga-2">
        <v-btn variant="text" :icon="mdiArrowLeft" to="/admin" :aria-label="t('admin.backToAdmin')" />
        <div class="min-w-0">
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('admin.api.title') }}</h1>
          <p class="text-body-2 text-medium-emphasis mt-1">{{ t('admin.api.intro') }}</p>
        </div>
      </div>
      <v-btn class="fx-page-action" variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="load(true)">{{
        t('common.refresh')
      }}</v-btn>
    </div>

    <div class="d-flex flex-wrap align-center ga-2">
      <v-text-field
        v-model="search"
        :label="t('admin.user.search')"
        hide-details
        density="compact"
        class="fx-admin-search"
        @keyup.enter="load(true)"
      />
    </div>

    <StatePanel v-if="loading" kind="loading" :body="t('app.loading')" />
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="load(true)" />
    <StatePanel v-else-if="!items.length" kind="empty" :body="t('admin.api.noUsers')" />
    <template v-else>
      <v-card class="fx-glass overflow-x-auto fx-desktop-table" elevation="0">
        <v-table class="bg-transparent fx-admin-table">
          <thead>
            <tr>
              <th>{{ t('admin.api.user') }}</th>
              <th>{{ t('admin.api.access') }}</th>
              <th>{{ t('admin.api.activeTokens') }}</th>
              <th>{{ t('admin.api.totalRequests') }}</th>
              <th>{{ t('admin.api.lastUsed') }}</th>
              <th>{{ t('common.actions') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in items" :key="item.user_id">
              <td class="font-weight-bold">{{ item.username }}</td>
              <td>
                <v-switch
                  :model-value="item.api_access_enabled"
                  :loading="toggling === item.user_id"
                  :aria-label="t('admin.api.toggleLabel', { username: item.username })"
                  :label="item.api_access_enabled ? t('common.enabled') : t('common.disabled')"
                  color="primary"
                  hide-details
                  inset
                  @update:model-value="toggleAccess(item)"
                />
              </td>
              <td>{{ item.active_tokens }}</td>
              <td>{{ item.total_requests }}</td>
              <td class="text-caption">
                {{ item.last_used_at ? formatDateTime(item.last_used_at, prefs.locale) : t('apiAccess.never') }}
              </td>
              <td>
                <v-btn size="small" variant="tonal" rounded="pill" :prepend-icon="mdiEye" @click="openTokens(item)">
                  {{ t('admin.api.viewTokens') }}
                </v-btn>
              </td>
            </tr>
          </tbody>
        </v-table>
      </v-card>
      <div class="fx-mobile-list d-flex flex-column ga-3">
        <div v-for="item in items" :key="`m-${item.user_id}`" class="fx-mobile-card fx-glass pa-4">
          <div class="d-flex flex-wrap align-center justify-space-between ga-2">
            <span class="font-weight-bold text-break">{{ item.username }}</span>
            <v-switch
              :model-value="item.api_access_enabled"
              :loading="toggling === item.user_id"
              :aria-label="t('admin.api.toggleLabel', { username: item.username })"
              :label="item.api_access_enabled ? t('common.enabled') : t('common.disabled')"
              color="primary"
              hide-details
              density="compact"
              inset
              @update:model-value="toggleAccess(item)"
            />
          </div>
          <div class="fx-mobile-meta">
            <div>
              <span>{{ t('admin.api.activeTokens') }}</span>
              <strong>{{ item.active_tokens }}</strong>
            </div>
            <div>
              <span>{{ t('admin.api.totalRequests') }}</span>
              <strong>{{ item.total_requests }}</strong>
            </div>
            <div>
              <span>{{ t('admin.api.lastUsed') }}</span>
              <strong>{{
                item.last_used_at ? formatDateTime(item.last_used_at, prefs.locale) : t('apiAccess.never')
              }}</strong>
            </div>
          </div>
          <v-btn
            class="mt-3"
            block
            size="small"
            variant="tonal"
            rounded="pill"
            :prepend-icon="mdiEye"
            @click="openTokens(item)"
          >
            {{ t('admin.api.viewTokens') }}
          </v-btn>
        </div>
      </div>
    </template>
    <div v-if="hasMore && !loading" class="d-flex justify-center">
      <v-btn variant="tonal" rounded="pill" :loading="loadingMore" @click="load(false)">
        {{ loadingMore ? t('common.loadingMore') : t('common.loadMore') }}
      </v-btn>
    </div>

    <v-dialog v-model="tokensOpen" max-width="760">
      <v-card class="fx-glass-strong pa-5">
        <div class="d-flex align-center justify-space-between ga-3 mb-4">
          <h2 class="text-h6">{{ t('admin.api.tokens') }} · {{ tokensTarget?.username }}</h2>
          <v-btn variant="text" :icon="'$close'" :aria-label="t('common.close')" @click="tokensOpen = false" />
        </div>
        <StatePanel v-if="tokensLoading" kind="loading" :body="t('app.loading')" />
        <StatePanel v-else-if="tokensError" kind="error" :body="tokensError" />
        <StatePanel v-else-if="!tokens.length" kind="empty" :body="t('admin.api.noTokens')" />
        <div v-else class="d-flex flex-column ga-2">
          <v-card v-for="token in tokens" :key="token.id" class="fx-token-row pa-3" elevation="0">
            <div class="d-flex flex-wrap align-center justify-space-between ga-2">
              <div class="min-w-0">
                <div class="d-flex flex-wrap align-center ga-2">
                  <span class="font-weight-bold">{{ token.name }}</span>
                  <v-chip size="x-small" variant="tonal" :color="statusColor(token.status ?? 'active')">
                    {{ statusLabel(token.status ?? 'active') }}
                  </v-chip>
                  <code>{{ token.prefix }}…</code>
                </div>
                <div class="text-caption text-medium-emphasis mt-1">
                  {{ token.request_count ?? 0 }} {{ t('admin.api.totalRequests') }} · {{ t('admin.api.lastUsed') }}:
                  {{ token.last_used_at ? formatDateTime(token.last_used_at, prefs.locale) : t('apiAccess.never') }}
                </div>
              </div>
              <v-btn
                v-if="token.status === 'active'"
                size="small"
                variant="tonal"
                color="error"
                rounded="pill"
                :prepend-icon="mdiDelete"
                :loading="revokeBusy === token.id"
                @click="askRevoke(token)"
              >
                {{ t('admin.api.revoke') }}
              </v-btn>
            </div>
          </v-card>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="confirmOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <p class="text-body-1">{{ confirmTarget ? t('admin.api.revokeConfirm', { name: confirmTarget.name }) : '' }}</p>
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="confirmOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="error" :loading="confirmBusy" @click="revokeToken">{{ t('admin.api.revoke') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>
  </div>
</template>

<style scoped>
.fx-admin-search {
  min-width: 220px;
  max-width: 360px;
  flex: 1 1 220px;
}
.fx-token-row {
  background: rgba(var(--v-theme-surface), 0.55);
  border: 1px solid rgba(var(--v-theme-overlay0), 0.22);
  border-radius: 14px;
}
code {
  font-size: 0.8rem;
  color: rgb(var(--v-theme-subtext0));
}
.fx-page-heading {
  flex: 1 1 260px;
  min-width: 0;
}
.fx-page-heading .v-btn {
  flex: 0 0 auto;
}
.fx-mobile-list {
  display: none;
}
.fx-mobile-card {
  border-radius: 14px;
  min-width: 0;
}
.fx-mobile-meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 12px;
  font-size: 0.78rem;
}
.fx-mobile-meta > div {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 4px 8px;
  min-width: 0;
}
.fx-mobile-meta span {
  color: rgb(var(--v-theme-subtext0));
  flex: 0 0 auto;
}
.fx-mobile-meta strong {
  font-weight: 600;
  color: rgb(var(--v-theme-text));
  min-width: 0;
  overflow-wrap: anywhere;
}
.fx-admin-table :deep(table) {
  min-width: 760px;
}
@media (max-width: 599px) {
  .fx-desktop-table {
    display: none !important;
  }
  .fx-mobile-list {
    display: flex;
  }
  .fx-admin-search {
    flex: 1 1 100%;
    min-width: 0;
    max-width: none;
    width: 100%;
  }
  .fx-page-header {
    align-items: stretch !important;
  }
  .fx-page-heading {
    flex: 1 1 100%;
  }
  .fx-page-action {
    width: 100%;
  }
}
</style>
