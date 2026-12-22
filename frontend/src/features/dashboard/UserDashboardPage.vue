<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import {
  mdiApi,
  mdiArrowDown,
  mdiArrowUp,
  mdiCheckCircle,
  mdiDelete,
  mdiLockReset,
  mdiPencil,
  mdiPlus,
  mdiSort,
} from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { MIN_PASSWORD_LENGTH } from '@/lib/validation'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { refreshAos } from '@/plugins/aos'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import StatePanel from '@/components/common/StatePanel.vue'
import TitleCard from '@/components/common/TitleCard.vue'
import CategoryPickerDialog from '@/components/common/CategoryPickerDialog.vue'
import type { CategoryView, FavoriteView, Paged } from '@/lib/types'
import { ACCENT_KEYS, THEME_MODES, type AccentKey, type ThemeMode } from '@/theme'
import type { Locale } from '@/i18n'

type Tab = 'favorites' | 'settings'
type FavoriteSort = 'recent' | 'last_watch' | 'alphabetical' | 'release_date'

const { t } = useTypedI18n()
const auth = useAuthStore()
const prefs = usePreferencesStore()
const ui = useUiStore()

const tab = ref<Tab>('favorites')
const loading = ref(true)
const error = ref('')

const categories = ref<CategoryView[]>([])
const favorites = ref<FavoriteView[]>([])
const favoriteFilter = ref<string>('all')
const favoriteSort = ref<FavoriteSort>('recent')
const favoritesPage = ref(1)
const favoritesHasMore = ref(false)
const favoritesLoadingMore = ref(false)

const pickerOpen = ref(false)
const pickerTarget = ref<FavoriteView | null>(null)

const categoryDialog = ref(false)
const categoryDialogMode = ref<'create' | 'rename'>('create')
const categoryDialogTarget = ref<CategoryView | null>(null)
const categoryName = ref('')
const categoryBusy = ref(false)

const confirmOpen = ref(false)
const confirmMessage = ref('')
const confirmAction = ref<(() => Promise<void>) | null>(null)

const currentPassword = ref('')
const newPassword = ref('')
const confirmPassword = ref('')
const passwordBusy = ref(false)

const accentLabels: Record<AccentKey, string> = {
  rosewater: 'theme.accentRosewater',
  flamingo: 'theme.accentFlamingo',
  pink: 'theme.accentPink',
  mauve: 'theme.accentMauve',
  red: 'theme.accentRed',
  peach: 'theme.accentPeach',
  yellow: 'theme.accentYellow',
  green: 'theme.accentGreen',
  teal: 'theme.accentTeal',
  sky: 'theme.accentSky',
  blue: 'theme.accentBlue',
  lavender: 'theme.accentLavender',
}

const themeOptions = computed(() =>
  THEME_MODES.map((mode) => ({
    value: mode,
    title: mode === 'system' ? t('theme.system') : t(`theme.${mode}`),
  })),
)
const accentOptions = computed(() =>
  ACCENT_KEYS.map((key) => ({ value: key, title: t(accentLabels[key] as 'theme.accentMauve') })),
)
const localeOptions = computed(() => [
  { value: 'en', title: t('lang.en') },
  { value: 'km', title: t('lang.km') },
])
const favoriteSortOptions = computed(() => [
  { value: 'recent', title: t('dashboard.sortRecent') },
  { value: 'last_watch', title: t('dashboard.sortLastWatch') },
  { value: 'alphabetical', title: t('dashboard.sortAlphabetical') },
  { value: 'release_date', title: t('dashboard.sortReleaseDate') },
])

const customCategories = computed(() =>
  categories.value
    .filter((c) => !c.is_default)
    .slice()
    .sort((a, b) => a.sort_order - b.sort_order || a.name.localeCompare(b.name)),
)

function categoryLabel(category: CategoryView): string {
  return category.is_default ? t('title.defaultCategory') : category.name
}

async function loadCategories(): Promise<void> {
  const response = await api.get<{ items: CategoryView[] }>('/categories')
  categories.value = response.items ?? []
}

