import { For, Match, Show, Switch as FlowSwitch, createEffect, createMemo, createSignal, on, onMount } from 'solid-js'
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
import StatePanel from '@/components/common/StatePanel'
import { Alert, Button, Card, Chip, Dialog, Icon, Select, Switch, Table, Tabs, TextField } from '@/components/ui'
import type {
  AdminCatalogStatus,
  AdminProvider,
  AdminStats,
  AdminUser,
  AuditLog,
  Mapping,
  MediaType,
  ProviderDefaults,
} from '@/lib/types'
import './AdminDashboardPage.css'

type AdminTab = 'users' | 'providers' | 'mappings' | 'stats' | 'audit'

interface PagedResponse<T> {
  items: T[]
  page?: number
  limit?: number
  has_more?: boolean
}

interface AdminProvidersResponse {
  items: AdminProvider[]
  defaults?: Partial<ProviderDefaults>
  catalog?: AdminCatalogStatus
}

interface ProviderDraft {
  name: string
  enabled: boolean
  priority: number | string
  base_url: string
  rights_source: string
  id_types: Record<string, string>
}

const CATALOG_ID_TYPE = 'catalog'
const SUPPORTED_ID_TYPES = ['mal', 'imdb', 'tmdb', 'anilist', 'tvdb', 'anidb', 'simkl'] as const

interface UserFormState {
  username: string
  role: 'user' | 'admin'
  password: string
  disabled: boolean
}

interface MappingFormState {
  provider_id: string
  title_ref: string
  type: MediaType
  video_id: string
  url: string
  rights_source: string
  rights_url: string
  label: string
  is_trailer: boolean
  active: boolean
  season: string | number
  episode: string | number
}

