<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { mdiArrowLeft, mdiDelete, mdiRefresh, mdiServer } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { formatDateTime, formatNumber, formatPercent } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import type { SimklStatus } from '@/lib/types'

const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const ui = useUiStore()

const status = ref<SimklStatus | null>(null)
const loading = ref(true)
const error = ref('')

const refreshType = ref<'movie' | 'tv' | 'anime'>('movie')
const refreshId = ref('')
const refreshError = ref('')
const refreshBusy = ref(false)
const clearBusy = ref(false)

const confirmClearOpen = ref(false)

const cacheCards = computed(() => {
  const c = status.value?.cache
  if (!c) return []
  return [
    { label: t('admin.simkl.cacheHitRate'), value: formatPercent(c.hit_rate ?? null, prefs.locale) },
    { label: t('admin.simkl.hits'), value: formatNumber(c.hits ?? 0, prefs.locale) },
    { label: t('admin.simkl.misses'), value: formatNumber(c.misses ?? 0, prefs.locale) },
    { label: t('admin.simkl.memoryEntries'), value: formatNumber(c.memory_entries ?? 0, prefs.locale) },
    { label: t('admin.simkl.dbRows'), value: formatNumber(c.db_rows ?? 0, prefs.locale) },
    { label: t('admin.simkl.callsToday'), value: formatNumber(status.value?.calls_today ?? 0, prefs.locale) },
  ]
})

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    status.value = await api.get<SimklStatus>('/admin/simkl/status')
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}

async function refreshTitle(): Promise<void> {
  const id = refreshId.value.trim()
  refreshError.value = ''
  if (!/^\d+$/.test(id)) {
    refreshError.value = t('admin.simkl.refreshIdInvalid')
    return
  }
  refreshBusy.value = true
  try {
    await api.post('/admin/simkl/refresh', { type: refreshType.value, simkl_id: id })
    ui.notify(t('admin.simkl.refreshDone'), 'success')
    await load()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    refreshBusy.value = false
  }
}

function askClearCache(): void {
  confirmClearOpen.value = true
}