async function loadFavorites(reset = true): Promise<void> {
  if (reset) favoritesPage.value = 1
  else favoritesLoadingMore.value = true
  try {
    const pageNumber = reset ? 1 : favoritesPage.value + 1
    const query: Record<string, string | number> = { limit: 50, page: pageNumber }
    if (favoriteFilter.value !== 'all') query.category_id = favoriteFilter.value
    query.sort = favoriteSort.value
    const response = await api.get<Paged<FavoriteView>>('/favorites', query)
    const items = response.items ?? []
    favorites.value = reset ? items : [...favorites.value, ...items]
    favoritesPage.value = response.page ?? pageNumber
    favoritesHasMore.value = Boolean(response.has_more)
    await nextTick()
    refreshAos(true)
  } finally {
    favoritesLoadingMore.value = false
  }
}

function loadMoreFavorites(): void {
  void loadFavorites(false).catch((err) => ui.notify(translateError(t, err), 'error'))
}

async function loadAll(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    await loadCategories()
    await loadFavorites(true)
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
    await nextTick()
    refreshAos(true)
  }
}

watch([favoriteFilter, favoriteSort], () => {
  void loadFavorites(true).catch((err) => ui.notify(translateError(t, err), 'error'))
})

watch(tab, async (value) => {
  if (value !== 'favorites') return
  await nextTick()
  refreshAos(true)
})

function openCategoryPicker(item: FavoriteView): void {
  pickerTarget.value = item
  pickerOpen.value = true
}

function onFavoriteCardUpdated(titleRefValue: string, favorited: boolean): void {
  if (!favorited) favorites.value = favorites.value.filter((item) => item.title_ref !== titleRefValue)
}

async function onCategoriesSaved(): Promise<void> {
  try {
    await Promise.all([loadFavorites(true), loadCategories()])
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  }
}

function openCreateCategory(): void {
  categoryDialogMode.value = 'create'
  categoryDialogTarget.value = null
  categoryName.value = ''
  categoryDialog.value = true
}

function openRenameCategory(category: CategoryView): void {
  categoryDialogMode.value = 'rename'
  categoryDialogTarget.value = category
  categoryName.value = category.name
  categoryDialog.value = true
}

