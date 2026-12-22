<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { mdiClose, mdiFilmstrip, mdiMagnify, mdiStar } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import type { MediaType, Paged } from '@/lib/types'

interface SearchResponseLike extends Paged<import('@/lib/types').TitleCard> {
  query?: string
  stale?: boolean
}

type SearchType = 'all' | MediaType

const open = defineModel<boolean>({ default: false })
const { t } = useTypedI18n()
const router = useRouter()
const prefs = usePreferencesStore()

const query = ref('')
const type = ref<SearchType>('all')
const results = ref<SearchResponseLike['items']>([])
const loading = ref(false)
const error = ref('')
const searched = ref(false)
const stale = ref(false)
const inputRef = ref<{ focus?: () => void } | null>(null)

let debounceTimer: ReturnType<typeof setTimeout> | null = null
let controller: AbortController | null = null
let requestSeq = 0

const typeOptions: Array<{ value: SearchType; labelKey: 'search.typeAll' | 'type.movie' | 'type.tv' | 'type.anime' }> =
  [
    { value: 'all', labelKey: 'search.typeAll' },
    { value: 'movie', labelKey: 'type.movie' },
    { value: 'tv', labelKey: 'type.tv' },
    { value: 'anime', labelKey: 'type.anime' },
  ]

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
    results.value = []
    searched.value = false
    loading.value = false
    error.value = ''
    stale.value = false
    return
  }
  cancelPending()
  const requestId = ++requestSeq
  const currentController = new AbortController()
  controller = currentController
  loading.value = true
  error.value = ''
  stale.value = false
  try {
    const response = await api.get<SearchResponseLike>(
      '/search',
      { q: cleaned, type: searchType, page: 1, limit: 24 },
      currentController.signal,
    )
    if (requestId !== requestSeq) return
    results.value = response.items
    stale.value = Boolean(response.stale)
    searched.value = true
  } catch (err) {
    if ((err as Error)?.name === 'AbortError') return
    if (requestId !== requestSeq) return
    error.value = translateError(t, err)
    results.value = []
    searched.value = true
  } finally {
    if (requestId === requestSeq) loading.value = false
  }
}

watch([query, type], ([term, searchType]) => {
  if (debounceTimer) clearTimeout(debounceTimer)
  requestSeq++
  cancelPending()
  loading.value = false
  error.value = ''
  stale.value = false
  const cleaned = term.trim()
  if (cleaned.length < 2) {
    results.value = []
    searched.value = false
    return
  }
  debounceTimer = setTimeout(() => void runSearch(cleaned, searchType), 400)
})

watch(open, async (value) => {
  if (value) {
    await nextTick()
    inputRef.value?.focus?.()
  } else {
    cancelPending()
  }
})

function goToResult(item: SearchResponseLike['items'][number]): void {
  open.value = false
  void router.push({ name: 'title', params: { type: item.type, simklId: String(item.simkl_id) } })
}

function retry(): void {
  void runSearch(query.value, type.value)
}

function onKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault()
    open.value = true
  }
}

onMounted(() => window.addEventListener('keydown', onKeydown))
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeydown)
  requestSeq++
  cancelPending()
})
</script>

<template>
  <v-dialog v-model="open" max-width="760" scrollable class="fx-search-dialog" :transition="false">
    <v-card class="fx-glass-strong overflow-hidden">
      <div class="d-flex align-center ga-2 pa-3 pa-sm-4">
        <v-text-field
          ref="inputRef"
          v-model="query"
          :placeholder="t('search.placeholder')"
          :aria-label="t('search.title')"
          :prepend-inner-icon="mdiMagnify"
          :append-inner-icon="query ? mdiClose : undefined"
          hide-details
          autofocus
          clearable
          @click:append-inner="query = ''"
        />
        <v-btn variant="text" :icon="mdiClose" :aria-label="t('search.closeSearch')" @click="open = false" />
      </div>
      <div class="px-4 pb-3 d-flex flex-wrap align-center ga-2">
        <v-chip
          v-for="opt in typeOptions"
          :key="opt.value"
          :color="type === opt.value ? 'primary' : undefined"
          :variant="type === opt.value ? 'flat' : 'outlined'"
          size="small"
          link
          @click="type = opt.value"
        >
          {{ t(opt.labelKey) }}
        </v-chip>
        <v-spacer />
        <span class="text-caption text-medium-emphasis">{{ t('search.shortcut') }}</span>
      </div>
      <v-divider />

      <div class="fx-search-body overflow-y-auto">
        <v-alert v-if="stale" type="info" variant="tonal" density="compact" class="ma-3">{{
          t('common.staleData')
        }}</v-alert>
        <div v-if="query.trim().length < 2" class="pa-6 text-center text-body-2 text-medium-emphasis">
          {{ t('search.hint') }}
        </div>
        <div v-else-if="loading" class="pa-6 d-flex justify-center">
          <v-progress-circular indeterminate color="primary" />
        </div>
        <div v-else-if="error" class="pa-4 d-flex flex-column align-stretch ga-2">
          <v-alert type="error" variant="tonal" density="compact" class="fx-search-error">{{ error }}</v-alert>
          <v-btn size="small" variant="tonal" rounded="pill" block @click="retry">{{ t('common.retry') }}</v-btn>
        </div>
        <div v-else-if="searched && !results.length" class="pa-6 text-center text-body-2 text-medium-emphasis">
          {{ t('search.empty', { query: query.trim() }) }}
        </div>
        <v-list v-else-if="results.length" lines="two" bg-color="transparent">
          <v-list-item
            v-for="item in results"
            :key="`${item.type}-${item.simkl_id}`"
            rounded="lg"
            link
            @click="goToResult(item)"
          >
            <template #prepend>
              <div class="fx-search-poster">
                <v-img
                  v-if="item.poster_url"
                  :src="item.poster_url"
                  :alt="item.title"
                  width="64"
                  height="96"
                  cover
                  rounded="md"
                  class="flex-grow-0"
                />
                <div v-else class="fx-search-fallback d-flex align-center justify-center">
                  <v-icon :icon="mdiFilmstrip" size="20" />
                </div>
              </div>
            </template>
            <v-list-item-title class="font-weight-bold">{{ item.title }}</v-list-item-title>
            <v-list-item-subtitle class="d-flex flex-wrap align-center ga-2 mt-1">
              <span>{{ t(`type.${item.type}`) }}</span>
              <span v-if="item.year">· {{ item.year }}</span>
              <span v-if="item.rating !== null && item.rating !== undefined" class="d-inline-flex align-center ga-1">
                · <v-icon :icon="mdiStar" size="13" color="warning" />
                {{ formatNumber(item.rating, prefs.locale) }}
              </span>
            </v-list-item-subtitle>
          </v-list-item>
        </v-list>
      </div>
    </v-card>
  </v-dialog>
</template>

<style scoped>
.fx-search-body {
  max-height: min(62vh, 560px);
}
.fx-search-poster {
  flex: 0 0 auto;
  margin-inline-end: 16px;
}
.fx-search-fallback {
  width: 64px;
  height: 96px;
  border-radius: 8px;
  background: rgb(var(--v-theme-surface0));
}
.border-t {
  border-top: 1px solid rgba(var(--v-theme-overlay0), 0.2);
}
.fx-search-error :deep(.v-alert__content) {
  overflow-wrap: anywhere;
  line-height: 1.45;
}
</style>