async function clearCache(): Promise<void> {
  confirmClearOpen.value = false
  clearBusy.value = true
  try {
    const response = await api.post<{ cleared_memory_entries?: number; cleared_db_rows?: number }>(
      '/admin/simkl/cache/clear',
      {
        scope: 'all',
      },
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
    clearBusy.value = false
  }
}

onMounted(() => void load())
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="fx-page-header d-flex flex-wrap align-start justify-space-between ga-3">
      <div class="fx-page-heading d-flex align-start ga-2">
        <v-btn variant="text" :icon="mdiArrowLeft" to="/admin" :aria-label="t('admin.backToAdmin')" />
        <div class="min-w-0">
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('admin.simkl.title') }}</h1>
        </div>
      </div>
      <v-btn class="fx-page-action" variant="tonal" rounded="pill" :prepend-icon="mdiRefresh" @click="load">{{
        t('common.refresh')
      }}</v-btn>
    </div>

    <StatePanel v-if="loading" kind="loading" :body="t('admin.simkl.loading')" />
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="load" />

    <template v-else-if="status">
      <div class="d-flex flex-wrap align-center ga-3">
        <v-chip :color="status.configured ? 'success' : 'error'" variant="tonal" :prepend-icon="mdiServer">
          {{ status.configured ? t('admin.simkl.configured') : t('admin.simkl.notConfigured') }}
        </v-chip>
        <v-chip :color="status.paused_until ? 'warning' : 'default'" variant="tonal">
          {{
            status.paused_until
              ? `${t('admin.simkl.pausedUntil')}: ${formatDateTime(status.paused_until, prefs.locale)}`
              : t('admin.simkl.notPaused')
          }}
        </v-chip>
        <span class="text-caption text-medium-emphasis">
          {{ t('admin.simkl.lastSuccess') }}:
          {{ status.last_success_at ? formatDateTime(status.last_success_at, prefs.locale) : '—' }}
        </span>
      </div>

      <div class="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-6 gap-3 sm:gap-4">
        <v-card v-for="card in cacheCards" :key="card.label" class="fx-glass rounded-xl pa-3 pa-sm-4" elevation="0">
          <div class="fx-stat-label text-caption text-medium-emphasis">{{ card.label }}</div>
          <div class="text-h6 font-weight-bold mt-2">{{ card.value }}</div>
        </v-card>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
        <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
          <h2 class="text-subtitle-1 font-weight-bold mb-3">{{ t('admin.simkl.refreshTitle') }}</h2>
          <div class="fx-simkl-form d-flex flex-column flex-sm-row ga-3 align-start">
            <v-select
              v-model="refreshType"
              :label="t('admin.simkl.refreshType')"
              :items="[
                { value: 'movie', title: t('type.movie') },
                { value: 'tv', title: t('type.tv') },
                { value: 'anime', title: t('type.anime') },
              ]"
              density="compact"
              hide-details
              class="fx-simkl-type"
            />
            <v-text-field
              v-model="refreshId"
              :label="t('admin.simkl.refreshId')"
              :error-messages="refreshError"
              density="compact"
              inputmode="numeric"
              class="fx-simkl-id"
              @update:model-value="refreshError = ''"
              @keyup.enter="refreshTitle"
            />
            <v-btn
              class="fx-simkl-refresh-btn"
              color="primary"
              rounded="pill"
              :loading="refreshBusy"
              :prepend-icon="mdiRefresh"
              @click="refreshTitle"
            >
              {{ t('admin.simkl.refresh') }}
            </v-btn>
          </div>
        </v-card>

        <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
          <div class="d-flex flex-wrap align-center justify-space-between ga-3">
            <div>
              <h2 class="text-subtitle-1 font-weight-bold">{{ t('admin.simkl.clearCache') }}</h2>
              <p class="text-body-2 text-medium-emphasis mt-1">
                {{ t('admin.simkl.recent429') }}: {{ status.recent_429?.count ?? 0 }}
              </p>
            </div>
            <v-btn
              color="error"
              variant="tonal"
              rounded="pill"
              :loading="clearBusy"
              :prepend-icon="mdiDelete"
              @click="askClearCache"
            >
              {{ t('admin.simkl.clearCache') }}
            </v-btn>
          </div>
          <div v-if="status.recent_429?.events?.length" class="d-flex flex-column ga-1 mt-3">
            <div
              v-for="(evt, idx) in status.recent_429.events.slice(0, 5)"
              :key="idx"
              class="text-caption text-medium-emphasis"
            >
              {{ evt.at ? formatDateTime(evt.at, prefs.locale) : '—' }} · {{ evt.endpoint ?? '—' }} ·
              {{ evt.retry_after_seconds ?? 0 }}s
            </div>
          </div>
        </v-card>
      </div>

      <v-card v-if="status.capabilities" class="fx-glass rounded-xl pa-4" elevation="0">
        <h2 class="text-subtitle-2 font-weight-bold mb-2">{{ t('admin.simkl.capabilities') }}</h2>
        <div class="d-flex flex-wrap ga-2">
          <v-chip v-for="(value, key) in status.capabilities" :key="key" size="small" variant="outlined">
            {{ key }}: {{ String(value) }}
          </v-chip>
        </div>
      </v-card>
    </template>

    <v-dialog v-model="confirmClearOpen" max-width="440">
      <v-card class="fx-glass-strong pa-5">
        <p class="text-body-1">{{ t('admin.simkl.clearCacheConfirm') }}</p>
        <div class="d-flex justify-end ga-2 mt-4">
          <v-btn variant="text" @click="confirmClearOpen = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="error" :loading="clearBusy" @click="clearCache">{{ t('admin.simkl.clearCache') }}</v-btn>
        </div>
      </v-card>
    </v-dialog>
  </div>
</template>

<style scoped>
.fx-simkl-type {
  min-width: 130px;
  max-width: 160px;
}
.fx-page-heading {
  flex: 1 1 260px;
  min-width: 0;
}
.fx-page-heading .v-btn {
  flex: 0 0 auto;
}
@media (max-width: 599px) {
  .fx-page-header {
    align-items: stretch !important;
  }
  .fx-page-heading {
    flex: 1 1 100%;
  }
  .fx-page-action {
    width: 100%;
  }
  .fx-stat-label {
    font-size: 11px;
    line-height: 1.3;
  }
  .fx-simkl-form {
    align-items: stretch !important;
  }
  .fx-simkl-type,
  .fx-simkl-id {
    flex: 0 0 auto;
    width: 100%;
    min-width: 0;
    max-width: none;
  }
  .fx-simkl-refresh-btn {
    width: 100%;
  }
}
</style>