async function submitCategoryDialog(): Promise<void> {
  const name = categoryName.value.trim()
  if (!name) return
  categoryBusy.value = true
  try {
    if (categoryDialogMode.value === 'create') {
      await api.post<CategoryView>('/categories', { name })
      ui.notify(t('favorites.categoryCreated'), 'success')
    } else if (categoryDialogTarget.value) {
      await api.patch<CategoryView>(`/categories/${categoryDialogTarget.value.id}`, { name })
      ui.notify(t('favorites.categoryRenamed'), 'success')
    }
    categoryDialog.value = false
    await loadCategories()
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    categoryBusy.value = false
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

function deleteCategory(category: CategoryView): void {
  askConfirm(t('favorites.deleteConfirm', { name: categoryLabel(category) }), async () => {
    try {
      await api.delete(`/categories/${category.id}`)
      ui.notify(t('favorites.categoryDeleted'), 'success')
      if (favoriteFilter.value === category.id) favoriteFilter.value = 'all'
      await Promise.all([loadCategories(), loadFavorites()])
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  })
}

async function reorderCategory(category: CategoryView, delta: number): Promise<void> {
  const list = customCategories.value.slice()
  const index = list.findIndex((c) => c.id === category.id)
  const target = index + delta
  if (index < 0 || target < 0 || target >= list.length) return
  const [moved] = list.splice(index, 1)
  list.splice(target, 0, moved)
  const defaultCat = categories.value.find((c) => c.is_default)
  const ids = [...(defaultCat ? [defaultCat.id] : []), ...list.map((c) => c.id)]
  try {
    const response = await api.put<{ items: CategoryView[] }>('/categories/reorder', { category_ids: ids })
    categories.value = response.items ?? categories.value
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  }
}

function onThemeChange(value: ThemeMode): void {
  prefs.setTheme(value)
  ui.notify(t('dashboard.settingsSaved'), 'success')
}
function onAccentChange(value: AccentKey): void {
  prefs.setAccent(value)
  ui.notify(t('dashboard.settingsSaved'), 'success')
}
function onLocaleChange(value: Locale): void {
  prefs.setLocale(value)
  ui.notify(t('dashboard.settingsSaved'), 'success')
}

async function changePassword(): Promise<void> {
  if (newPassword.value.length < MIN_PASSWORD_LENGTH) {
    ui.notify(t('auth.passwordHint'), 'error')
    return
  }
  if (newPassword.value !== confirmPassword.value) {
    ui.notify(t('auth.passwordsMismatch'), 'error')
    return
  }
  passwordBusy.value = true
  try {
    await auth.changePassword(currentPassword.value, newPassword.value)
    currentPassword.value = ''
    newPassword.value = ''
    confirmPassword.value = ''
    ui.notify(t('auth.passwordChanged'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    passwordBusy.value = false
  }
}

onMounted(() => void loadAll())
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="d-flex flex-wrap align-end justify-space-between ga-3">
      <div>
        <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('dashboard.title') }}</h1>
        <p v-if="auth.user" class="text-body-2 text-medium-emphasis mt-1">
          {{ t('dashboard.accountInfo', { username: auth.user.username }) }}
        </p>
      </div>
      <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiApi" to="/api-access">{{
        t('dashboard.goToApiAccess')
      }}</v-btn>
    </div>

    <v-card class="fx-glass pa-2 pa-sm-3 fx-dash-tabs" elevation="0">
      <v-tabs v-model="tab" color="primary">
        <v-tab value="favorites">{{ t('dashboard.favoritesTab') }}</v-tab>
        <v-tab value="settings">{{ t('dashboard.settingsTab') }}</v-tab>
      </v-tabs>
    </v-card>

    <StatePanel v-if="loading" kind="loading" :body="t('favorites.loading')" />
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="loadAll" />

    <template v-else>
      <section v-if="tab === 'favorites'" class="d-flex flex-column flex-lg-row ga-4">
        <div class="flex-grow-1 min-w-0 d-flex flex-column ga-4">
          <div class="fx-fav-controls d-flex flex-wrap align-center ga-2">
            <v-chip
              :color="favoriteFilter === 'all' ? 'primary' : undefined"
              :variant="favoriteFilter === 'all' ? 'flat' : 'outlined'"
              link
              @click="favoriteFilter = 'all'"
            >
              {{ t('common.all') }}
            </v-chip>
            <v-chip
              v-for="category in categories"
              :key="category.id"
              :color="favoriteFilter === category.id ? 'primary' : undefined"
              :variant="favoriteFilter === category.id ? 'flat' : 'outlined'"
              link
              @click="favoriteFilter = category.id"
            >
              {{ categoryLabel(category) }}
            </v-chip>
            <v-spacer />
            <v-select
              v-model="favoriteSort"
              :items="favoriteSortOptions"
              :label="t('dashboard.sortBy')"
              :prepend-inner-icon="mdiSort"
              density="compact"
              hide-details
              class="fx-favorites-sort"
            />
          </div>

          <StatePanel v-if="!favorites.length" kind="empty" :body="t('favorites.empty')" />
          <div v-else class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 gap-3 sm:gap-4">
            <div v-for="(fav, index) in favorites" :key="fav.title_ref" class="d-flex flex-column ga-2">
              <TitleCard
                v-if="fav.title"
                :title="fav.title"
                :favorite="true"
                aos-animation="animate__fadeIn"
                :aos-delay="(index % 6) * 50"
                @favorite-updated="onFavoriteCardUpdated(fav.title_ref, $event)"
              />
              <v-card v-else class="fx-glass pa-4" elevation="0">
                <div class="font-weight-bold">{{ fav.title_ref }}</div>
                <div class="text-caption text-medium-emphasis">{{ t(`type.${fav.type}`) }}</div>
              </v-card>
              <v-btn
                variant="tonal"
                size="small"
                rounded="pill"
                :prepend-icon="mdiPencil"
                @click="openCategoryPicker(fav)"
              >
                {{ t('title.categories') }}
              </v-btn>
            </div>
          </div>
          <div v-if="favoritesHasMore && favorites.length" class="d-flex justify-center">
            <v-btn variant="tonal" rounded="pill" :loading="favoritesLoadingMore" @click="loadMoreFavorites">
              {{ favoritesLoadingMore ? t('common.loadingMore') : t('common.loadMore') }}
            </v-btn>
          </div>
        </div>

        <aside class="fx-category-panel flex-shrink-0">
          <v-card class="fx-glass rounded-xl pa-4" elevation="0">
            <div class="d-flex align-center justify-space-between mb-3">
              <h2 class="text-subtitle-1 font-weight-bold">{{ t('favorites.categoriesTitle') }}</h2>
              <v-btn
                size="small"
                color="primary"
                variant="tonal"
                rounded="pill"
                :prepend-icon="mdiPlus"
                @click="openCreateCategory"
              >
                {{ t('common.add') }}
              </v-btn>
            </div>
            <v-list density="compact" bg-color="transparent">
              <v-list-item v-for="category in categories" :key="category.id" rounded="lg">
                <v-list-item-title>{{ categoryLabel(category) }}</v-list-item-title>
                <template v-if="!category.is_default" #append>
                  <v-btn
                    size="x-small"
                    variant="text"
                    :icon="mdiArrowUp"
                    :aria-label="t('favorites.moveUp')"
                    @click="reorderCategory(category, -1)"
                  />
                  <v-btn
                    size="x-small"
                    variant="text"
                    :icon="mdiArrowDown"
                    :aria-label="t('favorites.moveDown')"
                    @click="reorderCategory(category, 1)"
                  />
                  <v-btn
                    size="x-small"
                    variant="text"
                    :icon="mdiPencil"
                    :aria-label="t('favorites.renameCategory')"
                    @click="openRenameCategory(category)"
                  />
                  <v-btn
                    size="x-small"
                    variant="text"
                    color="error"
                    :icon="mdiDelete"
                    :aria-label="t('favorites.deleteCategory')"
                    @click="deleteCategory(category)"
                  />
                </template>
              </v-list-item>
            </v-list>
            <p v-if="!customCategories.length" class="text-caption text-medium-emphasis mt-2">
              {{ t('favorites.categoriesEmpty') }}
            </p>
          </v-card>
        </aside>
      </section>

      <section v-else class="grid grid-cols-1 md:grid-cols-2 gap-4">
        <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
          <h2 class="text-subtitle-1 font-weight-bold mb-3">{{ t('dashboard.settingsTab') }}</h2>
          <div class="d-flex flex-column ga-4">
            <v-select
              :model-value="prefs.theme"
              :items="themeOptions"
              :label="t('dashboard.theme')"
              @update:model-value="onThemeChange($event as ThemeMode)"
            />
            <v-select
              :model-value="prefs.accent"
              :items="accentOptions"
              :label="t('theme.accent')"
              @update:model-value="onAccentChange($event as AccentKey)"
            />
            <v-select
              :model-value="prefs.locale"
              :items="localeOptions"
              :label="t('dashboard.language')"
              @update:model-value="onLocaleChange($event as Locale)"
            />
            <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiApi" to="/api-access">{{
              t('dashboard.goToApiAccess')
            }}</v-btn>
          </div>
        </v-card>

        <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
          <h2 class="text-subtitle-1 font-weight-bold mb-3">{{ t('dashboard.passwordSection') }}</h2>
          <v-alert v-if="auth.mustChangePassword" type="info" variant="tonal" density="compact" class="mb-3">
            {{ t('auth.forcedSubtitle') }}
          </v-alert>
          <form class="d-flex flex-column ga-3" @submit.prevent="changePassword">
            <v-text-field
              v-model="currentPassword"
              :label="t('auth.currentPassword')"
              type="password"
              autocomplete="current-password"
            />
            <v-text-field
              v-model="newPassword"
              :label="t('auth.newPassword')"
              type="password"
              autocomplete="new-password"
              :hint="t('auth.passwordHint')"
              persistent-hint
            />
            <v-text-field
              v-model="confirmPassword"
              :label="t('auth.confirmPassword')"
              type="password"
              autocomplete="new-password"
            />
            <v-btn type="submit" color="primary" rounded="pill" :loading="passwordBusy" :prepend-icon="mdiLockReset">
              {{ t('auth.changePassword') }}
            </v-btn>
          </form>
        </v-card>
      </section>

      <v-card v-if="tab === 'settings'" class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
        <div class="d-flex flex-wrap align-center justify-space-between ga-3">
          <div class="min-w-0">
            <h2 class="text-subtitle-1 font-weight-bold">{{ t('dashboard.apiAccessSection') }}</h2>
            <p class="text-body-2 text-medium-emphasis mt-1">{{ t('dashboard.apiAccessHelp') }}</p>
          </div>
          <div class="fx-api-status d-flex flex-wrap align-center ga-2">
            <v-chip class="fx-api-status-chip" color="success" variant="tonal" :prepend-icon="mdiCheckCircle">
              {{ auth.apiAccessEnabled ? t('apiAccess.enabled') : t('apiAccess.disabled') }}
            </v-chip>
            <v-btn variant="tonal" rounded="pill" :prepend-icon="mdiApi" to="/api-access">{{
              t('dashboard.goToApiAccess')
            }}</v-btn>
          </div>
        </div>
      </v-card>
    </template>

    <CategoryPickerDialog
      v-model="pickerOpen"
      :title-ref="pickerTarget?.title_ref ?? ''"
      :type="pickerTarget?.type ?? 'movie'"
      :title-name="pickerTarget?.title?.title"
      :initial-category-ids="pickerTarget?.category_ids ?? []"
      @saved="onCategoriesSaved"
    />

    <v-dialog v-model="categoryDialog" max-width="460">
      <v-card class="fx-glass-strong pa-5">
        <h2 class="text-h6 mb-3">
          {{ categoryDialogMode === 'create' ? t('favorites.newCategory') : t('favorites.renameCategory') }}
        </h2>
        <v-text-field v-model="categoryName" :label="t('favorites.categoryName')" @keyup.enter="submitCategoryDialog" />
        <div class="d-flex justify-end ga-2 mt-3">
          <v-btn variant="text" @click="categoryDialog = false">{{ t('common.cancel') }}</v-btn>
          <v-btn color="primary" :loading="categoryBusy" @click="submitCategoryDialog">
            {{ categoryDialogMode === 'create' ? t('favorites.addCategory') : t('common.save') }}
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
.fx-favorites-sort {
  max-width: 210px;
  min-width: 170px;
}
.fx-category-panel {
  width: 100%;
}
@media (max-width: 599px) {
  .fx-dash-tabs :deep(.v-tab) {
    min-width: 0;
    flex: 1 1 0;
    padding-inline: 12px;
  }
  .fx-dash-tabs :deep(.v-slide-group__prev),
  .fx-dash-tabs :deep(.v-slide-group__next) {
    display: none !important;
  }
  .fx-fav-controls {
    align-items: stretch !important;
  }
  .fx-fav-controls .v-spacer {
    display: none;
  }
  .fx-favorites-sort {
    flex: 1 1 100%;
    width: 100%;
    max-width: none;
    min-width: 0;
  }
  .fx-category-panel :deep(.v-list-item) {
    padding-inline: 8px;
  }
  .fx-api-status {
    width: 100%;
  }
  .fx-api-status-chip {
    max-width: 100%;
    height: auto !important;
    white-space: normal;
    padding-block: 4px;
  }
  .fx-api-status-chip :deep(.v-chip__content) {
    white-space: normal;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
}
@media (min-width: 1280px) {
  .fx-category-panel {
    width: 320px;
  }
}
</style>
