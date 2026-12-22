<script setup lang="ts">
import { ref, watch } from 'vue'
import { mdiPlus } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { useUiStore } from '@/stores/ui'
import type { CategoryView, FavoriteView, MediaType, Paged } from '@/lib/types'

const props = defineProps<{
  titleRef: string
  type: MediaType
  titleName?: string
  initialCategoryIds?: string[]
}>()
const open = defineModel<boolean>({ default: false })
const emit = defineEmits<{ saved: [favorite: FavoriteView] }>()
const { t } = useTypedI18n()
const ui = useUiStore()

const categories = ref<CategoryView[]>([])
const selected = ref<string[]>([])
const newName = ref('')
const loading = ref(false)
const saving = ref(false)
const error = ref('')

async function load(): Promise<void> {
  loading.value = true
  error.value = ''
  try {
    const cats = await api.get<{ items: CategoryView[] }>('/categories')
    categories.value = cats.items
    let existing: FavoriteView | undefined
    for (let pageNumber = 1; pageNumber <= 100; pageNumber++) {
      const favorites = await api.get<Paged<FavoriteView>>('/favorites', { limit: 100, page: pageNumber })
      existing = (favorites.items ?? []).find((item) => item.title_ref === props.titleRef)
      if (existing || !favorites.has_more || !favorites.items?.length) break
    }
    const existingCategoryIds = existing?.category_ids?.slice() ?? props.initialCategoryIds?.slice()
    if (existingCategoryIds) {
      selected.value = existingCategoryIds
    } else {
      const defaultCategory = categories.value.find((category) => category.is_default)
      selected.value = defaultCategory ? [defaultCategory.id] : []
    }
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}

watch(open, (value) => {
  if (value) void load()
})

function displayName(category: CategoryView): string {
  return category.is_default ? t('title.defaultCategory') : category.name
}

async function addCategory(): Promise<void> {
  const name = newName.value.trim()
  if (!name) return
  try {
    const created = await api.post<CategoryView>('/categories', { name })
    categories.value.push(created)
    selected.value.push(created.id)
    newName.value = ''
    ui.notify(t('favorites.categoryCreated'), 'success')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  }
}

async function save(): Promise<void> {
  saving.value = true
  error.value = ''
  try {
    await api.put<FavoriteView>(`/favorites/${encodeURIComponent(props.titleRef)}`, { type: props.type })
    const result = await api.put<FavoriteView>(`/favorites/${encodeURIComponent(props.titleRef)}/categories`, {
      category_ids: selected.value,
    })
    emit('saved', result)
    ui.notify(t('favorites.saved'), 'success')
    open.value = false
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <v-dialog v-model="open" max-width="560">
    <v-card class="fx-glass-strong pa-5 pa-sm-6">
      <div class="d-flex align-start justify-space-between ga-3 mb-4">
        <div>
          <h2 class="text-h6">
            {{ props.titleName ? t('favorites.pickerTitle', { title: props.titleName }) : t('title.pickCategories') }}
          </h2>
          <p class="text-body-2 text-medium-emphasis mt-1">{{ t('favorites.pickerHint') }}</p>
        </div>
        <v-btn variant="text" :icon="'$close'" :aria-label="t('common.close')" @click="open = false" />
      </div>

      <div v-if="loading" class="py-6 d-flex justify-center">
        <v-progress-circular indeterminate color="primary" />
      </div>
      <v-alert v-else-if="error" type="error" variant="tonal" class="mb-4">{{ error }}</v-alert>
      <template v-else>
        <v-chip-group v-model="selected" multiple column filter selected-class="bg-primary">
          <v-chip v-for="category in categories" :key="category.id" :value="category.id" filter variant="outlined">
            {{ displayName(category) }}
          </v-chip>
        </v-chip-group>
        <p v-if="!categories.length" class="text-body-2 text-medium-emphasis mb-3">{{ t('favorites.empty') }}</p>
        <div class="d-flex flex-column flex-sm-row ga-2 mt-4">
          <v-text-field
            v-model="newName"
            :label="t('favorites.newCategory')"
            hide-details="auto"
            density="compact"
            @keyup.enter="addCategory"
          />
          <v-btn color="primary" variant="tonal" :prepend-icon="mdiPlus" @click="addCategory">
            {{ t('favorites.addCategory') }}
          </v-btn>
        </div>
      </template>

      <template #actions>
        <v-spacer />
        <v-btn variant="text" @click="open = false">{{ t('common.cancel') }}</v-btn>
        <v-btn color="primary" :loading="saving" @click="save">{{ t('favorites.saveCategories') }}</v-btn>
      </template>
    </v-card>
  </v-dialog>
</template>
