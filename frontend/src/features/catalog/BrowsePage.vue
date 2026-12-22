<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { mdiFilterVariant, mdiRefresh } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { refreshAos } from '@/plugins/aos'
import { usePreferencesStore } from '@/stores/preferences'
import StatePanel from '@/components/common/StatePanel.vue'
import TitleCard from '@/components/common/TitleCard.vue'
import TitleCardSkeleton from '@/components/common/TitleCardSkeleton.vue'
import type { MediaType, TitleCard as TitleCardType } from '@/lib/types'

interface BrowseResponse {
  items: TitleCardType[]
  page: number
  limit: number
  has_more?: boolean
  stale?: boolean
  source?: string
}

const props = defineProps<{ type: MediaType }>()
const { t } = useTypedI18n()
const prefs = usePreferencesStore()

const browseBaseKey = computed(() =>
  props.type === 'movie' ? 'catalog.movies' : props.type === 'tv' ? 'catalog.tv' : 'catalog.anime',
)

const items = ref<TitleCardType[]>([])
const loading = ref(true)
const loadingMore = ref(false)
const error = ref('')
const loadMoreError = ref('')
const stale = ref(false)
const page = ref(1)
const hasMore = ref(false)
const limit = 24
const loadMoreSentinel = ref<HTMLElement | null>(null)
let observer: InstanceType<typeof window.IntersectionObserver> | null = null
let disposed = false

const genres = ref<Array<{ id: string | number; name: string }>>([])
const genre = ref('all')
const sort = ref('popular-this-month')
const year = ref('all')
const mode = ref<'browse' | 'airing'>('browse')
const airingDate = ref<'today' | 'tomorrow'>('today')
const airingSort = ref('time')

const yearOptions = computed(() => {
  const current = new Date().getFullYear() + 1
  const years: string[] = []
  for (let y = current; y >= 1950; y--) years.push(String(y))
  return years
})

const sortOptions = computed(() => [
  { value: 'popular-this-month', title: t('catalog.sortPopular') },
  { value: 'top-rated', title: t('catalog.sortTopRated') },
  { value: 'newest', title: t('catalog.sortNewest') },
])

let requestSeq = 0

async function loadGenres(): Promise<void> {
  try {
    const response = await api.get<{ items: Array<{ id: string | number; name: string }> }>('/genres', {
      type: props.type,
    })
    genres.value = response.items ?? []
  } catch {
    genres.value = []
  }
}

function cardKey(item: TitleCardType): string {
  return `${item.type}-${item.simkl_id}`
}

function scheduleFill(): void {
  if (disposed || !hasMore.value || loading.value || loadingMore.value || loadMoreError.value) return
  window.requestAnimationFrame(() => {
    if (disposed || !hasMore.value || loading.value || loadingMore.value || loadMoreError.value) return
    const sentinel = loadMoreSentinel.value
    if (sentinel && sentinel.getBoundingClientRect().top <= window.innerHeight + 600) {
      void load(page.value + 1, true)
    }
  })
}

