<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import {
  mdiAccountPlus,
  mdiApi,
  mdiDelete,
  mdiKey,
  mdiLockReset,
  mdiPencil,
  mdiPlus,
  mdiRefresh,
  mdiServer,
} from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime, formatNumber } from '@/lib/intl'
import { adminMappingProviders } from '@/lib/endpoints'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import type { AdminProvider, AdminStats, AdminUser, AuditLog, Mapping } from '@/lib/types'

type AdminTab = 'users' | 'providers' | 'mappings' | 'stats' | 'audit'

interface PagedResponse<T> {
  items: T[]
  page?: number
  limit?: number
  has_more?: boolean
}

const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const ui = useUiStore()

const tab = ref<AdminTab>('users')

const tabOptions = computed(() => [
  { value: 'users', title: t('admin.users') },
  { value: 'providers', title: t('admin.providers.title') },
  { value: 'mappings', title: t('admin.mappings.title') },
  { value: 'stats', title: t('admin.stats.title') },
  { value: 'audit', title: t('admin.audit.title') },
])

const usersLoading = ref(false)
const usersError = ref('')
const users = ref<AdminUser[]>([])
const userSearch = ref('')
const usersPage = ref(1)
const usersHasMore = ref(false)
const usersLoadingMore = ref(false)

const providersLoading = ref(false)
const providersError = ref('')
const providers = ref<AdminProvider[]>([])
const providerDrafts = ref<
  Record<string, { enabled: boolean; priority: number; base_url: string; rights_source: string }>
>({})
const providerSaving = ref<string | null>(null)

const mappingsLoading = ref(false)
const mappingsError = ref('')
const mappings = ref<Mapping[]>([])
const mappingsVisible = ref(25)
const visibleMappings = computed(() => mappings.value.slice(0, mappingsVisible.value))

const statsLoading = ref(false)
const statsError = ref('')
const stats = ref<AdminStats | null>(null)

const auditLoading = ref(false)
const auditError = ref('')
const auditLogs = ref<AuditLog[]>([])
const auditVisible = ref(25)
const visibleAuditLogs = computed(() => auditLogs.value.slice(0, auditVisible.value))
const auditAction = ref('')

const confirmOpen = ref(false)
const confirmMessage = ref('')
const confirmAction = ref<(() => Promise<void>) | null>(null)

const userDialogOpen = ref(false)
const userDialogMode = ref<'create' | 'edit'>('create')
const userDialogTarget = ref<AdminUser | null>(null)
const userForm = ref({ username: '', role: 'user' as 'user' | 'admin', password: '', disabled: false })
const userBusy = ref(false)

const resetOpen = ref(false)
const resetTarget = ref<AdminUser | null>(null)
const resetPasswordValue = ref('')
const resetBusy = ref(false)

const mappingDialogOpen = ref(false)
const mappingDialogMode = ref<'create' | 'edit'>('create')
const mappingEditId = ref<string | null>(null)
const mappingActiveBusy = ref<string | null>(null)
const mappingForm = ref({
  provider_id: '',
  title_ref: '',
  type: 'movie' as 'movie' | 'tv' | 'anime',
  video_id: '',
  url: '',
  rights_source: '',
  rights_url: '',
  label: '',
  is_trailer: false,
  active: true,
  season: '' as string | number,
  episode: '' as string | number,
})
const mappingBusy = ref(false)

const mappingProviders = computed(() => adminMappingProviders(providers.value))
const activeAdminCount = computed(() => users.value.filter((u) => u.role === 'admin' && !u.disabled_at).length)
const lastAdminWarning = computed(() => activeAdminCount.value <= 1)

const statsCards = computed(() => {
  const s = stats.value
  if (!s) return []
  const usersObj = typeof s.users === 'object' && s.users !== null ? s.users : null
  return [
    { label: t('admin.stats.usersTotal'), value: usersObj?.total ?? (typeof s.users === 'number' ? s.users : 0) },
    { label: t('admin.stats.usersActive'), value: usersObj?.active ?? 0 },
    { label: t('admin.stats.admins'), value: usersObj?.admins ?? 0 },
    { label: t('admin.stats.favoritesTotal'), value: s.favorites_total ?? 0 },
    { label: t('admin.stats.progressTotal'), value: s.progress_total ?? 0 },
    { label: t('admin.stats.activeTokens'), value: s.active_tokens ?? 0 },
    { label: t('admin.stats.apiRequestsToday'), value: s.api_requests_today ?? 0 },
  ]
})

async function loadUsers(reset = true): Promise<void> {
  if (reset) {
    usersLoading.value = true
    usersPage.value = 1
  } else {
    usersLoadingMore.value = true
  }
  usersError.value = ''
  try {
    const pageNumber = reset ? 1 : usersPage.value + 1
    const query: Record<string, string | number> = { page: pageNumber, limit: 50 }
    if (userSearch.value.trim()) query.query = userSearch.value.trim()
    const response = await api.get<PagedResponse<AdminUser>>('/admin/users', query)
    const items = response.items ?? []
    users.value = reset ? items : [...users.value, ...items]
    usersPage.value = response.page ?? pageNumber
    usersHasMore.value = Boolean(response.has_more)
  } catch (err) {
    usersError.value = translateError(t, err)
  } finally {
    usersLoading.value = false
    usersLoadingMore.value = false
  }
}

