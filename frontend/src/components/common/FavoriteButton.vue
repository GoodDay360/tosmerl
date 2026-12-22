<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { mdiHeart, mdiHeartOutline } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { useUiStore } from '@/stores/ui'
import type { MediaType } from '@/lib/types'
import CategoryPickerDialog from './CategoryPickerDialog.vue'

const props = withDefaults(
  defineProps<{
    titleRef: string
    type: MediaType
    titleName?: string
    initialFavorited?: boolean
    size?: 'small' | 'default' | 'large'
    iconOnly?: boolean
    quiet?: boolean
  }>(),
  { titleName: '', initialFavorited: false, size: 'default', iconOnly: true, quiet: false },
)
const emit = defineEmits<{ updated: [favorited: boolean] }>()
const { t } = useTypedI18n()
const ui = useUiStore()
const favorited = ref(props.initialFavorited)
const busy = ref(false)
const pickerOpen = ref(false)
let knownFavorite = props.initialFavorited

watch(
  () => props.initialFavorited,
  (value) => {
    favorited.value = value
    knownFavorite = value
  },
)

const label = computed(() => (favorited.value ? t('title.unfavorite') : t('title.favorite')))
const icon = computed(() => (favorited.value ? mdiHeart : mdiHeartOutline))

async function toggle(): Promise<void> {
  if (busy.value) return
  if (!knownFavorite) {
    pickerOpen.value = true
    return
  }
  busy.value = true
  try {
    const refPath = encodeURIComponent(props.titleRef)
    await api.delete(`/favorites/${refPath}`)
    knownFavorite = false
    favorited.value = false
    emit('updated', false)
    ui.notify(t('title.unfavorited'), 'info')
  } catch (err) {
    ui.notify(translateError(t, err), 'error')
  } finally {
    busy.value = false
  }
}

function onPickerSaved(): void {
  knownFavorite = true
  favorited.value = true
  emit('updated', true)
}
</script>

<template>
  <v-tooltip :text="label" location="top">
    <template #activator="{ props: tipProps }">
      <v-btn
        v-bind="tipProps"
        :icon="icon"
        :size="size"
        :variant="quiet ? 'text' : iconOnly ? 'tonal' : 'flat'"
        :color="quiet ? undefined : favorited ? 'error' : 'default'"
        :class="quiet ? 'fx-hero-icon-btn' : 'fx-favorite-btn'"
        :loading="busy"
        rounded="pill"
        :aria-label="label"
        :title="label"
        @click.stop.prevent="toggle"
      >
        <Transition
          mode="out-in"
          enter-active-class="animate__animated animate__heartBeat fx-anim-450"
          leave-active-class="animate__animated animate__fadeOut fx-anim-450"
        >
          <v-icon :key="favorited ? 'favorited' : 'not-favorited'" :icon="icon" />
        </Transition>
        <span v-if="!iconOnly" class="ml-1">{{ label }}</span>
      </v-btn>
    </template>
  </v-tooltip>
  <CategoryPickerDialog
    v-model="pickerOpen"
    :title-ref="titleRef"
    :type="type"
    :title-name="titleName"
    @saved="onPickerSaved"
  />
</template>

<style scoped>
.fx-favorite-btn {
  transition: transform 0.15s ease;
}
.fx-favorite-btn:active {
  transform: scale(0.92);
}
</style>
