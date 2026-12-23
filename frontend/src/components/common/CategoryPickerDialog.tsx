import { For, Show, createEffect, createSignal, on } from 'solid-js'
import { mdiPlus, mdiClose } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { useUiStore } from '@/stores/ui'
import type { CategoryView, FavoriteView, MediaType, Paged } from '@/lib/types'
import { Dialog, Card, Button, Chip, ChipGroup, TextField, Alert, ProgressCircular } from '@/components/ui'

export interface CategoryPickerDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  titleRef: string
  type: MediaType
  titleName?: string
  initialCategoryIds?: string[]
  onSaved?: (favorite: FavoriteView) => void
}

export default function CategoryPickerDialog(props: CategoryPickerDialogProps) {
  const { t } = useTypedI18n()
  const ui = useUiStore()
  const [categories, setCategories] = createSignal<CategoryView[]>([])
  const [selected, setSelected] = createSignal<string[]>([])
  const [newName, setNewName] = createSignal('')
  const [loading, setLoading] = createSignal(false)
  const [saving, setSaving] = createSignal(false)
  const [error, setError] = createSignal('')

  async function load(): Promise<void> {
    setLoading(true)
    setError('')
    try {
      const cats = await api.get<{ items: CategoryView[] }>('/categories')
      const items = cats.items ?? []
      setCategories(items)
      let existing: FavoriteView | undefined
      for (let pageNumber = 1; pageNumber <= 100; pageNumber++) {
        const favorites = await api.get<Paged<FavoriteView>>('/favorites', { limit: 100, page: pageNumber })
        existing = (favorites.items ?? []).find((item) => item.title_ref === props.titleRef)
        if (existing || !favorites.has_more || !favorites.items?.length) break
      }
      const existingCategoryIds = existing?.category_ids?.slice() ?? props.initialCategoryIds?.slice()
      if (existingCategoryIds) {
        setSelected(existingCategoryIds)
      } else {
        const defaultCategory = items.find((category) => category.is_default)
        setSelected(defaultCategory ? [defaultCategory.id] : [])
      }
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  createEffect(
    on(
      () => props.open,
      (value) => {
        if (value) void load()
      },
    ),
  )

  function displayName(category: CategoryView): string {
    return category.is_default ? t('title.defaultCategory') : category.name
  }

  function toggleCategory(id: string): void {
    setSelected((current) => (current.includes(id) ? current.filter((item) => item !== id) : [...current, id]))
  }

  async function addCategory(): Promise<void> {
    const name = newName().trim()
    if (!name) return
    try {
      const created = await api.post<CategoryView>('/categories', { name })
      setCategories((current) => [...current, created])
      setSelected((current) => [...current, created.id])
      setNewName('')
      ui.notify(t('favorites.categoryCreated'), 'success')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    }
  }

  async function save(): Promise<void> {
    setSaving(true)
    setError('')
    try {
      await api.put<FavoriteView>(`/favorites/${encodeURIComponent(props.titleRef)}`, { type: props.type })
      const result = await api.put<FavoriteView>(`/favorites/${encodeURIComponent(props.titleRef)}/categories`, {
        category_ids: selected(),
      })
      props.onSaved?.(result)
      ui.notify(t('favorites.saved'), 'success')
      props.onOpenChange(false)
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange} maxWidth={560}>
      <Card class="fx-glass-strong pa-5 pa-sm-6" disableRipple>
        <div class="d-flex align-start justify-space-between ga-3 mb-4">
          <div>
            <h2 class="text-h6">
              {props.titleName ? t('favorites.pickerTitle', { title: props.titleName }) : t('title.pickCategories')}
            </h2>
            <p class="text-body-2 text-medium-emphasis mt-1">{t('favorites.pickerHint')}</p>
          </div>
          <Button
            variant="text"
            icon={mdiClose}
            aria-label={t('common.close')}
            onClick={() => props.onOpenChange(false)}
          />
        </div>

        <Show
          when={loading()}
          fallback={
            <Show
              when={error()}
              fallback={
                <>
                  <ChipGroup>
                    <For each={categories()}>
                      {(category) => (
                        <Chip
                          filter
                          variant="outlined"
                          selected={selected().includes(category.id)}
                          onClick={() => toggleCategory(category.id)}
                        >
                          {displayName(category)}
                        </Chip>
                      )}
                    </For>
                  </ChipGroup>
                  <Show when={!categories().length}>
                    <p class="text-body-2 text-medium-emphasis mb-3">{t('favorites.empty')}</p>
                  </Show>
                  <div class="d-flex flex-column flex-sm-row ga-2 mt-4">
                    <TextField
                      value={newName()}
                      onValueChange={setNewName}
                      label={t('favorites.newCategory')}
                      density="compact"
                      hideDetails="auto"
                      onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                          event.preventDefault()
                          void addCategory()
                        }
                      }}
                    />
                    <Button color="primary" variant="tonal" prependIcon={mdiPlus} onClick={() => void addCategory()}>
                      {t('favorites.addCategory')}
                    </Button>
                  </div>
                </>
              }
            >
              <Alert type="error" variant="tonal" class="mb-4">
                {error()}
              </Alert>
            </Show>
          }
        >
          <div class="py-6 d-flex justify-center">
            <ProgressCircular indeterminate color="primary" />
          </div>
        </Show>

        <div class="d-flex justify-end ga-2 mt-4">
          <Button variant="text" onClick={() => props.onOpenChange(false)}>
            {t('common.cancel')}
          </Button>
          <Button color="primary" loading={saving()} onClick={() => void save()}>
            {t('favorites.saveCategories')}
          </Button>
        </div>
      </Card>
    </Dialog>
  )
}
