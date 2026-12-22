<script setup lang="ts">
import { mdiClose } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { MediaType, ResolveSource } from '@/lib/types'
import ProviderPlayer from './ProviderPlayer.vue'

const open = defineModel<boolean>({ default: false })
defineProps<{
  source: ResolveSource | null
  titleRef: string
  type: MediaType
  title?: string
}>()
const { t } = useTypedI18n()
</script>

<template>
  <v-dialog v-model="open" max-width="960">
    <v-card class="fx-glass-strong overflow-hidden">
      <div class="d-flex align-center justify-space-between pa-3 pa-sm-4">
        <div class="d-flex align-center ga-2 min-w-0">
          <v-chip size="small" color="primary" variant="tonal">{{ t('watch.trailer') }}</v-chip>
          <span class="font-weight-bold text-truncate">{{ title }}</span>
        </div>
        <v-btn variant="text" :icon="mdiClose" :aria-label="t('common.close')" @click="open = false" />
      </div>
      <div v-if="source" class="px-3 px-sm-4">
        <ProviderPlayer
          :key="source.provider_id + source.url"
          :provider-id="source.provider_id"
          :source="source"
          :title-ref="titleRef"
          :type="type"
          :title="title"
        />
      </div>
      <div class="pa-3 px-sm-4 text-caption text-medium-emphasis">{{ t('watch.trailerNote') }}</div>
    </v-card>
  </v-dialog>
</template>