async function load(pageNumber = 1, append = false, manual = false): Promise<void> {
  if (append) {
    if (loading.value || loadingMore.value || !hasMore.value) return
    if (loadMoreError.value && !manual) return
  }
  const seq = ++requestSeq
  if (append) {
    loadingMore.value = true
    loadMoreError.value = ''
  } else {
    loading.value = true
    error.value = ''
    loadMoreError.value = ''
  }
  try {
    let response: BrowseResponse
    if (mode.value === 'airing' && props.type !== 'movie') {
      const airing = await api.get<{ items: TitleCardType[]; stale?: boolean }>('/airing', {
        type: props.type,
        date: airingDate.value,
        sort: airingSort.value,
      })
      response = { items: airing.items ?? [], page: 1, limit, has_more: false, stale: airing.stale }
    } else {
      response = await api.get<BrowseResponse>('/browse', {
        type: props.type,
        genre: genre.value,
        country: 'all',
        network: 'all',
        year: year.value,
        sort: sort.value,
        page: pageNumber,
        limit,
      })
    }
    if (seq !== requestSeq) return
    const incoming = response.items ?? []
    if (append) {
      const seen = new Set(items.value.map(cardKey))
      items.value = [...items.value, ...incoming.filter((item) => !seen.has(cardKey(item)))]
    } else {
      items.value = incoming
    }
    page.value = response.page ?? pageNumber
    hasMore.value = Boolean(response.has_more) && incoming.length > 0
    stale.value = Boolean(response.stale)
  } catch (err) {
    if (seq !== requestSeq) return
    if (append) {
      loadMoreError.value = translateError(t, err)
    } else {
      error.value = translateError(t, err)
      items.value = []
    }
  } finally {
    if (seq === requestSeq) {
      loading.value = false
      loadingMore.value = false
    }
    await nextTick()
    refreshAos(true)
    if (!append) setupObserver()
    scheduleFill()
  }
}

function applyFilters(): void {
  void load(1, false)
}

function setupObserver(): void {
  if (disposed || typeof window.IntersectionObserver === 'undefined' || !loadMoreSentinel.value) return
  observer?.disconnect()
  observer = new window.IntersectionObserver(
    (entries) => {
      if (entries.some((entry) => entry.isIntersecting)) {
        void load(page.value + 1, true)
      }
    },
    { rootMargin: '600px 0px' },
  )
  observer.observe(loadMoreSentinel.value)
}

watch(
  () => props.type,
  async () => {
    page.value = 1
    genre.value = 'all'
    year.value = 'all'
    sort.value = 'popular-this-month'
    mode.value = 'browse'
    await loadGenres()
    await load(1, false)
    await nextTick()
    observer?.disconnect()
    setupObserver()
  },
)

watch([genre, sort, year, airingDate, airingSort, mode], () => {
  if (mode.value === 'airing' && props.type === 'movie') return
  void load(1, false)
})

onMounted(async () => {
  await loadGenres()
  await load(1, false)
  await nextTick()
  setupObserver()
})