export default function AdminDashboardPage() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const [tab, setTab] = createSignal<AdminTab>('users')

  const tabOptions = createMemo<Array<{ value: AdminTab; label: string }>>(() => [
    { value: 'users', label: t('admin.users') },
    { value: 'providers', label: t('admin.providers.title') },
    { value: 'mappings', label: t('admin.mappings.title') },
    { value: 'stats', label: t('admin.stats.title') },
    { value: 'audit', label: t('admin.audit.title') },
  ])

  const [usersLoading, setUsersLoading] = createSignal(false)
  const [usersError, setUsersError] = createSignal('')
  const [users, setUsers] = createSignal<AdminUser[]>([])
  const [userSearch, setUserSearch] = createSignal('')
  const [usersPage, setUsersPage] = createSignal(1)
  const [usersHasMore, setUsersHasMore] = createSignal(false)
  const [usersLoadingMore, setUsersLoadingMore] = createSignal(false)

  const [providersLoading, setProvidersLoading] = createSignal(false)
  const [providersError, setProvidersError] = createSignal('')
  const [providers, setProviders] = createSignal<AdminProvider[]>([])
  const [providerDrafts, setProviderDrafts] = createSignal<Record<string, ProviderDraft>>({})
  const [providerSaving, setProviderSaving] = createSignal<string | null>(null)
  const [providerDefaults, setProviderDefaults] = createSignal<ProviderDefaults>({ movie: '', tv: '', anime: '' })
  const [defaultsSaving, setDefaultsSaving] = createSignal(false)
  const [catalogStatus, setCatalogStatus] = createSignal<AdminCatalogStatus | null>(null)
  const [catalogSyncing, setCatalogSyncing] = createSignal(false)
  const [catalogSettingsSaving, setCatalogSettingsSaving] = createSignal(false)

  const [mappingsLoading, setMappingsLoading] = createSignal(false)
  const [mappingsError, setMappingsError] = createSignal('')
  const [mappings, setMappings] = createSignal<Mapping[]>([])
  const [mappingsVisible, setMappingsVisible] = createSignal(25)
  const visibleMappings = createMemo(() => mappings().slice(0, mappingsVisible()))

  const [statsLoading, setStatsLoading] = createSignal(false)
  const [statsError, setStatsError] = createSignal('')
  const [stats, setStats] = createSignal<AdminStats | null>(null)

  const [auditLoading, setAuditLoading] = createSignal(false)
  const [auditError, setAuditError] = createSignal('')
  const [auditLogs, setAuditLogs] = createSignal<AuditLog[]>([])
  const [auditVisible, setAuditVisible] = createSignal(25)
  const visibleAuditLogs = createMemo(() => auditLogs().slice(0, auditVisible()))
  const [auditAction, setAuditAction] = createSignal('')

  const [confirmOpen, setConfirmOpen] = createSignal(false)
  const [confirmTitle, setConfirmTitle] = createSignal('')
  const [confirmMessage, setConfirmMessage] = createSignal('')
  const [confirmAction, setConfirmAction] = createSignal<(() => Promise<void>) | null>(null)

  const [userDialogOpen, setUserDialogOpen] = createSignal(false)
  const [userDialogMode, setUserDialogMode] = createSignal<'create' | 'edit'>('create')
  const [userDialogTarget, setUserDialogTarget] = createSignal<AdminUser | null>(null)
  const [userForm, setUserForm] = createSignal<UserFormState>({
    username: '',
    role: 'user',
    password: '',
    disabled: false,
  })
  const [userBusy, setUserBusy] = createSignal(false)

  const [resetOpen, setResetOpen] = createSignal(false)
  const [resetTarget, setResetTarget] = createSignal<AdminUser | null>(null)
  const [resetPasswordValue, setResetPasswordValue] = createSignal('')
  const [resetBusy, setResetBusy] = createSignal(false)

  const [mappingDialogOpen, setMappingDialogOpen] = createSignal(false)
  const [mappingDialogMode, setMappingDialogMode] = createSignal<'create' | 'edit'>('create')
  const [mappingEditId, setMappingEditId] = createSignal<string | null>(null)
  const [mappingActiveBusy, setMappingActiveBusy] = createSignal<string | null>(null)
  const [mappingForm, setMappingForm] = createSignal<MappingFormState>({
    provider_id: '',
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
  })
  const [mappingBusy, setMappingBusy] = createSignal(false)

  const providerOptionsFor = createMemo(
    () => (type: MediaType) =>
      providers()
        .filter((provider) => provider.supported_types.includes(type))
        .map((provider) => ({ value: provider.id, title: provider.name })),
  )
  const mappingProviders = createMemo(() => adminMappingProviders(providers()))
  const activeAdminCount = createMemo(() => users().filter((u) => u.role === 'admin' && !u.disabled_at).length)
  const lastAdminWarning = createMemo(() => activeAdminCount() <= 1)

  const statsCards = createMemo(() => {
    const s = stats()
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
      setUsersLoading(true)
      setUsersPage(1)
    } else {
      setUsersLoadingMore(true)
    }
    setUsersError('')
    try {
      const pageNumber = reset ? 1 : usersPage() + 1
      const query: Record<string, string | number> = { page: pageNumber, limit: 50 }
      if (userSearch().trim()) query.query = userSearch().trim()
      const response = await api.get<PagedResponse<AdminUser>>('/admin/users', query)
      const nextItems = response.items ?? []
      setUsers(reset ? nextItems : [...users(), ...nextItems])
      setUsersPage(response.page ?? pageNumber)
      setUsersHasMore(Boolean(response.has_more))
    } catch (err) {
      setUsersError(translateError(t, err))
    } finally {
      setUsersLoading(false)
      setUsersLoadingMore(false)
    }
  }

  function providerDraftFrom(p: AdminProvider): ProviderDraft {
    const idTypes: Record<string, string> = {}
    for (const media of Object.keys(p.id_types ?? {})) {
      const override = p.id_type_overrides?.[media]
      idTypes[media] = override && (SUPPORTED_ID_TYPES as readonly string[]).includes(override) ? override : CATALOG_ID_TYPE
    }
    return {
      name: p.name,
      enabled: p.enabled,
      priority: p.priority,
      base_url: p.base_url ?? '',
      rights_source: p.rights_source ?? '',
      id_types: idTypes,
    }
  }

  function applyProvidersResponse(response: AdminProvidersResponse): void {
    const nextProviders = response.items ?? []
    setProviders(nextProviders)
    const fallbackDefault = (type: MediaType) =>
      nextProviders.find((provider) => provider.supported_types.includes(type))?.id ?? ''
    setProviderDefaults({
      movie: response.defaults?.movie ?? fallbackDefault('movie'),
      tv: response.defaults?.tv ?? fallbackDefault('tv'),
      anime: response.defaults?.anime ?? fallbackDefault('anime'),
    })
    if (response.catalog) setCatalogStatus(response.catalog)
    const drafts: Record<string, ProviderDraft> = {}
    for (const p of nextProviders) drafts[p.id] = providerDraftFrom(p)
    setProviderDrafts(drafts)
  }

  async function loadProviders(refresh = false): Promise<void> {
    setProvidersLoading(true)
    setProvidersError('')
    try {
      const response = await api.get<AdminProvidersResponse>('/admin/providers', refresh ? { refresh: '1' } : undefined)
      applyProvidersResponse(response)
    } catch (err) {
      setProvidersError(translateError(t, err))
    } finally {
      setProvidersLoading(false)
    }
  }

  function syncProviderCatalog(): void {
    const status = catalogStatus()
    if (!status) return
    askConfirm(
      t('admin.providers.catalogSyncConfirm', {
        remote: status.remote_version ?? '—',
        installed: status.installed_version ?? '—',
      }),
      async () => {
        setCatalogSyncing(true)
        try {
          const response = await api.post<AdminProvidersResponse>('/admin/providers/sync')
          applyProvidersResponse(response)
          ui.notify(t('admin.providers.catalogSynced'), 'success')
        } catch (err) {
          ui.notify(translateError(t, err), 'error')
        } finally {
          setCatalogSyncing(false)
        }
      },
      t('admin.providers.catalogSyncWarningTitle'),
    )
  }

  async function toggleCatalogAutoSync(enabled: boolean): Promise<void> {
    setCatalogSettingsSaving(true)
    try {
      const response = await api.patch<AdminProvidersResponse>('/admin/providers/catalog', { auto_sync: enabled })
      if (response.catalog) setCatalogStatus(response.catalog)
      ui.notify(t('admin.providers.catalogAutoSyncSaved'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setCatalogSettingsSaving(false)
    }
  }

  async function loadMappings(): Promise<void> {
    setMappingsLoading(true)
    setMappingsError('')
    try {
      const response = await api.get<PagedResponse<Mapping>>('/admin/provider-mappings', { page: 1, limit: 100 })
      setMappings(response.items ?? [])
      setMappingsVisible(25)
    } catch (err) {
      setMappingsError(translateError(t, err))
    } finally {
      setMappingsLoading(false)
    }
  }

  async function loadStats(): Promise<void> {
    setStatsLoading(true)
    setStatsError('')
    try {
      setStats(await api.get<AdminStats>('/admin/stats'))
    } catch (err) {
      setStatsError(translateError(t, err))
    } finally {
      setStatsLoading(false)
    }
  }

  async function loadAudit(): Promise<void> {
    setAuditLoading(true)
    setAuditError('')
    try {
      const query: Record<string, string | number> = { page: 1, limit: 100 }
      if (auditAction().trim()) query.action = auditAction().trim()
      const response = await api.get<PagedResponse<AuditLog>>('/admin/audit-logs', query)
      setAuditLogs(response.items ?? [])
      setAuditVisible(25)
    } catch (err) {
      setAuditError(translateError(t, err))
    } finally {
      setAuditLoading(false)
    }
  }

  function askConfirm(message: string, action: () => Promise<void>, title = ''): void {
    setConfirmTitle(title)
    setConfirmMessage(message)
    setConfirmAction(() => action)
    setConfirmOpen(true)
  }

  async function runConfirm(): Promise<void> {
    setConfirmOpen(false)
    const action = confirmAction()
    setConfirmAction(null)
    if (action) await action()
  }

  function patchUserForm(patch: Partial<UserFormState>): void {
    setUserForm((current) => ({ ...current, ...patch }))
  }

  function openCreateUser(): void {
    setUserDialogMode('create')
    setUserDialogTarget(null)
    setUserForm({ username: '', role: 'user', password: '', disabled: false })
    setUserDialogOpen(true)
  }

  function openEditUser(user: AdminUser): void {
    setUserDialogMode('edit')
    setUserDialogTarget(user)
    setUserForm({ username: user.username, role: user.role, password: '', disabled: Boolean(user.disabled_at) })
    setUserDialogOpen(true)
  }

  async function submitUser(): Promise<void> {
    const username = userForm().username.trim()
    if (!username) return
    setUserBusy(true)
    try {
      if (userDialogMode() === 'create') {
        const body: Record<string, unknown> = { username, role: userForm().role }
        if (userForm().password) body.password = userForm().password
        await api.post<AdminUser>('/admin/users', body)
        ui.notify(t('admin.user.created'), 'success')
      } else if (userDialogTarget()) {
        const body: Record<string, unknown> = {
          username,
          role: userForm().role,
          disabled: userForm().disabled,
        }
        await api.patch<AdminUser>(`/admin/users/${userDialogTarget()!.id}`, body)
        ui.notify(t('admin.user.updated'), 'success')
      }
      setUserDialogOpen(false)
      await loadUsers(true)
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setUserBusy(false)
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
    setResetTarget(user)
    setResetPasswordValue('')
    setResetOpen(true)
  }

  async function submitResetPassword(): Promise<void> {
    const target = resetTarget()
    if (!target || !resetPasswordValue()) return
    setResetBusy(true)
    try {
      await api.put(`/admin/users/${target.id}/password`, { new_password: resetPasswordValue() })
      ui.notify(t('admin.user.passwordReset'), 'success')
      setResetOpen(false)
      setResetPasswordValue('')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setResetBusy(false)
    }
  }

  function updateProviderDraft(id: string, patch: Partial<ProviderDraft>): void {
    setProviderDrafts((current) => {
      const existing = current[id]
      if (!existing) return current
      return { ...current, [id]: { ...existing, ...patch } }
    })
  }

  function updateProviderIdType(id: string, mediaType: string, value: string): void {
    setProviderDrafts((current) => {
      const existing = current[id]
      if (!existing) return current
      return {
        ...current,
        [id]: { ...existing, id_types: { ...existing.id_types, [mediaType]: value } },
      }
    })
  }

  function idTypeOptionsFor(provider: AdminProvider, mediaType: string) {
    const defaultIdType = provider.default_id_types?.[mediaType]
    const defaultTitle = defaultIdType
      ? `${t('admin.providers.idTypeDefault')} (${defaultIdType.toUpperCase()})`
      : t('admin.providers.idTypeDefault')
    return [
      { value: CATALOG_ID_TYPE, title: defaultTitle },
      ...SUPPORTED_ID_TYPES.map((value) => ({ value, title: value.toUpperCase() })),
    ]
  }

  async function saveProvider(provider: AdminProvider): Promise<void> {
    const draft = providerDrafts()[provider.id]
    if (!draft) return
    if (draft.enabled && draft.rights_source.trim().length < 3) {
      ui.notify(t('admin.providers.rightsSourceRequired'), 'error')
      return
    }
    setProviderSaving(provider.id)
    try {
      const idTypes: Record<string, string | null> = {}
      for (const [media, value] of Object.entries(draft.id_types ?? {})) {
        idTypes[media] = value === CATALOG_ID_TYPE ? null : value
      }
      const updated = await api.patch<AdminProvider>(`/admin/providers/${provider.id}`, {
        name: draft.name.trim(),
        enabled: draft.enabled,
        priority: Number(draft.priority),
        base_url: draft.base_url.trim(),
        rights_source: draft.rights_source.trim(),
        ...(Object.keys(idTypes).length > 0 ? { id_types: idTypes } : {}),
      })
      setProviders((current) => current.map((p) => (p.id === provider.id ? updated : p)))
      setProviderDrafts((current) => ({
        ...current,
        [provider.id]: providerDraftFrom(updated),
      }))
      ui.notify(t('admin.providers.saved'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setProviderSaving(null)
    }
  }

  async function toggleProviderEnabled(provider: AdminProvider, enabled: boolean): Promise<void> {
    const previousEnabled = providerDrafts()[provider.id]?.enabled ?? provider.enabled
    updateProviderDraft(provider.id, { enabled })
    setProviderSaving(provider.id)
    try {
      const updated = await api.patch<AdminProvider>(`/admin/providers/${provider.id}`, { enabled })
      setProviders((current) => current.map((p) => (p.id === provider.id ? updated : p)))
      setProviderDrafts((current) => {
        const existing = current[provider.id]
        if (!existing) return current
        return { ...current, [provider.id]: { ...existing, enabled: updated.enabled } }
      })
      ui.notify(t('admin.providers.saved'), 'success')
    } catch (err) {
      updateProviderDraft(provider.id, { enabled: previousEnabled })
      ui.notify(translateError(t, err), 'error')
    } finally {
      setProviderSaving(null)
    }
  }

  async function saveProviderDefaults(): Promise<void> {
    setDefaultsSaving(true)
    try {
      const response = await api.patch<{ defaults: ProviderDefaults }>('/admin/provider-defaults', providerDefaults())
      if (response.defaults) setProviderDefaults(response.defaults)
      ui.notify(t('admin.providers.defaultsSaved'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setDefaultsSaving(false)
    }
  }

  function deleteProvider(provider: AdminProvider): void {
    askConfirm(t('admin.providers.deleteConfirm', { name: provider.name }), async () => {
      try {
        await api.delete(`/admin/providers/${provider.id}`)
        ui.notify(t('admin.providers.deleted'), 'success')
        await loadProviders()
      } catch (err) {
        ui.notify(translateError(t, err), 'error')
      }
    })
  }

  function patchMappingForm(patch: Partial<MappingFormState>): void {
    setMappingForm((current) => ({ ...current, ...patch }))
  }

  function openCreateMapping(): void {
    const firstProvider = mappingProviders()[0]?.id ?? ''
    setMappingDialogMode('create')
    setMappingEditId(null)
    setMappingForm({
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
    })
    setMappingDialogOpen(true)
  }

  function openEditMapping(mapping: Mapping): void {
    setMappingDialogMode('edit')
    setMappingEditId(mapping.id)
    setMappingForm({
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
    })
    setMappingDialogOpen(true)
  }

  async function submitMapping(): Promise<void> {
    const form = mappingForm()
    if (!form.provider_id || !form.title_ref.trim() || !form.video_id.trim() || form.rights_source.trim().length < 3)
      return
    setMappingBusy(true)
    try {
      if (mappingDialogMode() === 'edit' && mappingEditId()) {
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
        const updated = await api.patch<Mapping>(`/admin/provider-mappings/${mappingEditId()!}`, body)
        setMappings((current) => current.map((item) => (item.id === updated.id ? updated : item)))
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
      setMappingDialogOpen(false)
      await loadMappings()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setMappingBusy(false)
    }
  }

  async function toggleMappingActive(mapping: Mapping): Promise<void> {
    setMappingActiveBusy(mapping.id)
    try {
      const updated = await api.patch<Mapping>(`/admin/provider-mappings/${mapping.id}`, { active: !mapping.active })
      setMappings((current) => current.map((item) => (item.id === updated.id ? updated : item)))
      ui.notify(t('admin.mappings.updated'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setMappingActiveBusy(null)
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
    return user.role === 'admin' && !user.disabled_at && activeAdminCount() <= 1
  }

  createEffect(
    on(
      tab,
      (value) => {
        if (value === 'users') void loadUsers(true)
        else if (value === 'providers' && !providers().length) void loadProviders()
        else if (value === 'mappings') void loadMappings()
        else if (value === 'stats') void loadStats()
        else if (value === 'audit') void loadAudit()
      },
      { defer: true },
    ),
  )

  createEffect(
    on(
      providers,
      () => {
        if (mappingDialogOpen() && !mappingProviders().some((p) => p.id === mappingForm().provider_id)) {
          patchMappingForm({ provider_id: mappingProviders()[0]?.id ?? '' })
        }
      },
      { defer: true },
    ),
  )

  onMount(() => {
    void Promise.all([loadUsers(true), loadProviders()])
  })

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="d-flex flex-wrap align-end justify-space-between ga-3">
        <div>
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('admin.title')}</h1>
          <p class="text-body-2 text-medium-emphasis mt-1">{t('admin.title')}</p>
        </div>
        <div class="d-flex flex-wrap ga-2">
          <Button variant="tonal" rounded="pill" prependIcon={mdiApi} to="/admin/api">
            {t('admin.apiControls')}
          </Button>
          <Button variant="tonal" rounded="pill" prependIcon={mdiServer} to="/admin/simkl">
            {t('admin.simkl.title')}
          </Button>
        </div>
      </div>

      <Show when={lastAdminWarning() && tab() === 'users'}>
        <Alert type="warning" variant="tonal" density="compact">
          {t('admin.user.lastAdminWarning')}
        </Alert>
      </Show>

      <Card class="fx-glass pa-2 pa-sm-3 fx-tabs-desktop" disableRipple>
        <Tabs
          value={tab()}
          onChange={(value) => setTab(value as AdminTab)}
          items={tabOptions().map((option) => ({ value: option.value, label: option.label }))}
        />
      </Card>
      <Card class="fx-glass pa-2 fx-tabs-mobile" disableRipple>
        <Select
          value={tab()}
          onChange={(value) => setTab(value as AdminTab)}
          items={tabOptions().map((option) => ({ value: option.value, title: option.label }))}
          hideDetails
          density="compact"
          variant="outlined"
          rounded="pill"
          ariaLabel={t('admin.title')}
        />
      </Card>

      <Show when={tab() === 'users'}>
        <section class="d-flex flex-column ga-4">
          <div class="d-flex flex-wrap align-center justify-space-between ga-3">
            <TextField
              value={userSearch()}
              onValueChange={setUserSearch}
              label={t('admin.user.search')}
              hideDetails
              density="compact"
              class="fx-admin-search"
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  void loadUsers(true)
                }
              }}
            />
            <div class="fx-admin-actions d-flex flex-wrap ga-2">
              <Button variant="tonal" rounded="pill" prependIcon={mdiRefresh} onClick={() => void loadUsers(true)}>
                {t('common.refresh')}
              </Button>
              <Button color="primary" rounded="pill" prependIcon={mdiAccountPlus} onClick={openCreateUser}>
                {t('admin.user.create')}
              </Button>
            </div>
          </div>

          <FlowSwitch>
            <Match when={usersLoading()}>
              <StatePanel kind="loading" body={t('app.loading')} />
            </Match>
            <Match when={usersError()}>
              <StatePanel kind="error" body={usersError()} showRetry onRetry={() => void loadUsers(true)} />
            </Match>
            <Match when={!users().length}>
              <StatePanel kind="empty" body={t('admin.user.noUsers')} />
            </Match>
            <Match when={true}>
              <Card class="fx-glass overflow-x-auto fx-desktop-table" disableRipple>
                <Table class="bg-transparent fx-admin-table fx-users-table">
                  <thead>
                    <tr>
                      <th>{t('admin.user.username')}</th>
                      <th>{t('admin.user.role')}</th>
                      <th>{t('common.status')}</th>
                      <th>{t('apiAccess.title')}</th>
                      <th>{t('admin.api.tokens')}</th>
                      <th>{t('admin.user.lastLogin')}</th>
                      <th>{t('common.actions')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={users()}>
                      {(user) => (
                        <tr>
                          <td class="font-weight-bold">{user.username}</td>
                          <td>
                            <Chip size="x-small" color={user.role === 'admin' ? 'primary' : 'default'} variant="tonal">
                              {user.role === 'admin' ? t('admin.user.roleAdmin') : t('admin.user.roleUser')}
                            </Chip>
                          </td>
                          <td>
                            <Chip size="x-small" color={user.disabled_at ? 'error' : 'success'} variant="tonal">
                              {user.disabled_at ? t('admin.user.disabled') : t('common.active')}
                            </Chip>
                            <div class="text-caption text-medium-emphasis mt-1">
                              {user.password_set === false
                                ? t('admin.user.passwordNotSet')
                                : t('admin.user.passwordSet')}
                            </div>
                          </td>
                          <td>
                            {user.api_access_enabled ? t('admin.user.apiAccessOn') : t('admin.user.apiAccessOff')}
                          </td>
                          <td>{user.active_tokens ?? 0}</td>
                          <td class="text-caption">
                            {user.last_login_at ? formatDateTime(user.last_login_at, prefs.locale) : '—'}
                          </td>
                          <td>
                            <div class="d-flex flex-wrap ga-1">
                              <Button
                                size="small"
                                variant="tonal"
                                rounded="pill"
                                prependIcon={mdiPencil}
                                onClick={() => openEditUser(user)}
                              >
                                {t('admin.user.edit')}
                              </Button>
                              <Button
                                size="small"
                                variant="tonal"
                                rounded="pill"
                                prependIcon={mdiLockReset}
                                onClick={() => openResetPassword(user)}
                              >
                                {t('admin.user.resetPassword')}
                              </Button>
                              <Button
                                size="small"
                                variant="tonal"
                                color="error"
                                rounded="pill"
                                prependIcon={mdiDelete}
                                disabled={isLastAdmin(user)}
                                title={isLastAdmin(user) ? t('admin.user.lastAdminTooltip') : undefined}
                                onClick={() => deleteUser(user)}
                              >
                                {t('admin.user.delete')}
                              </Button>
                            </div>
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </Table>
              </Card>
              <div class="fx-mobile-list d-flex flex-column ga-3">
                <For each={users()}>
                  {(user) => (
                    <div class="fx-mobile-card fx-glass pa-4">
                      <div class="d-flex flex-wrap align-center ga-2">
                        <span class="font-weight-bold text-break">{user.username}</span>
                        <Chip size="x-small" color={user.role === 'admin' ? 'primary' : 'default'} variant="tonal">
                          {user.role === 'admin' ? t('admin.user.roleAdmin') : t('admin.user.roleUser')}
                        </Chip>
                        <Chip size="x-small" color={user.disabled_at ? 'error' : 'success'} variant="tonal">
                          {user.disabled_at ? t('admin.user.disabled') : t('common.active')}
                        </Chip>
                      </div>
                      <div class="text-caption text-medium-emphasis mt-1">
                        {user.password_set === false ? t('admin.user.passwordNotSet') : t('admin.user.passwordSet')}
                      </div>
                      <div class="fx-mobile-meta">
                        <div>
                          <span>{t('apiAccess.title')}</span>
                          <strong>
                            {user.api_access_enabled ? t('admin.user.apiAccessOn') : t('admin.user.apiAccessOff')}
                          </strong>
                        </div>
                        <div>
                          <span>{t('admin.api.tokens')}</span>
                          <strong>{user.active_tokens ?? 0}</strong>
                        </div>
                        <div>
                          <span>{t('admin.user.lastLogin')}</span>
                          <strong>{user.last_login_at ? formatDateTime(user.last_login_at, prefs.locale) : '—'}</strong>
                        </div>
                      </div>
                      <div class="d-flex flex-wrap ga-2 mt-3">
                        <Button
                          size="small"
                          variant="tonal"
                          rounded="pill"
                          prependIcon={mdiPencil}
                          onClick={() => openEditUser(user)}
                        >
                          {t('admin.user.edit')}
                        </Button>
                        <Button
                          size="small"
                          variant="tonal"
                          rounded="pill"
                          prependIcon={mdiLockReset}
                          onClick={() => openResetPassword(user)}
                        >
                          {t('admin.user.resetPassword')}
                        </Button>
                        <Button
                          size="small"
                          variant="tonal"
                          color="error"
                          rounded="pill"
                          prependIcon={mdiDelete}
                          disabled={isLastAdmin(user)}
                          title={isLastAdmin(user) ? t('admin.user.lastAdminTooltip') : undefined}
                          onClick={() => deleteUser(user)}
                        >
                          {t('admin.user.delete')}
                        </Button>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Match>
          </FlowSwitch>
          <Show when={usersHasMore() && !usersLoading()}>
            <div class="d-flex justify-center">
              <Button variant="tonal" rounded="pill" loading={usersLoadingMore()} onClick={() => void loadUsers(false)}>
                {usersLoadingMore() ? t('common.loadingMore') : t('common.loadMore')}
              </Button>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={tab() === 'providers'}>
        <section class="d-flex flex-column ga-4">
          <div class="d-flex justify-end">
            <Button variant="tonal" rounded="pill" prependIcon={mdiRefresh} onClick={() => void loadProviders(true)}>
              {t('common.refresh')}
            </Button>
          </div>
          <FlowSwitch>
            <Match when={providersLoading()}>
              <StatePanel kind="loading" body={t('app.loading')} />
            </Match>
            <Match when={providersError()}>
              <StatePanel kind="error" body={providersError()} showRetry onRetry={() => void loadProviders(true)} />
            </Match>
            <Match when={!providers().length}>
              <StatePanel kind="empty" body={t('admin.providers.noProviders')} />
            </Match>
            <Match when={true}>
              <div class="d-flex flex-column ga-3">
                <Show when={catalogStatus()}>
                  {(status) => (
                    <Card class="fx-glass rounded-xl pa-4 pa-sm-5" disableRipple>
                      <div class="d-flex flex-wrap align-start justify-space-between ga-3">
                        <div class="d-flex flex-column ga-2 min-w-0">
                          <div class="d-flex flex-wrap align-center ga-2">
                            <h2 class="text-subtitle-1 font-weight-bold">{t('admin.providers.catalogTitle')}</h2>
                            <Chip size="x-small" variant="outlined">
                              {status().installed_version
                                ? t('admin.providers.catalogInstalled', { version: status().installed_version ?? '' })
                                : t('admin.providers.catalogNotInstalled')}
                            </Chip>
                          </div>
                          <Show
                            when={status().update_available}
                            fallback={
                              <Show
                                when={status().error}
                                fallback={
                                  <p class="text-body-2 text-medium-emphasis">
                                    {t('admin.providers.catalogUpToDate', {
                                      version: status().installed_version ?? status().remote_version ?? '—',
                                    })}
                                  </p>
                                }
                              >
                                <Alert type="warning" variant="tonal" density="compact">
                                  {t('admin.providers.catalogCheckFailed', { error: status().error ?? '' })}
                                </Alert>
                              </Show>
                            }
                          >
                            <Alert type="info" variant="tonal" density="compact">
                              {t('admin.providers.catalogUpdateAvailable', {
                                remote: status().remote_version ?? '—',
                                installed: status().installed_version ?? '—',
                              })}
                            </Alert>
                          </Show>
                          <Show when={status().source_url}>
                            <p class="text-caption text-medium-emphasis text-truncate">
                              {t('admin.providers.catalogSource')}: {status().source_url}
                            </p>
                          </Show>
                          <div class="d-flex flex-wrap align-center ga-3 mt-1">
                            <Switch
                              checked={status().auto_sync}
                              disabled={catalogSettingsSaving()}
                              onChange={(checked) => void toggleCatalogAutoSync(checked)}
                              label={t('admin.providers.catalogAutoSync')}
                            />
                            <span class="text-caption text-medium-emphasis">
                              {t('admin.providers.catalogAutoSyncHint', {
                                minutes: String(
                                  Math.round((status().auto_sync_interval_seconds ?? 900) / 60),
                                ),
                              })}
                            </span>
                          </div>
                        </div>
                        <Show when={status().update_available}>
                          <Button
                            color="primary"
                            rounded="pill"
                            prependIcon={mdiRefresh}
                            loading={catalogSyncing()}
                            onClick={() => syncProviderCatalog()}
                          >
                            {catalogSyncing() ? t('admin.providers.catalogSyncing') : t('admin.providers.catalogSync')}
                          </Button>
                        </Show>
                      </div>
                    </Card>
                  )}
                </Show>
                <Card class="fx-glass rounded-xl pa-4 pa-sm-5" disableRipple>
                  <div class="d-flex flex-wrap align-center justify-space-between ga-3 mb-3">
                    <h2 class="text-subtitle-1 font-weight-bold">{t('admin.providers.defaultsTitle')}</h2>
                  </div>
                  <div class="fx-provider-defaults d-flex flex-column flex-md-row flex-wrap align-end ga-3">
                    <Select
                      value={providerDefaults().movie}
                      onChange={(value) =>
                        setProviderDefaults((current) => ({ ...current, movie: String(value ?? '') }))
                      }
                      label={t('admin.providers.defaultMovie')}
                      items={providerOptionsFor()('movie')}
                      density="compact"
                      hideDetails
                      class="fx-default-provider-field"
                    />
                    <Select
                      value={providerDefaults().tv}
                      onChange={(value) => setProviderDefaults((current) => ({ ...current, tv: String(value ?? '') }))}
                      label={t('admin.providers.defaultTv')}
                      items={providerOptionsFor()('tv')}
                      density="compact"
                      hideDetails
                      class="fx-default-provider-field"
                    />
                    <Select
                      value={providerDefaults().anime}
                      onChange={(value) =>
                        setProviderDefaults((current) => ({ ...current, anime: String(value ?? '') }))
                      }
                      label={t('admin.providers.defaultAnime')}
                      items={providerOptionsFor()('anime')}
                      density="compact"
                      hideDetails
                      class="fx-default-provider-field"
                    />
                    <Button
                      color="primary"
                      rounded="pill"
                      loading={defaultsSaving()}
                      onClick={() => void saveProviderDefaults()}
                    >
                      {t('admin.providers.saveDefaults')}
                    </Button>
                  </div>
                </Card>
                <For each={providers()}>
                  {(provider) => (
                    <Card class="fx-glass rounded-xl pa-4 pa-sm-5" disableRipple>
                      <div class="d-flex flex-wrap align-start justify-space-between ga-3">
                        <div class="min-w-0">
                          <div class="d-flex flex-wrap align-center ga-2">
                            <h2 class="text-subtitle-1 font-weight-bold">{provider.name}</h2>
                            <code class="text-caption">{provider.id}</code>
                          </div>
                          <Show when={provider.id === 'framextv'}>
                            <p class="text-caption text-medium-emphasis mt-1">{t('admin.providers.frameXtvNote')}</p>
                          </Show>
                          <div class="d-flex flex-wrap ga-1 mt-2">
                            <For each={provider.supported_types}>
                              {(type) => (
                                <Chip size="x-small" variant="outlined">
                                  {t(`type.${type}`)}
                                </Chip>
                              )}
                            </For>
                            <For each={provider.allowed_origins}>
                              {(origin) => (
                                <Chip size="x-small" variant="outlined">
                                  {origin}
                                </Chip>
                              )}
                            </For>
                          </div>
                          <div class="d-flex flex-wrap ga-2 mt-2 text-caption text-medium-emphasis">
                            <span>
                              {t('admin.providers.progress')}:
                              {provider.capabilities.progress ? t('common.yes') : t('common.no')}
                            </span>
                            <span>
                              {t('admin.providers.seek')}:
                              {provider.capabilities.seek ? t('common.yes') : t('common.no')}
                            </span>
                            <span>
                              {t('admin.providers.resume')}:
                              {provider.capabilities.resume ? t('common.yes') : t('common.no')}
                            </span>
                            <span>
                              {t('admin.providers.subtitles')}:
                              {provider.capabilities.subtitles ? t('common.yes') : t('common.no')}
                            </span>
                          </div>
                        </div>
                        <div class="d-flex flex-wrap align-center ga-2">
                          <Show when={providerDrafts()[provider.id]}>
                            <Switch
                              checked={providerDrafts()[provider.id]?.enabled ?? false}
                              onChange={(checked) => void toggleProviderEnabled(provider, checked)}
                              label={t('admin.providers.enabled')}
                              loading={providerSaving() === provider.id}
                              color="primary"
                              hideDetails
                              inset
                            />
                          </Show>
                          <Button
                            size="small"
                            variant="tonal"
                            color="error"
                            rounded="pill"
                            prependIcon={mdiDelete}
                            onClick={() => deleteProvider(provider)}
                          >
                            {t('common.delete')}
                          </Button>
                        </div>
                      </div>
                      <Show when={providerDrafts()[provider.id]}>
                        <div class="fx-provider-fields d-flex flex-column flex-md-row flex-wrap align-start ga-3 mt-3">
                          <TextField
                            value={providerDrafts()[provider.id]?.name ?? ''}
                            onValueChange={(value) => updateProviderDraft(provider.id, { name: value })}
                            label={t('admin.providers.name')}
                            density="compact"
                            hideDetails
                            maxlength={100}
                            class="fx-provider-name-field"
                          />
                          <TextField
                            value={String(providerDrafts()[provider.id]?.priority ?? '')}
                            onValueChange={(value) => updateProviderDraft(provider.id, { priority: value })}
                            label={t('admin.providers.priority')}
                            type="number"
                            density="compact"
                            hideDetails
                            class="fx-priority-field"
                          />
                          <Show when={provider.id !== 'personal_library'}>
                            <TextField
                              value={providerDrafts()[provider.id]?.base_url ?? ''}
                              onValueChange={(value) => updateProviderDraft(provider.id, { base_url: value })}
                              label={t('admin.providers.baseUrl')}
                              placeholder={provider.allowed_origins[0] ?? 'https://…'}
                              density="compact"
                              hideDetails
                              class="fx-base-url-field"
                            />
                          </Show>
                          <TextField
                            value={providerDrafts()[provider.id]?.rights_source ?? ''}
                            onValueChange={(value) => updateProviderDraft(provider.id, { rights_source: value })}
                            label={t('admin.providers.rightsSource')}
                            density="compact"
                            hideDetails
                            class="fx-rights-field flex-grow-1"
                          />
                          <Button
                            class="fx-provider-save"
                            color="primary"
                            rounded="pill"
                            loading={providerSaving() === provider.id}
                            onClick={() => void saveProvider(provider)}
                          >
                            {t('admin.providers.save')}
                          </Button>
                        </div>
                        <Show when={Object.keys(provider.id_types ?? {}).length > 0}>
                          <div class="fx-provider-id-types d-flex flex-wrap align-start ga-3 mt-3">
                            <For each={Object.keys(provider.id_types ?? {})}>
                              {(mediaType) => (
                                <Select
                                  value={
                                    providerDrafts()[provider.id]?.id_types?.[mediaType] ?? CATALOG_ID_TYPE
                                  }
                                  onChange={(value) =>
                                    updateProviderIdType(provider.id, mediaType, String(value ?? CATALOG_ID_TYPE))
                                  }
                                  label={t('admin.providers.idTypeFor', { type: t(`type.${mediaType}`) })}
                                  items={idTypeOptionsFor(provider, mediaType)}
                                  density="compact"
                                  hideDetails
                                  class="fx-id-type-field"
                                />
                              )}
                            </For>
                          </div>
                        </Show>
                      </Show>
                    </Card>
                  )}
                </For>
              </div>
            </Match>
          </FlowSwitch>
        </section>
      </Show>

      <Show when={tab() === 'mappings'}>
        <section class="d-flex flex-column ga-4">
          <div class="fx-admin-actions-row d-flex flex-wrap justify-space-between ga-2">
            <Button variant="tonal" rounded="pill" prependIcon={mdiRefresh} onClick={() => void loadMappings()}>
              {t('common.refresh')}
            </Button>
            <Button color="primary" rounded="pill" prependIcon={mdiPlus} onClick={openCreateMapping}>
              {t('admin.mappings.add')}
            </Button>
          </div>
          <FlowSwitch>
            <Match when={mappingsLoading()}>
              <StatePanel kind="loading" body={t('app.loading')} />
            </Match>
            <Match when={mappingsError()}>
              <StatePanel kind="error" body={mappingsError()} showRetry onRetry={() => void loadMappings()} />
            </Match>
            <Match when={!mappings().length}>
              <StatePanel kind="empty" body={t('admin.mappings.noMappings')} />
            </Match>
            <Match when={true}>
              <Card class="fx-glass overflow-x-auto fx-desktop-table" disableRipple>
                <Table class="bg-transparent fx-admin-table fx-mappings-table">
                  <thead>
                    <tr>
                      <th>{t('admin.mappings.provider')}</th>
                      <th>{t('admin.mappings.titleRef')}</th>
                      <th>{t('common.type')}</th>
                      <th>
                        {t('admin.mappings.season')}/{t('admin.mappings.episode')}
                      </th>
                      <th>{t('admin.mappings.videoId')}</th>
                      <th>{t('admin.mappings.label')}</th>
                      <th>{t('admin.mappings.rightsSource')}</th>
                      <th>{t('common.status')}</th>
                      <th>{t('common.actions')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={visibleMappings()}>
                      {(mapping) => (
                        <tr>
                          <td>{mapping.provider_id}</td>
                          <td>
                            <code>{mapping.title_ref}</code>
                          </td>
                          <td>{mapping.type ? t(`type.${mapping.type}`) : '—'}</td>
                          <td>
                            {mapping.season ?? '—'} / {mapping.episode ?? '—'}
                          </td>
                          <td class="text-caption">{mapping.video_id}</td>
                          <td class="text-caption">
                            <div>{mapping.label || '—'}</div>
                            <Show when={mapping.is_trailer}>
                              <Chip size="x-small" color="warning" variant="tonal" class="mt-1">
                                {t('admin.mappings.trailer')}
                              </Chip>
                            </Show>
                          </td>
                          <td class="text-caption">{mapping.rights_source}</td>
                          <td>
                            <div class="d-flex flex-wrap ga-1">
                              <Chip size="x-small" color={mapping.active ? 'success' : 'default'} variant="tonal">
                                {mapping.active ? t('common.active') : t('common.inactive')}
                              </Chip>
                              <Show when={mapping.is_trailer}>
                                <Chip size="x-small" color="warning" variant="outlined">
                                  {t('admin.mappings.trailer')}
                                </Chip>
                              </Show>
                            </div>
                          </td>
                          <td>
                            <div class="d-flex flex-wrap ga-1">
                              <Button
                                size="small"
                                variant="tonal"
                                rounded="pill"
                                prependIcon={mdiPencil}
                                onClick={() => openEditMapping(mapping)}
                              >
                                {t('admin.mappings.edit')}
                              </Button>
                              <Button
                                size="small"
                                variant="tonal"
                                rounded="pill"
                                loading={mappingActiveBusy() === mapping.id}
                                onClick={() => void toggleMappingActive(mapping)}
                              >
                                {mapping.active ? t('admin.mappings.deactivate') : t('admin.mappings.activate')}
                              </Button>
                              <Button
                                size="small"
                                variant="tonal"
                                color="error"
                                rounded="pill"
                                prependIcon={mdiDelete}
                                onClick={() => deleteMapping(mapping)}
                              >
                                {t('common.delete')}
                              </Button>
                            </div>
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </Table>
              </Card>
              <div class="fx-mobile-list d-flex flex-column ga-3">
                <For each={visibleMappings()}>
                  {(mapping) => (
                    <div class="fx-mobile-card fx-glass pa-4">
                      <div class="d-flex flex-wrap align-center ga-2">
                        <span class="font-weight-bold">{mapping.provider_id}</span>
                        <Chip size="x-small" color={mapping.active ? 'success' : 'default'} variant="tonal">
                          {mapping.active ? t('common.active') : t('common.inactive')}
                        </Chip>
                        <Show when={mapping.is_trailer}>
                          <Chip size="x-small" color="warning" variant="outlined">
                            {t('admin.mappings.trailer')}
                          </Chip>
                        </Show>
                      </div>
                      <div class="fx-mobile-meta">
                        <div>
                          <span>{t('admin.mappings.titleRef')}</span>
                          <strong class="text-break">{mapping.title_ref}</strong>
                        </div>
                        <div>
                          <span>{t('common.type')}</span>
                          <strong>{mapping.type ? t(`type.${mapping.type}`) : '—'}</strong>
                        </div>
                        <Show when={mapping.type && mapping.type !== 'movie'}>
                          <div>
                            <span>
                              {t('admin.mappings.season')}/{t('admin.mappings.episode')}
                            </span>
                            <strong>
                              {mapping.season ?? '—'} / {mapping.episode ?? '—'}
                            </strong>
                          </div>
                        </Show>
                        <div>
                          <span>{t('admin.mappings.videoId')}</span>
                          <strong class="text-break">{mapping.video_id}</strong>
                        </div>
                        <Show when={mapping.label}>
                          <div>
                            <span>{t('admin.mappings.label')}</span>
                            <strong>{mapping.label}</strong>
                          </div>
                        </Show>
                        <div>
                          <span>{t('admin.mappings.rightsSource')}</span>
                          <strong>{mapping.rights_source}</strong>
                        </div>
                      </div>
                      <div class="d-flex flex-wrap ga-2 mt-3">
                        <Button
                          size="small"
                          variant="tonal"
                          rounded="pill"
                          prependIcon={mdiPencil}
                          onClick={() => openEditMapping(mapping)}
                        >
                          {t('admin.mappings.edit')}
                        </Button>
                        <Button
                          size="small"
                          variant="tonal"
                          rounded="pill"
                          loading={mappingActiveBusy() === mapping.id}
                          onClick={() => void toggleMappingActive(mapping)}
                        >
                          {mapping.active ? t('admin.mappings.deactivate') : t('admin.mappings.activate')}
                        </Button>
                        <Button
                          size="small"
                          variant="tonal"
                          color="error"
                          rounded="pill"
                          prependIcon={mdiDelete}
                          onClick={() => deleteMapping(mapping)}
                        >
                          {t('common.delete')}
                        </Button>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Match>
          </FlowSwitch>
          <Show when={mappings().length > mappingsVisible()}>
            <div class="d-flex justify-center">
              <Button variant="tonal" rounded="pill" onClick={() => setMappingsVisible((v) => v + 25)}>
                {t('common.loadMore')}
              </Button>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={tab() === 'stats'}>
        <section class="d-flex flex-column ga-4">
          <FlowSwitch>
            <Match when={statsLoading()}>
              <StatePanel kind="loading" body={t('app.loading')} />
            </Match>
            <Match when={statsError()}>
              <StatePanel kind="error" body={statsError()} showRetry onRetry={() => void loadStats()} />
            </Match>
            <Match when={true}>
              <div class="grid grid-cols-2 md:grid-cols-4 gap-4">
                <For each={statsCards()}>
                  {(card) => (
                    <Card class="fx-glass rounded-xl pa-4" disableRipple>
                      <div class="text-caption text-medium-emphasis">{card.label}</div>
                      <div class="text-h5 font-weight-bold mt-2">{formatNumber(Number(card.value), prefs.locale)}</div>
                    </Card>
                  )}
                </For>
              </div>
            </Match>
          </FlowSwitch>
        </section>
      </Show>

      <Show when={tab() === 'audit'}>
        <section class="d-flex flex-column ga-4">
          <div class="fx-admin-filter-row d-flex flex-wrap align-center ga-2">
            <TextField
              value={auditAction()}
              onValueChange={setAuditAction}
              label={t('admin.audit.filterAction')}
              hideDetails
              density="compact"
              class="fx-admin-search"
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  void loadAudit()
                }
              }}
            />
            <Button variant="tonal" rounded="pill" prependIcon={mdiRefresh} onClick={() => void loadAudit()}>
              {t('common.refresh')}
            </Button>
          </div>
          <FlowSwitch>
            <Match when={auditLoading()}>
              <StatePanel kind="loading" body={t('app.loading')} />
            </Match>
            <Match when={auditError()}>
              <StatePanel kind="error" body={auditError()} showRetry onRetry={() => void loadAudit()} />
            </Match>
            <Match when={!auditLogs().length}>
              <StatePanel kind="empty" body={t('admin.audit.noLogs')} />
            </Match>
            <Match when={true}>
              <Card class="fx-glass overflow-x-auto fx-desktop-table" disableRipple>
                <Table class="bg-transparent fx-admin-table fx-audit-table">
                  <thead>
                    <tr>
                      <th>{t('admin.audit.when')}</th>
                      <th>{t('admin.audit.action')}</th>
                      <th>{t('admin.audit.actor')}</th>
                      <th>{t('admin.audit.target')}</th>
                      <th>{t('common.type')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={visibleAuditLogs()}>
                      {(log) => (
                        <tr>
                          <td class="text-caption">{formatDateTime(log.created_at, prefs.locale)}</td>
                          <td>
                            <code>{log.action}</code>
                          </td>
                          <td class="text-caption">{log.actor_label ?? log.actor_type ?? '—'}</td>
                          <td class="text-caption">{log.target_label ?? log.target_id ?? '—'}</td>
                          <td class="text-caption">{log.target_type ?? '—'}</td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </Table>
              </Card>
              <div class="fx-mobile-list d-flex flex-column ga-3">
                <For each={visibleAuditLogs()}>
                  {(log) => (
                    <div class="fx-mobile-card fx-glass pa-4">
                      <div class="d-flex flex-wrap align-center justify-space-between ga-2">
                        <code class="fx-audit-action">{log.action}</code>
                        <span class="text-caption text-medium-emphasis">
                          {formatDateTime(log.created_at, prefs.locale)}
                        </span>
                      </div>
                      <div class="fx-mobile-meta">
                        <div>
                          <span>{t('admin.audit.actor')}</span>
                          <strong class="text-break">{log.actor_label ?? log.actor_type ?? '—'}</strong>
                        </div>
                        <div>
                          <span>{t('admin.audit.target')}</span>
                          <strong class="text-break">{log.target_label ?? log.target_id ?? '—'}</strong>
                        </div>
                        <div>
                          <span>{t('common.type')}</span>
                          <strong>{log.target_type ?? '—'}</strong>
                        </div>
                      </div>
                    </div>
                  )}
                </For>
              </div>
            </Match>
          </FlowSwitch>
          <Show when={auditLogs().length > auditVisible()}>
            <div class="d-flex justify-center">
              <Button variant="tonal" rounded="pill" onClick={() => setAuditVisible((v) => v + 25)}>
                {t('common.loadMore')}
              </Button>
            </div>
          </Show>
        </section>
      </Show>

      <Dialog open={userDialogOpen()} onOpenChange={setUserDialogOpen} maxWidth={520}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <h2 class="text-h6 mb-4">
            {userDialogMode() === 'create' ? t('admin.user.createTitle') : t('admin.user.editTitle')}
          </h2>
          <div class="d-flex flex-column ga-4">
            <TextField
              value={userForm().username}
              onValueChange={(value) => patchUserForm({ username: value })}
              label={t('admin.user.username')}
              maxlength={254}
            />
            <Select
              value={userForm().role}
              onChange={(value) => patchUserForm({ role: value as 'user' | 'admin' })}
              label={t('admin.user.role')}
              items={[
                { value: 'user', title: t('admin.user.roleUser') },
                { value: 'admin', title: t('admin.user.roleAdmin') },
              ]}
            />
            <Show when={userDialogMode() === 'create'}>
              <TextField
                value={userForm().password}
                onValueChange={(value) => patchUserForm({ password: value })}
                label={t('admin.user.passwordOptional')}
                hint={t('admin.user.tempPasswordHint')}
                persistentHint
                type="password"
              />
            </Show>
            <Show when={userDialogMode() === 'edit'}>
              <Switch
                checked={userForm().disabled}
                onChange={(checked) => patchUserForm({ disabled: checked })}
                label={t('admin.user.disabled')}
                color="error"
                hideDetails
              />
            </Show>
          </div>
          <div class="d-flex justify-end ga-2 mt-5">
            <Button variant="text" onClick={() => setUserDialogOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={userBusy()} onClick={() => void submitUser()}>
              {t('admin.user.save')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={resetOpen()} onOpenChange={setResetOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <div class="d-flex align-center ga-2 mb-3">
            <Icon icon={mdiKey} />
            <h2 class="text-h6">{t('admin.user.resetPassword')}</h2>
          </div>
          <TextField
            value={resetPasswordValue()}
            onValueChange={setResetPasswordValue}
            label={t('admin.user.newPassword')}
            type="password"
          />
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setResetOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={resetBusy()} onClick={() => void submitResetPassword()}>
              {t('common.save')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={mappingDialogOpen()} onOpenChange={setMappingDialogOpen} maxWidth={560}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <h2 class="text-h6 mb-4">
            {mappingDialogMode() === 'edit' ? t('admin.mappings.editTitle') : t('admin.mappings.add')}
          </h2>
          <div class="d-flex flex-column ga-3">
            <Select
              value={mappingForm().provider_id}
              onChange={(value) => patchMappingForm({ provider_id: value == null ? '' : String(value) })}
              label={t('admin.mappings.provider')}
              items={mappingProviders().map((p) => ({ value: p.id, title: p.name }))}
              hint={mappingProviders().length ? undefined : t('admin.mappings.providerUnsupported')}
              disabled={mappingDialogMode() === 'edit'}
              persistentHint
            />
            <TextField
              value={mappingForm().title_ref}
              onValueChange={(value) => patchMappingForm({ title_ref: value })}
              label={t('admin.mappings.titleRef')}
              hint={t('admin.mappings.titleRefHint')}
              disabled={mappingDialogMode() === 'edit'}
              persistentHint
            />
            <Select
              value={mappingForm().type}
              onChange={(value) => patchMappingForm({ type: value as MediaType })}
              label={t('common.type')}
              items={[
                { value: 'movie', title: t('type.movie') },
                { value: 'tv', title: t('type.tv') },
                { value: 'anime', title: t('type.anime') },
              ]}
              disabled={mappingDialogMode() === 'edit'}
            />
            <Show
              when={mappingForm().type !== 'movie'}
              fallback={<p class="text-caption text-medium-emphasis">{t('admin.mappings.movieHint')}</p>}
            >
              <div class="d-flex flex-column flex-sm-row ga-3">
                <TextField
                  value={String(mappingForm().season ?? '')}
                  onValueChange={(value) => patchMappingForm({ season: value })}
                  label={t('admin.mappings.season')}
                  type="number"
                  min="0"
                  hideDetails
                />
                <TextField
                  value={String(mappingForm().episode ?? '')}
                  onValueChange={(value) => patchMappingForm({ episode: value })}
                  label={t('admin.mappings.episode')}
                  type="number"
                  min="1"
                  hideDetails
                />
              </div>
            </Show>
            <TextField
              value={mappingForm().video_id}
              onValueChange={(value) => patchMappingForm({ video_id: value })}
              label={t('admin.mappings.videoId')}
            />
            <TextField
              value={mappingForm().url}
              onValueChange={(value) => patchMappingForm({ url: value })}
              label={t('admin.mappings.url')}
            />
            <TextField
              value={mappingForm().rights_source}
              onValueChange={(value) => patchMappingForm({ rights_source: value })}
              label={t('admin.mappings.rightsSource')}
            />
            <TextField
              value={mappingForm().rights_url}
              onValueChange={(value) => patchMappingForm({ rights_url: value })}
              label={t('admin.mappings.rightsUrl')}
            />
            <TextField
              value={mappingForm().label}
              onValueChange={(value) => patchMappingForm({ label: value })}
              label={t('admin.mappings.label')}
            />
            <Switch
              checked={mappingForm().is_trailer}
              onChange={(checked) => patchMappingForm({ is_trailer: checked })}
              label={t('admin.mappings.trailer')}
              color="primary"
              hideDetails
              inset
            />
            <Show when={mappingDialogMode() === 'edit'}>
              <Switch
                checked={mappingForm().active}
                onChange={(checked) => patchMappingForm({ active: checked })}
                label={t('common.active')}
                color="primary"
                hideDetails
                inset
              />
            </Show>
          </div>
          <div class="d-flex justify-end ga-2 mt-5">
            <Button variant="text" onClick={() => setMappingDialogOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={mappingBusy()} onClick={() => void submitMapping()}>
              {mappingDialogMode() === 'edit' ? t('common.save') : t('common.create')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={confirmOpen()} onOpenChange={setConfirmOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <Show when={confirmTitle()}>
            <h3 class="text-subtitle-1 font-weight-bold mb-2">{confirmTitle()}</h3>
          </Show>
          <p class="text-body-1">{confirmMessage()}</p>
          <div class="d-flex justify-end ga-2 mt-4">
            <Button variant="text" onClick={() => setConfirmOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="error" onClick={() => void runConfirm()}>
              {t('common.confirm')}
            </Button>
          </div>
        </Card>
      </Dialog>
    </div>
  )
}
