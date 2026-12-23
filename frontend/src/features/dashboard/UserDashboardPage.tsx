import { For, Show, createEffect, createMemo, createSignal, on, onMount } from 'solid-js'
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
import StatePanel from '@/components/common/StatePanel'
import TitleCard from '@/components/common/TitleCard'
import CategoryPickerDialog from '@/components/common/CategoryPickerDialog'
import { Alert, Button, Card, Chip, Dialog, List, ListItem, Select, Tabs, TextField } from '@/components/ui'
import type { CategoryView, FavoriteView, Paged } from '@/lib/types'
import { ACCENT_KEYS, THEME_MODES, type AccentKey, type ThemeMode } from '@/theme'
import type { Locale } from '@/i18n'
import './UserDashboardPage.css'

type Tab = 'favorites' | 'settings'
type FavoriteSort = 'recent' | 'last_watch' | 'alphabetical' | 'release_date'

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

export default function UserDashboardPage() {
  const { t } = useTypedI18n()
  const auth = useAuthStore()
  const prefs = usePreferencesStore()
  const ui = useUiStore()

  const [tab, setTab] = createSignal<Tab>('favorites')
  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')

  const [categories, setCategories] = createSignal<CategoryView[]>([])
  const [favorites, setFavorites] = createSignal<FavoriteView[]>([])
  const [favoriteFilter, setFavoriteFilter] = createSignal<string>('all')
  const [favoriteSort, setFavoriteSort] = createSignal<FavoriteSort>('recent')
  const [favoritesPage, setFavoritesPage] = createSignal(1)
  const [favoritesHasMore, setFavoritesHasMore] = createSignal(false)
  const [favoritesLoadingMore, setFavoritesLoadingMore] = createSignal(false)

  const [pickerOpen, setPickerOpen] = createSignal(false)
  const [pickerTarget, setPickerTarget] = createSignal<FavoriteView | null>(null)

  const [categoryDialog, setCategoryDialog] = createSignal(false)
  const [categoryDialogMode, setCategoryDialogMode] = createSignal<'create' | 'rename'>('create')
  const [categoryDialogTarget, setCategoryDialogTarget] = createSignal<CategoryView | null>(null)
  const [categoryName, setCategoryName] = createSignal('')
  const [categoryBusy, setCategoryBusy] = createSignal(false)

  const [confirmOpen, setConfirmOpen] = createSignal(false)
  const [confirmMessage, setConfirmMessage] = createSignal('')
  let confirmAction: (() => Promise<void>) | null = null

  const [currentPassword, setCurrentPassword] = createSignal('')
  const [newPassword, setNewPassword] = createSignal('')
  const [confirmPassword, setConfirmPassword] = createSignal('')
  const [passwordBusy, setPasswordBusy] = createSignal(false)

  const themeOptions = createMemo(() =>
    THEME_MODES.map((mode) => ({
      value: mode,
      title: mode === 'system' ? t('theme.system') : t(`theme.${mode}`),
    })),
  )
  const accentOptions = createMemo(() =>
    ACCENT_KEYS.map((key) => ({ value: key, title: t(accentLabels[key] as 'theme.accentMauve') })),
  )
  const localeOptions = createMemo(() => [
    { value: 'en', title: t('lang.en') },
    { value: 'km', title: t('lang.km') },
  ])
  const favoriteSortOptions = createMemo(() => [
    { value: 'recent', title: t('dashboard.sortRecent') },
    { value: 'last_watch', title: t('dashboard.sortLastWatch') },
    { value: 'alphabetical', title: t('dashboard.sortAlphabetical') },
    { value: 'release_date', title: t('dashboard.sortReleaseDate') },
  ])

  const customCategories = createMemo(() =>
    categories()
      .filter((c) => !c.is_default)
      .slice()
      .sort((a, b) => a.sort_order - b.sort_order || a.name.localeCompare(b.name)),
  )

  function categoryLabel(category: CategoryView): string {
    return category.is_default ? t('title.defaultCategory') : category.name
  }

  async function loadCategories(): Promise<void> {
    const response = await api.get<{ items: CategoryView[] }>('/categories')
    setCategories(response.items ?? [])
  }

  async function loadFavorites(reset = true): Promise<void> {
    if (reset) setFavoritesPage(1)
    else setFavoritesLoadingMore(true)
    try {
      const pageNumber = reset ? 1 : favoritesPage() + 1
      const query: Record<string, string | number> = { limit: 50, page: pageNumber }
      if (favoriteFilter() !== 'all') query.category_id = favoriteFilter()
      query.sort = favoriteSort()
      const response = await api.get<Paged<FavoriteView>>('/favorites', query)
      const items = response.items ?? []
      setFavorites(reset ? items : [...favorites(), ...items])
      setFavoritesPage(response.page ?? pageNumber)
      setFavoritesHasMore(Boolean(response.has_more))
      await Promise.resolve()
      refreshAos(true)
    } finally {
      setFavoritesLoadingMore(false)
    }
  }

  function loadMoreFavorites(): void {
    void loadFavorites(false).catch((err) => ui.notify(translateError(t, err), 'error'))
  }

  async function loadAll(): Promise<void> {
    setLoading(true)
    setError('')
    try {
      await loadCategories()
      await loadFavorites(true)
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
      await Promise.resolve()
      refreshAos(true)
    }
  }

  createEffect(
    on(
      () => [favoriteFilter(), favoriteSort()] as const,
      () => {
        void loadFavorites(true).catch((err) => ui.notify(translateError(t, err), 'error'))
      },
      { defer: true },
    ),
  )

  createEffect(
    on(
      tab,
      async (value) => {
        if (value !== 'favorites') return
        await Promise.resolve()
        refreshAos(true)
      },
      { defer: true },
    ),
  )

  function openCategoryPicker(item: FavoriteView): void {
    setPickerTarget(item)
    setPickerOpen(true)
  }

  function onFavoriteCardUpdated(titleRefValue: string, favorited: boolean): void {
    if (!favorited) setFavorites((current) => current.filter((item) => item.title_ref !== titleRefValue))
  }

  async function onCategoriesSaved(): Promise<void> {
    try {
      await Promise.all([loadFavorites(true), loadCategories()])
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  }

  function openCreateCategory(): void {
    setCategoryDialogMode('create')
    setCategoryDialogTarget(null)
    setCategoryName('')
    setCategoryDialog(true)
  }

  function openRenameCategory(category: CategoryView): void {
    setCategoryDialogMode('rename')
    setCategoryDialogTarget(category)
    setCategoryName(category.name)
    setCategoryDialog(true)
  }

  async function submitCategoryDialog(): Promise<void> {
    const name = categoryName().trim()
    if (!name) return
    setCategoryBusy(true)
    try {
      if (categoryDialogMode() === 'create') {
        await api.post<CategoryView>('/categories', { name })
        ui.notify(t('favorites.categoryCreated'), 'success')
      } else if (categoryDialogTarget()) {
        await api.patch<CategoryView>(`/categories/${categoryDialogTarget()!.id}`, { name })
        ui.notify(t('favorites.categoryRenamed'), 'success')
      }
      setCategoryDialog(false)
      await loadCategories()
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setCategoryBusy(false)
    }
  }

  function askConfirm(message: string, action: () => Promise<void>): void {
    setConfirmMessage(message)
    confirmAction = action
    setConfirmOpen(true)
  }

  async function runConfirm(): Promise<void> {
    setConfirmOpen(false)
    const action = confirmAction
    confirmAction = null
    if (action) await action()
  }

  function deleteCategory(category: CategoryView): void {
    askConfirm(t('favorites.deleteConfirm', { name: categoryLabel(category) }), async () => {
      try {
        await api.delete(`/categories/${category.id}`)
        ui.notify(t('favorites.categoryDeleted'), 'success')
        if (favoriteFilter() === category.id) setFavoriteFilter('all')
        await Promise.all([loadCategories(), loadFavorites()])
      } catch (err) {
        ui.notify(translateError(t, err), 'error')
      }
    })
  }

  async function reorderCategory(category: CategoryView, delta: number): Promise<void> {
    const list = customCategories().slice()
    const index = list.findIndex((c) => c.id === category.id)
    const target = index + delta
    if (index < 0 || target < 0 || target >= list.length) return
    const [moved] = list.splice(index, 1)
    list.splice(target, 0, moved)
    const defaultCat = categories().find((c) => c.is_default)
    const ids = [...(defaultCat ? [defaultCat.id] : []), ...list.map((c) => c.id)]
    try {
      const response = await api.put<{ items: CategoryView[] }>('/categories/reorder', { category_ids: ids })
      setCategories(response.items ?? categories())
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
    if (newPassword().length < MIN_PASSWORD_LENGTH) {
      ui.notify(t('auth.passwordHint'), 'error')
      return
    }
    if (newPassword() !== confirmPassword()) {
      ui.notify(t('auth.passwordsMismatch'), 'error')
      return
    }
    setPasswordBusy(true)
    try {
      await auth.changePassword(currentPassword(), newPassword())
      setCurrentPassword('')
      setNewPassword('')
      setConfirmPassword('')
      ui.notify(t('auth.passwordChanged'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setPasswordBusy(false)
    }
  }

  onMount(() => {
    void loadAll()
  })

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="d-flex flex-wrap align-end justify-space-between ga-3">
        <div>
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('dashboard.title')}</h1>
          <Show when={auth.user}>
            <p class="text-body-2 text-medium-emphasis mt-1">
              {t('dashboard.accountInfo', { username: auth.user!.username })}
            </p>
          </Show>
        </div>
        <Button variant="tonal" rounded="pill" prependIcon={mdiApi} to="/api-access">
          {t('dashboard.goToApiAccess')}
        </Button>
      </div>

      <Card class="fx-glass pa-2 pa-sm-3 fx-dash-tabs">
        <Tabs
          value={tab()}
          onChange={(value) => setTab(value as Tab)}
          items={[
            { value: 'favorites', label: t('dashboard.favoritesTab') },
            { value: 'settings', label: t('dashboard.settingsTab') },
          ]}
          color="primary"
        />
      </Card>

      <Show when={!loading()} fallback={<StatePanel kind="loading" body={t('favorites.loading')} />}>
        <Show
          when={!error()}
          fallback={<StatePanel kind="error" body={error()} showRetry onRetry={() => void loadAll()} />}
        >
          <Show
            when={tab() === 'favorites'}
            fallback={
              <section class="grid grid-cols-1 md:grid-cols-2 gap-4">
                <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
                  <h2 class="text-subtitle-1 font-weight-bold mb-3">{t('dashboard.settingsTab')}</h2>
                  <div class="d-flex flex-column ga-4">
                    <Select
                      value={prefs.theme}
                      items={themeOptions()}
                      label={t('dashboard.theme')}
                      onChange={(value) => onThemeChange(value as ThemeMode)}
                    />
                    <Select
                      value={prefs.accent}
                      items={accentOptions()}
                      label={t('theme.accent')}
                      onChange={(value) => onAccentChange(value as AccentKey)}
                    />
                    <Select
                      value={prefs.locale}
                      items={localeOptions()}
                      label={t('dashboard.language')}
                      onChange={(value) => onLocaleChange(value as Locale)}
                    />
                    <Button variant="tonal" rounded="pill" prependIcon={mdiApi} to="/api-access">
                      {t('dashboard.goToApiAccess')}
                    </Button>
                  </div>
                </Card>

                <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
                  <h2 class="text-subtitle-1 font-weight-bold mb-3">{t('dashboard.passwordSection')}</h2>
                  <Show when={auth.mustChangePassword}>
                    <Alert type="info" variant="tonal" density="compact" class="mb-3">
                      {t('auth.forcedSubtitle')}
                    </Alert>
                  </Show>
                  <form
                    class="d-flex flex-column ga-3"
                    onSubmit={(event) => {
                      event.preventDefault()
                      void changePassword()
                    }}
                  >
                    <TextField
                      value={currentPassword()}
                      onValueChange={setCurrentPassword}
                      label={t('auth.currentPassword')}
                      type="password"
                      autocomplete="current-password"
                    />
                    <TextField
                      value={newPassword()}
                      onValueChange={setNewPassword}
                      label={t('auth.newPassword')}
                      type="password"
                      autocomplete="new-password"
                      hint={t('auth.passwordHint')}
                      persistentHint
                    />
                    <TextField
                      value={confirmPassword()}
                      onValueChange={setConfirmPassword}
                      label={t('auth.confirmPassword')}
                      type="password"
                      autocomplete="new-password"
                    />
                    <Button
                      type="submit"
                      color="primary"
                      rounded="pill"
                      loading={passwordBusy()}
                      prependIcon={mdiLockReset}
                    >
                      {t('auth.changePassword')}
                    </Button>
                  </form>
                </Card>
              </section>
            }
          >
            <section class="d-flex flex-column flex-lg-row ga-4">
              <div class="flex-grow-1 min-w-0 d-flex flex-column ga-4">
                <div class="fx-fav-controls d-flex flex-wrap align-center ga-2">
                  <Chip
                    color={favoriteFilter() === 'all' ? 'primary' : undefined}
                    variant={favoriteFilter() === 'all' ? 'flat' : 'outlined'}
                    link
                    onClick={() => setFavoriteFilter('all')}
                  >
                    {t('common.all')}
                  </Chip>
                  <For each={categories()}>
                    {(category) => (
                      <Chip
                        color={favoriteFilter() === category.id ? 'primary' : undefined}
                        variant={favoriteFilter() === category.id ? 'flat' : 'outlined'}
                        link
                        onClick={() => setFavoriteFilter(category.id)}
                      >
                        {categoryLabel(category)}
                      </Chip>
                    )}
                  </For>
                  <div class="flex-grow-1" />
                  <Select
                    value={favoriteSort()}
                    items={favoriteSortOptions()}
                    label={t('dashboard.sortBy')}
                    prependInnerIcon={mdiSort}
                    density="compact"
                    hideDetails
                    class="fx-favorites-sort"
                    onChange={(value) => setFavoriteSort(value as FavoriteSort)}
                  />
                </div>

                <Show when={favorites().length} fallback={<StatePanel kind="empty" body={t('favorites.empty')} />}>
                  <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 gap-3 sm:gap-4">
                    <For each={favorites()}>
                      {(fav, index) => (
                        <div class="d-flex flex-column ga-2">
                          <Show
                            when={fav.title}
                            fallback={
                              <Card class="fx-glass pa-4">
                                <div class="font-weight-bold">{fav.title_ref}</div>
                                <div class="text-caption text-medium-emphasis">{t(`type.${fav.type}`)}</div>
                              </Card>
                            }
                          >
                            <TitleCard
                              title={fav.title!}
                              favorite={true}
                              aosAnimation="animate__fadeIn"
                              aosDelay={(index() % 6) * 50}
                              onFavoriteUpdated={(favorited) => onFavoriteCardUpdated(fav.title_ref, favorited)}
                            />
                          </Show>
                          <Button
                            variant="tonal"
                            size="small"
                            rounded="pill"
                            prependIcon={mdiPencil}
                            onClick={() => openCategoryPicker(fav)}
                          >
                            {t('title.categories')}
                          </Button>
                        </div>
                      )}
                    </For>
                  </div>
                  <Show when={favoritesHasMore() && favorites().length}>
                    <div class="d-flex justify-center">
                      <Button
                        variant="tonal"
                        rounded="pill"
                        loading={favoritesLoadingMore()}
                        onClick={loadMoreFavorites}
                      >
                        {favoritesLoadingMore() ? t('common.loadingMore') : t('common.loadMore')}
                      </Button>
                    </div>
                  </Show>
                </Show>
              </div>

              <aside class="fx-category-panel flex-shrink-0">
                <Card class="fx-glass rounded-xl pa-4">
                  <div class="d-flex align-center justify-space-between mb-3">
                    <h2 class="text-subtitle-1 font-weight-bold">{t('favorites.categoriesTitle')}</h2>
                    <Button
                      size="small"
                      color="primary"
                      variant="tonal"
                      rounded="pill"
                      prependIcon={mdiPlus}
                      onClick={openCreateCategory}
                    >
                      {t('common.add')}
                    </Button>
                  </div>
                  <List density="compact">
                    <For each={categories()}>
                      {(category) => (
                        <ListItem class="rounded-lg">
                          <span class="fx-list-item-title">{categoryLabel(category)}</span>
                          <Show when={!category.is_default}>
                            <Button
                              size="x-small"
                              variant="text"
                              icon={mdiArrowUp}
                              aria-label={t('favorites.moveUp')}
                              onClick={() => void reorderCategory(category, -1)}
                            />
                            <Button
                              size="x-small"
                              variant="text"
                              icon={mdiArrowDown}
                              aria-label={t('favorites.moveDown')}
                              onClick={() => void reorderCategory(category, 1)}
                            />
                            <Button
                              size="x-small"
                              variant="text"
                              icon={mdiPencil}
                              aria-label={t('favorites.renameCategory')}
                              onClick={() => openRenameCategory(category)}
                            />
                            <Button
                              size="x-small"
                              variant="text"
                              color="error"
                              icon={mdiDelete}
                              aria-label={t('favorites.deleteCategory')}
                              onClick={() => deleteCategory(category)}
                            />
                          </Show>
                        </ListItem>
                      )}
                    </For>
                  </List>
                  <Show when={!customCategories().length}>
                    <p class="text-caption text-medium-emphasis mt-2">{t('favorites.categoriesEmpty')}</p>
                  </Show>
                </Card>
              </aside>
            </section>
          </Show>

          <Show when={tab() === 'settings'}>
            <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
              <div class="d-flex flex-wrap align-center justify-space-between ga-3">
                <div class="min-w-0">
                  <h2 class="text-subtitle-1 font-weight-bold">{t('dashboard.apiAccessSection')}</h2>
                  <p class="text-body-2 text-medium-emphasis mt-1">{t('dashboard.apiAccessHelp')}</p>
                </div>
                <div class="fx-api-status d-flex flex-wrap align-center ga-2">
                  <Chip class="fx-api-status-chip" color="success" variant="tonal" prependIcon={mdiCheckCircle}>
                    {auth.apiAccessEnabled ? t('apiAccess.enabled') : t('apiAccess.disabled')}
                  </Chip>
                  <Button variant="tonal" rounded="pill" prependIcon={mdiApi} to="/api-access">
                    {t('dashboard.goToApiAccess')}
                  </Button>
                </div>
              </div>
            </Card>
          </Show>
        </Show>
      </Show>

      <CategoryPickerDialog
        open={pickerOpen()}
        onOpenChange={setPickerOpen}
        titleRef={pickerTarget()?.title_ref ?? ''}
        type={pickerTarget()?.type ?? 'movie'}
        titleName={pickerTarget()?.title?.title}
        initialCategoryIds={pickerTarget()?.category_ids ?? []}
        onSaved={() => void onCategoriesSaved()}
      />

      <Dialog open={categoryDialog()} onOpenChange={setCategoryDialog} maxWidth={460}>
        <Card class="fx-glass-strong pa-5" disableRipple>
          <h2 class="text-h6 mb-3">
            {categoryDialogMode() === 'create' ? t('favorites.newCategory') : t('favorites.renameCategory')}
          </h2>
          <TextField
            value={categoryName()}
            onValueChange={setCategoryName}
            label={t('favorites.categoryName')}
            onKeyDown={(event) => {
              if (event.key === 'Enter') void submitCategoryDialog()
            }}
          />
          <div class="d-flex justify-end ga-2 mt-3">
            <Button variant="text" onClick={() => setCategoryDialog(false)}>
              {t('common.cancel')}
            </Button>
            <Button color="primary" loading={categoryBusy()} onClick={() => void submitCategoryDialog()}>
              {categoryDialogMode() === 'create' ? t('favorites.addCategory') : t('common.save')}
            </Button>
          </div>
        </Card>
      </Dialog>

      <Dialog open={confirmOpen()} onOpenChange={setConfirmOpen} maxWidth={440}>
        <Card class="fx-glass-strong pa-5" disableRipple>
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