async function loadProviders(): Promise<void> {
  providersLoading.value = true
  providersError.value = ''
  try {
    const response = await api.get<{ items: AdminProvider[] }>('/admin/providers')
    providers.value = response.items ?? []
    const drafts: Record<string, { enabled: boolean; priority: number; base_url: string; rights_source: string }> = {}
    for (const p of providers.value) {
      drafts[p.id] = {
        enabled: p.enabled,
        priority: p.priority,
        base_url: p.base_url ?? '',
        rights_source: p.rights_source ?? '',
      }
    }
    providerDrafts.value = drafts
  } catch (err) {
    providersError.value = translateError(t, err)
  } finally {
    providersLoading.value = false
  }
}

async function loadMappings(): Promise<void> {
  mappingsLoading.value = true
  mappingsError.value = ''
  try {
    const response = await api.get<PagedResponse<Mapping>>('/admin/provider-mappings', { page: 1, limit: 100 })
    mappings.value = response.items ?? []
    mappingsVisible.value = 25
  } catch (err) {
    mappingsError.value = translateError(t, err)
  } finally {
    mappingsLoading.value = false
  }
}

async function loadStats(): Promise<void> {
  statsLoading.value = true
  statsError.value = ''
  try {
    stats.value = await api.get<AdminStats>('/admin/stats')
  } catch (err) {
    statsError.value = translateError(t, err)
  } finally {
    statsLoading.value = false
  }
}

async function loadAudit(): Promise<void> {
  auditLoading.value = true
  auditError.value = ''
  try {
    const query: Record<string, string | number> = { page: 1, limit: 100 }
    if (auditAction.value.trim()) query.action = auditAction.value.trim()
    const response = await api.get<PagedResponse<AuditLog>>('/admin/audit-logs', query)
    auditLogs.value = response.items ?? []
    auditVisible.value = 25
  } catch (err) {
    auditError.value = translateError(t, err)
  } finally {
    auditLoading.value = false
  }
}

function askConfirm(message: string, action: () => Promise<void>): void {
  confirmMessage.value = message
  confirmAction.value = action
  confirmOpen.value = true
}

async function runConfirm(): Promise<void> {
  confirmOpen.value = false
  const action = confirmAction.value
  confirmAction.value = null
  if (action) await action()
}

function openCreateUser(): void {
  userDialogMode.value = 'create'
  userDialogTarget.value = null
  userForm.value = { username: '', role: 'user', password: '', disabled: false }
  userDialogOpen.value = true
}

function openEditUser(user: AdminUser): void {
  userDialogMode.value = 'edit'
  userDialogTarget.value = user
  userForm.value = { username: user.username, role: user.role, password: '', disabled: Boolean(user.disabled_at) }
  userDialogOpen.value = true
}

async function submitUser(): Promise<void> {
  const username = userForm.value.username.trim()
  if (!username) return
  userBusy.value = true
  try {
    if (userDialogMode.value === 'create') {
      const body: Record<string, unknown> = { username, role: userForm.value.role }
      if (userForm.value.password) body.password = userForm.value.password
      await api.post<AdminUser>('/admin/users', body)
      ui.notify(t('admin.user.created'), 'success')
    } else if (userDialogTarget.value) {
      const body: Record<string, unknown> = {
        username,
        role: userForm.value.role,
        disabled: userForm.value.disabled,
      }
      await api.patch<AdminUser>(`/admin/users/${userDialogTarget.value.id}`, body)
      ui.notify(t('admin.user.updated'), 'success')
    }
    userDialogOpen.value = false
    await loadUsers(true)
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    userBusy.value = false
  }
}

