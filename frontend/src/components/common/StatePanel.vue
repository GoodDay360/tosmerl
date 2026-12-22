<script setup lang="ts">
import { computed } from 'vue'
import { mdiAlertCircle, mdiInboxOutline, mdiLockOutline, mdiLoading } from '@mdi/js'
import { useTypedI18n } from '@/i18n'

const props = withDefaults(
  defineProps<{
    kind?: 'loading' | 'empty' | 'error' | 'forbidden'
    title?: string
    body?: string
    retryLabel?: string
    showRetry?: boolean
  }>(),
  { kind: 'empty', showRetry: false },
)
const emit = defineEmits<{ retry: [] }>()
const { t } = useTypedI18n()

const icon = computed(() => {
  if (props.kind === 'error') return mdiAlertCircle
  if (props.kind === 'forbidden') return mdiLockOutline
  if (props.kind === 'loading') return mdiLoading
  return mdiInboxOutline
})
const resolvedTitle = computed(() => {
  if (props.title) return props.title
  if (props.kind === 'error') return t('states.errorTitle')
  if (props.kind === 'forbidden') return t('states.forbiddenTitle')
  return t('states.emptyTitle')
})
const resolvedBody = computed(() => props.body ?? (props.kind === 'loading' ? t('app.loading') : ''))
</script>

<template>
  <v-card class="fx-glass pa-6 pa-md-8 text-center" elevation="0">
    <div v-if="kind === 'loading'" class="d-flex flex-column align-center ga-4 py-6">
      <v-icon :icon="icon" size="40" class="fx-spin text-primary" />
      <div class="text-body-2 text-medium-emphasis">{{ resolvedBody }}</div>
      <slot name="loading" />
    </div>
    <v-sheet v-else color="transparent" class="d-flex flex-column align-center ga-3 py-4">
      <v-icon
        :icon="icon"
        size="42"
        :color="kind === 'error' ? 'error' : kind === 'forbidden' ? 'warning' : 'primary'"
      />
      <h3 class="text-h6">{{ resolvedTitle }}</h3>
      <p v-if="resolvedBody" class="text-body-2 text-medium-emphasis fx-max-copy">{{ resolvedBody }}</p>
      <div v-if="showRetry || $slots.default" class="d-flex flex-wrap justify-center ga-2 pt-2">
        <v-btn v-if="showRetry" color="primary" variant="flat" @click="emit('retry')">
          {{ retryLabel ?? t('common.retry') }}
        </v-btn>
        <slot />
      </div>
    </v-sheet>
  </v-card>
</template>

<style scoped>
.fx-spin {
  animation: fx-rotate 1s linear infinite;
}
@keyframes fx-rotate {
  to {
    transform: rotate(360deg);
  }
}
.fx-max-copy {
  max-width: 52ch;
}
</style>