onBeforeUnmount(() => {
  disposed = true
  observer?.disconnect()
  observer = null
})
void prefs
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="fx-browse-head d-flex flex-wrap align-end justify-space-between ga-3" data-aos="animate__fadeInUp">
      <div>
        <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t(browseBaseKey) }}</h1>
      </div>
      <v-btn-toggle
        v-if="type !== 'movie'"
        v-model="mode"
        mandatory
        density="compact"
        rounded="pill"
        color="primary"
        variant="outlined"
        class="fx-browse-toggle"
      >
        <v-btn :value="'browse'" size="small">{{ t(browseBaseKey) }}</v-btn>
        <v-btn :value="'airing'" size="small">{{ t('catalog.airing') }}</v-btn>
      </v-btn-toggle>
    </div>

    <v-card class="fx-glass pa-3 pa-sm-4" elevation="0">
      <div class="fx-filter-bar d-flex flex-wrap align-center ga-3">
        <v-icon :icon="mdiFilterVariant" class="fx-filter-icon text-medium-emphasis" />
        <template v-if="mode === 'browse' || type === 'movie'">
          <v-select
            v-model="genre"
            :items="[{ id: 'all', name: t('catalog.allGenres') }, ...genres]"
            item-title="name"
            item-value="id"
            :label="t('catalog.genre')"
            density="compact"
            hide-details
            class="fx-filter-select"
            @update:model-value="applyFilters"
          />
          <v-select
            v-model="sort"
            :items="sortOptions"
            :label="t('catalog.sort')"
            density="compact"
            hide-details
            class="fx-filter-select"
            @update:model-value="applyFilters"
          />
          <v-select
            v-model="year"
            :items="[
              { value: 'all', title: t('catalog.allYears') },
              ...yearOptions.map((y) => ({ value: y, title: y })),
            ]"
            :label="t('catalog.year')"
            density="compact"
            hide-details
            class="fx-filter-select"
            @update:model-value="applyFilters"
          />
        </template>
        <template v-else>
          <v-btn
            :variant="airingDate === 'today' ? 'flat' : 'tonal'"
            :color="airingDate === 'today' ? 'primary' : undefined"
            size="small"
            rounded="pill"
            class="fx-airing-day"
            @click="airingDate = 'today'"
          >
            {{ t('catalog.airingToday') }}
          </v-btn>
          <v-btn
            :variant="airingDate === 'tomorrow' ? 'flat' : 'tonal'"
            :color="airingDate === 'tomorrow' ? 'primary' : undefined"
            size="small"
            rounded="pill"
            class="fx-airing-day"
            @click="airingDate = 'tomorrow'"
          >
            {{ t('catalog.airingTomorrow') }}
          </v-btn>
          <v-select
            v-model="airingSort"
            :items="[
              { value: 'time', title: t('catalog.sortTime') },
              { value: 'rank', title: t('catalog.sortRank') },
              { value: 'popularity', title: t('catalog.sortPopular') },
            ]"
            :label="t('catalog.sort')"
            density="compact"
            hide-details
            class="fx-filter-select"
          />
        </template>
        <v-btn
          variant="tonal"
          size="small"
          rounded="pill"
          class="fx-filter-refresh"
          :prepend-icon="mdiRefresh"
          :aria-label="t('common.refresh')"
          @click="load(1, false)"
        >
          {{ t('common.refresh') }}
        </v-btn>
      </div>
    </v-card>

    <v-alert v-if="stale" type="info" variant="tonal" density="compact">{{ t('common.staleData') }}</v-alert>

    <StatePanel v-if="loading" kind="loading" :body="t('app.loading')">
      <template #loading>
        <div
          class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6 w-full mt-4"
        >
          <TitleCardSkeleton v-for="i in 12" :key="i" />
        </div>
      </template>
    </StatePanel>
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="load(1, false)" />
    <StatePanel v-else-if="!items.length" kind="empty" :body="t('catalog.empty')" />
    <template v-else>
      <div
        class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6"
      >
        <TitleCard
          v-for="(item, index) in items"
          :key="`${item.type}-${item.simkl_id}`"
          :title="item"
          :aos-delay="(index % 6) * 50"
        />
      </div>
      <div
        v-if="loadingMore"
        class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 gap-x-3 gap-y-5 sm:gap-x-4 sm:gap-y-6"
        aria-hidden="true"
      >
        <TitleCardSkeleton v-for="i in 6" :key="`more-${i}`" />
      </div>
      <div v-if="loadMoreError" class="d-flex flex-column align-center ga-3 py-4">
        <v-alert type="error" variant="tonal" density="compact">{{ loadMoreError }}</v-alert>
        <v-btn variant="tonal" rounded="pill" @click="load(page + 1, true, true)">
          {{ t('common.retry') }}
        </v-btn>
      </div>
      <div v-if="mode !== 'airing'" ref="loadMoreSentinel" style="height: 1px; width: 100%" aria-hidden="true" />
    </template>
  </div>
</template>

<style scoped>
.fx-filter-select {
  min-width: 190px;
  max-width: 230px;
  flex: 1 1 190px;
}
@media (max-width: 959px) {
  .fx-filter-icon {
    display: none;
  }
}
@media (max-width: 599px) {
  .fx-browse-head {
    align-items: stretch !important;
  }
  .fx-browse-toggle {
    width: 100%;
  }
  .fx-browse-toggle .v-btn {
    flex: 1 1 0;
  }
  .fx-filter-bar {
    align-items: stretch !important;
    gap: 10px !important;
  }
  .fx-filter-icon {
    display: none;
  }
  .fx-filter-select {
    flex: 1 1 100%;
    width: 100%;
    max-width: none;
    min-width: 0;
  }
  .fx-airing-day {
    flex: 1 1 0;
  }
  .fx-filter-refresh {
    width: 100%;
  }
}
</style>