function deleteUser(user: AdminUser): void {
  askConfirm(t('admin.user.deleteConfirm', { username: user.username }), async () => {
    try {
      await api.delete(`/admin/users/${user.id}`)
      ui.notify(t('admin.user.deleted'), 'success')
      await loadUsers(true)
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  })
}

function openResetPassword(user: AdminUser): void {
  resetTarget.value = user
  resetPasswordValue.value = ''
  resetOpen.value = true
}

async function submitResetPassword(): Promise<void> {
  if (!resetTarget.value || !resetPasswordValue.value) return
  resetBusy.value = true
  try {
    await api.put(`/admin/users/${resetTarget.value.id}/password`, { new_password: resetPasswordValue.value })
    ui.notify(t('admin.user.passwordReset'), 'success')
    resetOpen.value = false
    resetPasswordValue.value = ''
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    resetBusy.value = false
  }
}

async function saveProvider(provider: AdminProvider): Promise<void> {
  const draft = providerDrafts.value[provider.id]
  if (!draft) return
  if (draft.enabled && draft.rights_source.trim().length < 3) {
    ui.notify(t('admin.providers.rightsSourceRequired'), 'error')
    return
  }
  providerSaving.value = provider.id
  try {
    const updated = await api.patch<AdminProvider>(`/admin/providers/${provider.id}`, {
      enabled: draft.enabled,
      priority: Number(draft.priority),
      base_url: draft.base_url.trim(),
      rights_source: draft.rights_source.trim(),
    })
    const idx = providers.value.findIndex((p) => p.id === provider.id)
    if (idx >= 0) providers.value[idx] = updated
    providerDrafts.value[provider.id] = {
      enabled: updated.enabled,
      priority: updated.priority,
      base_url: updated.base_url ?? '',
      rights_source: updated.rights_source ?? draft.rights_source,
    }
    ui.notify(t('admin.providers.saved'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    providerSaving.value = null
  }
}

function openCreateMapping(): void {
  const firstProvider = mappingProviders.value[0]?.id ?? ''
  mappingDialogMode.value = 'create'
  mappingEditId.value = null
  mappingForm.value = {
    provider_id: firstProvider,
    title_ref: '',
    type: 'movie',
    video_id: '',
    url: '',
    rights_source: '',
    rights_url: '',
    label: '',
    is_trailer: false,
    active: true,
    season: '',
    episode: '',
  }
  mappingDialogOpen.value = true
}

function openEditMapping(mapping: Mapping): void {
  mappingDialogMode.value = 'edit'
  mappingEditId.value = mapping.id
  mappingForm.value = {
    provider_id: mapping.provider_id,
    title_ref: mapping.title_ref,
    type: mapping.type ?? 'movie',
    video_id: mapping.video_id ?? '',
    url: mapping.url ?? '',
    rights_source: mapping.rights_source ?? '',
    rights_url: mapping.rights_url ?? '',
    label: mapping.label ?? '',
    is_trailer: Boolean(mapping.is_trailer),
    active: Boolean(mapping.active),
    season: mapping.season ?? '',
    episode: mapping.episode ?? '',
  }
  mappingDialogOpen.value = true
}

async function submitMapping(): Promise<void> {
  const form = mappingForm.value
  if (!form.provider_id || !form.title_ref.trim() || !form.video_id.trim() || form.rights_source.trim().length < 3)
    return
  mappingBusy.value = true
  try {
    if (mappingDialogMode.value === 'edit' && mappingEditId.value) {
      const body: Record<string, unknown> = {
        video_id: form.video_id.trim(),
        url: form.url.trim(),
        rights_source: form.rights_source.trim(),
        rights_url: form.rights_url.trim(),
        label: form.label.trim(),
        is_trailer: form.is_trailer,
        active: form.active,
      }
      if (form.type !== 'movie') {
        if (form.season !== '' && form.season !== null) body.season = Number(form.season)
        if (form.episode !== '' && form.episode !== null) body.episode = Number(form.episode)
      }
      const updated = await api.patch<Mapping>(`/admin/provider-mappings/${mappingEditId.value}`, body)
      mappings.value = mappings.value.map((item) => (item.id === updated.id ? updated : item))
      ui.notify(t('admin.mappings.updated'), 'success')
    } else {
      const body: Record<string, unknown> = {
        provider_id: form.provider_id,
        title_ref: form.title_ref.trim(),
        type: form.type,
        video_id: form.video_id.trim(),
        rights_source: form.rights_source.trim(),
        is_trailer: form.is_trailer,
      }
      if (form.url.trim()) body.url = form.url.trim()
      if (form.rights_url.trim()) body.rights_url = form.rights_url.trim()
      if (form.label.trim()) body.label = form.label.trim()
      if (form.type !== 'movie' && !(form.is_trailer && form.season === '' && form.episode === '')) {
        if (form.season !== '' && form.season !== null) body.season = Number(form.season)
        if (form.episode !== '' && form.episode !== null) body.episode = Number(form.episode)
      }
      await api.post<Mapping>('/admin/provider-mappings', body)
      ui.notify(t('admin.mappings.created'), 'success')
    }
    mappingDialogOpen.value = false
    await loadMappings()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    mappingBusy.value = false
  }
}

async function toggleMappingActive(mapping: Mapping): Promise<void> {
  mappingActiveBusy.value = mapping.id
  try {
    const updated = await api.patch<Mapping>(`/admin/provider-mappings/${mapping.id}`, { active: !mapping.active })
    mappings.value = mappings.value.map((item) => (item.id === updated.id ? updated : item))
    ui.notify(t('admin.mappings.updated'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    mappingActiveBusy.value = null
  }
}

function deleteMapping(mapping: Mapping): void {
  askConfirm(t('admin.mappings.deleteConfirm'), async () => {
    try {
      await api.delete(`/admin/provider-mappings/${mapping.id}`)
      ui.notify(t('admin.mappings.deleted'), 'success')
      await loadMappings()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  })
}

function isLastAdmin(user: AdminUser): boolean {
  return user.role === 'admin' && !user.disabled_at && activeAdminCount.value <= 1
}

watch(tab, (value) => {
  if (value === 'users') void loadUsers(true)
  else if (value === 'providers' && !providers.value.length) void loadProviders()
  else if (value === 'mappings') void loadMappings()
  else if (value === 'stats') void loadStats()
  else if (value === 'audit') void loadAudit()
})

watch(providers, () => {
  if (mappingDialogOpen.value && !mappingProviders.value.some((p) => p.id === mappingForm.value.provider_id)) {
    mappingForm.value.provider_id = mappingProviders.value[0]?.id ?? ''
  }
})

onMounted(async () => {
  await Promise.all([loadUsers(true), loadProviders()])
})
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="d-flex flex-wrap align-end justify-space-between ga-3">
      <div>
        <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('admin.title') }}</h1>
        <p class="text-body-2 text-medium-emphasis mt-1">{{ t('admin.title') }}</p>
      </div>
      <div class="d-flex flex-wrap ga-2">
        <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiApi" to="/admin/api">{{
          t('admin.apiControls')
        }}</v-btn>
        <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiServer" to="/admin/simkl">{{
          t('admin.simkl.title')
        }}</v-btn>
      </div>
    </div>

    <v-alert v-if="lastAdminWarning && tab === 'users'" type="warning" variant="tonal" density="compact">
      {{ t('admin.user.lastAdminWarning') }}
    </v-alert>

    <v-card class="fx-glass pa-2 pa-sm-3 fx-tabs-desktop" elevation="0">
      <v-tabs v-model="tab" color="primary" show-arrows>
        <v-tab value="users">{{ t('admin.users') }}</v-tab>
        <v-tab value="providers">{{ t('admin.providers.title') }}</v-tab>
        <v-tab value="mappings">{{ t('admin.mappings.title') }}</v-tab>
        <v-tab value="stats">{{ t('admin.stats.title') }}</v-tab>
        <v-tab value="audit">{{ t('admin.audit.title') }}</v-tab>
      </v-tabs>
    </v-card>
    <v-card class="fx-glass pa-2 fx-tabs-mobile" elevation="0">
      <v-select
        v-model="tab"
        :items="tabOptions"
        hide-details
        density="compact"
        variant="outlined"
        rounded="pill"
        :aria-label="t('admin.title')"
      />
    </v-card>

    <section v-if="tab === 'users'" class="d-flex flex-column ga-4">
      <div class="d-flex flex-wrap align-center justify-space-between ga-3">
        <v-text-field
          v-model="userSearch"
          :label="t('admin.user.search')"
          hide-details
          density="compact"
          class="fx-admin-search"
          @keyup.enter="loadUsers(true)"
        />
        <div class="fx-admin-actions d-flex flex-wrap ga-2">
          <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="loadUsers(true)">{{
            t('common.refresh')
          }}</v-btn>
          <v-btn color="primary" rounded="pill" :prepend-icon="mdiAccountPlus" @click="openCreateUser">{{
            t('admin.user.create')
          }}</v-btn>
        </div>
      </div>

      <StatePanel v-if="usersLoading" kind="loading" :body="t('app.loading')" />
      <StatePanel v-else-if="usersError" kind="error" :body="usersError" show-retry @retry="loadUsers(true)" />
      <StatePanel v-else-if="!users.length" kind="empty" :body="t('admin.user.noUsers')" />
      <template v-else>
        <v-card class="fx-glass overflow-x-auto fx-desktop-table" elevation="0">
          <v-table class="bg-transparent fx-admin-table fx-users-table">
            <thead>
              <tr>
                <th>{{ t('admin.user.username') }}</th>
                <th>{{ t('admin.user.role') }}</th>
                <th>{{ t('common.status') }}</th>
                <th>{{ t('apiAccess.title') }}</th>
                <th>{{ t('admin.api.tokens') }}</th>
                <th>{{ t('admin.user.lastLogin') }}</th>
                <th>{{ t('common.actions') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="user in users" :key="user.id">
                <td class="font-weight-bold">{{ user.username }}</td>
                <td>
                  <v-chip size="x-small" :color="user.role === 'admin' ? 'primary' : 'default'" variant="tonal">
                    {{ user.role === 'admin' ? t('admin.user.roleAdmin') : t('admin.user.roleUser') }}
                  </v-chip>
                </td>
                <td>
                  <v-chip size="x-small" :color="user.disabled_at ? 'error' : 'success'" variant="tonal">
                    {{ user.disabled_at ? t('admin.user.disabled') : t('common.active') }}
                  </v-chip>
                  <div class="text-caption text-medium-emphasis mt-1">
                    {{ user.password_set === false ? t('admin.user.passwordNotSet') : t('admin.user.passwordSet') }}
                  </div>
                </td>
                <td>{{ user.api_access_enabled ? t('admin.user.apiAccessOn') : t('admin.user.apiAccessOff') }}</td>
                <td>{{ user.active_tokens ?? 0 }}</td>
                <td class="text-caption">
                  {{ user.last_login_at ? formatDateTime(user.last_login_at, prefs.locale) : '—' }}
                </td>
                <td>
                  <div class="d-flex flex-wrap ga-1">
                    <v-btn
                      size="small"
                      variant="tonal"
                      rounded="pill"
                      :prepend-icon="mdiPencil"
                      @click="openEditUser(user)"
                    >
                      {{ t('admin.user.edit') }}
                    </v-btn>
                    <v-btn
                      size="small"
                      variant="tonal"
                      rounded="pill"
                      :prepend-icon="mdiLockReset"
                      @click="openResetPassword(user)"
                    >
                      {{ t('admin.user.resetPassword') }}
                    </v-btn>
                    <v-btn
                      size="small"
                      variant="tonal"
                      color="error"
                      rounded="pill"
                      :prepend-icon="mdiDelete"
                      :disabled="isLastAdmin(user)"
                      :title="isLastAdmin(user) ? t('admin.user.lastAdminTooltip') : undefined"
                      @click="deleteUser(user)"
                    >
                      {{ t('admin.user.delete') }}
                    </v-btn>
                  </div>
                </td>
              </tr>
            </tbody>
          </v-table>
        </v-card>
        <div class="fx-mobile-list d-flex flex-column ga-3">
          <div v-for="user in users" :key="`m-${user.id}`" class="fx-mobile-card fx-glass pa-4">
            <div class="d-flex flex-wrap align-center ga-2">
              <span class="font-weight-bold text-break">{{ user.username }}</span>
              <v-chip size="x-small" :color="user.role === 'admin' ? 'primary' : 'default'" variant="tonal">
                {{ user.role === 'admin' ? t('admin.user.roleAdmin') : t('admin.user.roleUser') }}
              </v-chip>
              <v-chip size="x-small" :color="user.disabled_at ? 'error' : 'success'" variant="tonal">
                {{ user.disabled_at ? t('admin.user.disabled') : t('common.active') }}
              </v-chip>
            </div>
            <div class="text-caption text-medium-emphasis mt-1">
              {{ user.password_set === false ? t('admin.user.passwordNotSet') : t('admin.user.passwordSet') }}
            </div>
            <div class="fx-mobile-meta">
              <div>
                <span>{{ t('apiAccess.title') }}</span>
                <strong>{{
                  user.api_access_enabled ? t('admin.user.apiAccessOn') : t('admin.user.apiAccessOff')
                }}</strong>
              </div>
              <div>
                <span>{{ t('admin.api.tokens') }}</span>
                <strong>{{ user.active_tokens ?? 0 }}</strong>
              </div>
              <div>
                <span>{{ t('admin.user.lastLogin') }}</span>
                <strong>{{ user.last_login_at ? formatDateTime(user.last_login_at, prefs.locale) : '—' }}</strong>
              </div>
            </div>
            <div class="d-flex flex-wrap ga-2 mt-3">
              <v-btn size="small" variant="tonal" rounded="pill" :prepend-icon="mdiPencil" @click="openEditUser(user)">
                {{ t('admin.user.edit') }}
              </v-btn>
              <v-btn small variant="tonal" rounded="pill" :prepend-icon="mdiLockReset" @click="openResetPassword(user)">
                {{ t('admin.user.resetPassword') }}
              </v-btn>
              <v-btn
                size="small"
                variant="tonal"
                color="error"
                rounded="pill"
                :prepend-icon="mdiDelete"
                :disabled="isLastAdmin(user)"
                :title="isLastAdmin(user) ? t('admin.user.lastAdminTooltip') : undefined"
                @click="deleteUser(user)"
              >
                {{ t('admin.user.delete') }}
              </v-btn>
            </div>
          </div>
        </div>
      </template>
      <div v-if="usersHasMore && !usersLoading" class="d-flex justify-center">
        <v-btn variant="tonal" rounded="pill" :loading="usersLoadingMore" @click="loadUsers(false)">
          {{ usersLoadingMore ? t('common.loadingMore') : t('common.loadMore') }}
        </v-btn>
      </div>
    </section>

    <section v-else-if="tab === 'providers'" class="d-flex flex-column ga-4">
      <div class="d-flex justify-end">
        <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="loadProviders">{{
          t('common.refresh')
        }}</v-btn>
      </div>
      <StatePanel v-if="providersLoading" kind="loading" :body="t('app.loading')" />
      <StatePanel v-else-if="providersError" kind="error" :body="providersError" show-retry @retry="loadProviders" />
      <StatePanel v-else-if="!providers.length" kind="empty" :body="t('admin.providers.noProviders')" />
      <div v-else class="d-flex flex-column ga-3">
        <v-card v-for="provider in providers" :key="provider.id" class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
          <div class="d-flex flex-wrap align-start justify-space-between ga-3">
            <div class="min-w-0">
              <div class="d-flex flex-wrap align-center ga-2">
                <h2 class="text-subtitle-1 font-weight-bold">{{ provider.name }}</h2>
                <code class="text-caption">{{ provider.id }}</code>
              </div>
              <p v-if="provider.id === 'framextv'" class="text-caption text-medium-emphasis mt-1">
                {{ t('admin.providers.frameXtvNote') }}
              </p>
              <div class="d-flex flex-wrap ga-1 mt-2">
                <v-chip v-for="type in provider.supported_types" :key="type" size="x-small" variant="outlined">{{
                  t(`type.${type}`)
                }}</v-chip>
                <v-chip v-for="origin in provider.allowed_origins" :key="origin" size="x-small" variant="outlined">{{
                  origin
                }}</v-chip>
              </div>
              <div class="d-flex flex-wrap ga-2 mt-2 text-caption text-medium-emphasis">
                <span
                  >{{ t('admin.providers.progress') }}:
                  {{ provider.capabilities.progress ? t('common.yes') : t('common.no') }}</span
                >
                <span
                  >{{ t('admin.providers.seek') }}:
                  {{ provider.capabilities.seek ? t('common.yes') : t('common.no') }}</span
                >
                <span
                  >{{ t('admin.providers.resume') }}:
                  {{ provider.capabilities.resume ? t('common.yes') : t('common.no') }}</span
                >
                <span
                  >{{ t('admin.providers.subtitles') }}:
                  {{ provider.capabilities.subtitles ? t('common.yes') : t('common.no') }}</span
                >
              </div>
            </div>
            <v-switch
              v-if="providerDrafts[provider.id]"
              v-model="providerDrafts[provider.id].enabled"
              :label="t('admin.providers.enabled')"
              color="primary"
              hide-details
              inset
            />
          </div>
          <div
            v-if="providerDrafts[provider.id]"
            class="fx-provider-fields d-flex flex-column flex-md-row flex-wrap align-start ga-3 mt-3"
          >
            <v-text-field
              v-model.number="providerDrafts[provider.id].priority"
              :label="t('admin.providers.priority')"
              type="number"
              density="compact"
              hide-details
              class="fx-priority-field"
            />
            <v-text-field
              v-if="provider.id !== 'personal_library'"
              v-model="providerDrafts[provider.id].base_url"
              :label="t('admin.providers.baseUrl')"
              :placeholder="provider.allowed_origins[0] ?? 'https://…'"
              density="compact"
              hide-details
              class="fx-base-url-field"
            />
            <v-text-field
              v-model="providerDrafts[provider.id].rights_source"
              :label="t('admin.providers.rightsSource')"
              density="compact"
              hide-details
              class="fx-rights-field flex-grow-1"
            />
            <v-btn
              class="fx-provider-save"
              color="primary"
              rounded="pill"
              :loading="providerSaving === provider.id"
              @click="saveProvider(provider)"
            >
              {{ t('admin.providers.save') }}
            </v-btn>
          </div>
        </v-card>
      </div>
    </section>

    <section v-else-if="tab === 'mappings'" class="d-flex flex-column ga-4">
      <div class="fx-admin-actions-row d-flex flex-wrap justify-space-between ga-2">
        <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="loadMappings">{{
          t('common.refresh')
        }}</v-btn>
        <v-btn color="primary" rounded="pill" :prepend-icon="mdiPlus" @click="openCreateMapping">{{
          t('admin.mappings.add')
        }}</v-btn>
      </div>
      <StatePanel v-if="mappingsLoading" kind="loading" :body="t('app.loading')" />
      <StatePanel v-else-if="mappingsError" kind="error" :body="mappingsError" show-retry @retry="loadMappings" />
      <StatePanel v-else-if="!mappings.length" kind="empty" :body="t('admin.mappings.noMappings')" />
      <template v-else>
        <v-card class="fx-glass overflow-x-auto fx-desktop-table" elevation="0">
          <v-table class="bg-transparent fx-admin-table fx-mappings-table">
            <thead>
              <tr>
                <th>{{ t('admin.mappings.provider') }}</th>
                <th>{{ t('admin.mappings.titleRef') }}</th>
                <th>{{ t('common.type') }}</th>
                <th>{{ t('admin.mappings.season') }}/{{ t('admin.mappings.episode') }}</th>
                <th>{{ t('admin.mappings.videoId') }}</th>
                <th>{{ t('admin.mappings.label') }}</th>
                <th>{{ t('admin.mappings.rightsSource') }}</th>
                <th>{{ t('common.status') }}</th>
                <th>{{ t('common.actions') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="mapping in visibleMappings" :key="mapping.id">
                <td>{{ mapping.provider_id }}</td>
                <td>
                  <code>{{ mapping.title_ref }}</code>
                </td>
                <td>{{ mapping.type ? t(`type.${mapping.type}`) : '—' }}</td>
                <td>{{ mapping.season ?? '—' }} / {{ mapping.episode ?? '—' }}</td>
                <td class="text-caption">{{ mapping.video_id }}</td>
                <td class="text-caption">
                  <div>{{ mapping.label || '—' }}</div>
                  <v-chip v-if="mapping.is_trailer" size="x-small" color="warning" variant="tonal" class="mt-1">
                    {{ t('admin.mappings.trailer') }}
                  </v-chip>
                </td>
                <td class="text-caption">{{ mapping.rights_source }}</td>
                <td>
                  <div class="d-flex flex-wrap ga-1">
                    <v-chip size="x-small" :color="mapping.active ? 'success' : 'default'" variant="tonal">
                      {{ mapping.active ? t('common.active') : t('common.inactive') }}
                    </v-chip>
                    <v-chip v-if="mapping.is_trailer" size="x-small" color="warning" variant="outlined">
                      {{ t('admin.mappings.trailer') }}
                    </v-chip>
                  </div>
                </td>
                <td>
                  <div class="d-flex flex-wrap ga-1">
                    <v-btn
                      size="small"
                      variant="tonal"
                      rounded="pill"
                      :prepend-icon="mdiPencil"
                      @click="openEditMapping(mapping)"
                    >
                      {{ t('admin.mappings.edit') }}
                    </v-btn>
                    <v-btn
                      size="small"
                      variant="tonal"
                      rounded="pill"
                      :loading="mappingActiveBusy === mapping.id"
                      @click="toggleMappingActive(mapping)"
                    >
                      {{ mapping.active ? t('admin.mappings.deactivate') : t('admin.mappings.activate') }}
                    </v-btn>
                    <v-btn
                      size="small"
                      variant="tonal"
                      color="error"
                      rounded="pill"
                      :prepend-icon="mdiDelete"
                      @click="deleteMapping(mapping)"
                    >
                      {{ t('common.delete') }}
                    </v-btn>
                  </div>
                </td>
              </tr>
            </tbody>
          </v-table>
        </v-card>
        <div class="fx-mobile-list d-flex flex-column ga-3">
          <div v-for="mapping in visibleMappings" :key="`m-${mapping.id}`" class="fx-mobile-card fx-glass pa-4">
            <div class="d-flex flex-wrap align-center ga-2">
              <span class="font-weight-bold">{{ mapping.provider_id }}</span>
              <v-chip size="x-small" :color="mapping.active ? 'success' : 'default'" variant="tonal">
                {{ mapping.active ? t('common.active') : t('common.inactive') }}
              </v-chip>
              <v-chip v-if="mapping.is_trailer" size="x-small" color="warning" variant="outlined">
                {{ t('admin.mappings.trailer') }}
              </v-chip>
            </div>
            <div class="fx-mobile-meta">
              <div>
                <span>{{ t('admin.mappings.titleRef') }}</span>
                <strong class="text-break">{{ mapping.title_ref }}</strong>
              </div>
              <div>
                <span>{{ t('common.type') }}</span>
                <strong>{{ mapping.type ? t(`type.${mapping.type}`) : '—' }}</strong>
              </div>
              <div v-if="mapping.type && mapping.type !== 'movie'">
                <span>{{ t('admin.mappings.season') }}/{{ t('admin.mappings.episode') }}</span>
                <strong>{{ mapping.season ?? '—' }} / {{ mapping.episode ?? '—' }}</strong>
              </div>
              <div>
                <span>{{ t('admin.mappings.videoId') }}</span>
                <strong class="text-break">{{ mapping.video_id }}</strong>
              </div>
              <div v-if="mapping.label">
                <span>{{ t('admin.mappings.label') }}</span>
                <strong>{{ mapping.label }}</strong>
              </div>
              <div>
                <span>{{ t('admin.mappings.rightsSource') }}</span>
                <strong>{{ mapping.rights_source }}</strong>
              </div>
            </div>
            <div class="d-flex flex-wrap ga-2 mt-3">
              <v-btn
                size="small"
                variant="tonal"
                rounded="pill"
                :prepend-icon="mdiPencil"
                @click="openEditMapping(mapping)"
              >
                {{ t('admin.mappings.edit') }}
              </v-btn>
              <v-btn
                size="small"
                variant="tonal"
                rounded="pill"
                :loading="mappingActiveBusy === mapping.id"
                @click="toggleMappingActive(mapping)"
              >
                {{ mapping.active ? t('admin.mappings.deactivate') : t('admin.mappings.activate') }}
              </v-btn>
              <v-btn
                size="small"
                variant="tonal"
                color="error"
                rounded="pill"
                :prepend-icon="mdiDelete"
                @click="deleteMapping(mapping)"
              >
                {{ t('common.delete') }}
              </v-btn>
            </div>
          </div>
        </div>
      </template>
      <div v-if="mappings.length > mappingsVisible" class="d-flex justify-center">
        <v-btn variant="tonal" rounded="pill" @click="mappingsVisible += 25">{{ t('common.loadMore') }}</v-btn>
      </div>
    </section>

    <section v-else-if="tab === 'stats'" class="d-flex flex-column ga-4">
      <StatePanel v-if="statsLoading" kind="loading" :body="t('app.loading')" />
      <StatePanel v-else-if="statsError" kind="error" :body="statsError" show-retry @retry="loadStats" />
      <div v-else class="grid grid-cols-2 md:grid-cols-4 gap-4">
        <v-card v-for="card in statsCards" :key="card.label" class="fx-glass rounded-xl pa-4" elevation="0">
          <div class="text-caption text-medium-emphasis">{{ card.label }}</div>
          <div class="text-h5 font-weight-bold mt-2">{{ formatNumber(Number(card.value), prefs.locale) }}</div>
        </v-card>
      </div>
    </section>

    <section v-else-if="tab === 'audit'" class="d-flex flex-column ga-4">
      <div class="fx-admin-filter-row d-flex flex-wrap align-center ga-2">
        <v-text-field
          v-model="auditAction"
          :label="t('admin.audit.filterAction')"
          hide-details
          density="compact"
          clearable
          class="fx-admin-search"
          @keyup.enter="loadAudit"
        />
        <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="loadAudit">{{
          t('common.refresh')
        }}</v-btn>
      </div>
      <StatePanel v-if="auditLoading" kind="loading" :body="t('app.loading')" />
      <StatePanel v-else-if="auditError" kind="error" :body="auditError" show-retry @retry="loadAudit" />
      <StatePanel v-else-if="!auditLogs.length" kind="empty" :body="t('admin.audit.noLogs')" />
      <template v-else>
        <v-card class="fx-glass overflow-x-auto fx-desktop-table" elevation="0">
          <v-table class="bg-transparent fx-admin-table fx-audit-table">
            <thead>
              <tr>
                <th>{{ t('admin.audit.when') }}</th>
                <th>{{ t('admin.audit.action') }}</th>
                <th>{{ t('admin.audit.actor') }}</th>
                <th>{{ t('admin.audit.target') }}</th>
                <th>{{ t('common.type') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="log in visibleAuditLogs" :key="log.id">
                <td class="text-caption">{{ formatDateTime(log.created_at, prefs.locale) }}</td>
                <td>
                  <code>{{ log.action }}</code>
                </td>
                <td class="text-caption">{{ log.actor_label ?? log.actor_type ?? '—' }}</td>
                <td class="text-caption">{{ log.target_label ?? log.target_id ?? '—' }}</td>
                <td class="text-caption">{{ log.target_type ?? '—' }}</td>
              </tr>
            </tbody>
          </v-table>
        </v-card>
        <div class="fx-mobile-list d-flex flex-column ga-3">
          <div v-for="log in visibleAuditLogs" :key="`m-${log.id}`" class="fx-mobile-card fx-glass pa-4">
            <div class="d-flex flex-wrap align-center justify-space-between ga-2">
              <code class="fx-audit-action">{{ log.action }}</code>
              <span class="text-caption text-medium-emphasis">{{ formatDateTime(log.created_at, prefs.locale) }}</span>
            </div>
            <div class="fx-mobile-meta">
              <div>
                <span>{{ t('admin.audit.actor') }}</span>
                <strong class="text-break">{{ log.actor_label ?? log.actor_type ?? '—' }}</strong>
              </div>
              <div>
                <span>{{ t('admin.audit.target') }}</span>
                <strong class="text-break">{{ log.target_label ?? log.target_id ?? '—' }}</strong>
              </div>
              <div>
                <span>{{ t('common.type') }}</span>
                <strong>{{ log.target_type ?? '—' }}</strong>
              </div>
            </div>
          </div>
        </div>
      </template>
      <div v-if="auditLogs.length > auditVisible" class="d-flex justify-center">
        <v-btn variant="tonal" rounded="pill" @click="auditVisible += 25">{{ t('common.loadMore') }}</v-btn>
      </div>
    </section>

    <v-dialog v-model="userDialogOpen" max-width="520">
      <v-card class="fx-glass-strong pa-5">
        <h2 class="text-h6 mb-4">
          {{ userDialogMode === 'create' ? t('admin.user.createTitle') : t('admin.user.editTitle') }}
        </h2>
        <div class="d-flex flex-column ga-4">
          <v-text-field v-model="userForm.username" :label="t('admin.user.username')" maxlength="254" />
          <v-select
            v-model="userForm.role"
            :label="t('admin.user.role')"
            :items="[
              { value: 'user', title: t('admin.user.roleUser') },
              { value: 'admin', title: t('admin.user.roleAdmin') },
            ]"
          />
          <v-text-field
            v-if="userDialogMode === 'create'"
            v-model="userForm.password"
            :label="t('admin.user.passwordOptional')"
            :hint="t('admin.user.tempPasswordHint')"
            persistent-hint
            type="password"
          />
          <v-switch
            v-if="userDialogMode === 'edit'"
            v-model="userForm.disabled"
            :label="t('admin.user.disabled')"
            color="error"
            hide-details
          />
        </div>
        <div class="d-flex justify-end ga-2 mt-5">
          <v-btn variant="text" @click="userDialogOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="userBusy" @click="submitUser">{{ t('admin.user.save') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="resetOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <div class="d-flex align-center ga-2 mb-3">
          <v-icon :icon="mdiKey" />
          <h2 class="text-h6">{{ t('admin.user.resetPassword') }}</h2>
        </div>
        <v-text-field v-model="resetPasswordValue" :label="t('admin.user.newPassword')" type="password" />
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="resetOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="resetBusy" @click="submitResetPassword">{{ t('common.save') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="mappingDialogOpen" max-width="560">
      <v-card class="fx-glass-strong pa-5">
        <h2 class="text-h6 mb-4">
          {{ mappingDialogMode === 'edit' ? t('admin.mappings.editTitle') : t('admin.mappings.add') }}
        </h2>
        <div class="d-flex flex-column ga-3">
          <v-select
            v-model="mappingForm.provider_id"
            :label="t('admin.mappings.provider')"
            :items="mappingProviders.map((p) => ({ value: p.id, title: p.name }))"
            :hint="mappingProviders.length ? undefined : t('admin.mappings.providerUnsupported')"
            :disabled="mappingDialogMode === 'edit'"
            persistent-hint
          />
          <v-text-field
            v-model="mappingForm.title_ref"
            :label="t('admin.mappings.titleRef')"
            :hint="t('admin.mappings.titleRefHint')"
            :disabled="mappingDialogMode === 'edit'"
            persistent-hint
          />
          <v-select
            v-model="mappingForm.type"
            :label="t('common.type')"
            :items="[
              { value: 'movie', title: t('type.movie') },
              { value: 'tv', title: t('type.tv') },
              { value: 'anime', title: t('type.anime') },
            ]"
            :disabled="mappingDialogMode === 'edit'"
          />
          <div v-if="mappingForm.type !== 'movie'" class="d-flex flex-column flex-sm-row ga-3">
            <v-text-field
              v-model="mappingForm.season"
              :label="t('admin.mappings.season')"
              type="number"
              min="0"
              hide-details
            />
            <v-text-field
              v-model="mappingForm.episode"
              :label="t('admin.mappings.episode')"
              type="number"
              min="1"
              hide-details
            />
          </div>
          <p v-else class="text-caption text-medium-emphasis">{{ t('admin.mappings.movieHint') }}</p>
          <v-text-field v-model="mappingForm.video_id" :label="t('admin.mappings.videoId')" />
          <v-text-field v-model="mappingForm.url" :label="t('admin.mappings.url')" />
          <v-text-field v-model="mappingForm.rights_source" :label="t('admin.mappings.rightsSource')" />
          <v-text-field v-model="mappingForm.rights_url" :label="t('admin.mappings.rightsUrl')" />
          <v-text-field v-model="mappingForm.label" :label="t('admin.mappings.label')" />
          <v-switch
            v-model="mappingForm.is_trailer"
            :label="t('admin.mappings.trailer')"
            color="primary"
            hide-details
            inset
          />
          <v-switch
            v-if="mappingDialogMode === 'edit'"
            v-model="mappingForm.active"
            :label="t('common.active')"
            color="primary"
            hide-details
            inset
          />
        </div>
        <div class="d-flex justify-end ga-2 mt-5">
          <v-btn variant="text" @click="mappingDialogOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="mappingBusy" @click="submitMapping">
            {{ mappingDialogMode === 'edit' ? t('common.save') : t('common.create') }}
          </v-btn>
        </div>
      </v-card>
    </v-dialog>

    <v-dialog v-model="confirmOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <p class="text-body-1">{{ confirmMessage }}</p>
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="confirmOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="error" @click="runConfirm">{{ t('common.confirm') }}</v-btn>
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
.fx-priority-field {
  max-width: 170px;
}
.fx-base-url-field {
  flex: 1 1 240px;
  min-width: 220px;
}
code {
  font-size: 0.8rem;
  color: rgb(var(--v-theme-subtext0));
}
.fx-tabs-mobile {
  display: none;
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
.fx-audit-action {
  font-size: 0.78rem;
  color: rgb(var(--v-theme-primary));
  overflow-wrap: anywhere;
}
.fx-users-table :deep(table) {
  min-width: 760px;
}
.fx-mappings-table :deep(table) {
  min-width: 1040px;
}
.fx-audit-table :deep(table) {
  min-width: 680px;
}
@media (max-width: 599px) {
  .fx-tabs-desktop {
    display: none !important;
  }
  .fx-tabs-mobile {
    display: block;
  }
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
  .fx-admin-actions,
  .fx-admin-actions-row,
  .fx-admin-filter-row {
    width: 100%;
  }
  .fx-admin-actions .v-btn,
  .fx-admin-actions-row .v-btn,
  .fx-admin-filter-row .v-btn {
    flex: 1 1 0;
  }
  .fx-provider-fields {
    align-items: stretch !important;
  }
  .fx-priority-field,
  .fx-base-url-field,
  .fx-rights-field {
    flex: 0 0 auto !important;
    width: 100% !important;
    max-width: none !important;
    min-width: 0 !important;
  }
  .fx-provider-save {
    width: 100%;
  }
}
</style>
