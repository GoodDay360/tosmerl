<script setup lang="ts">
import { mdiTranslate, mdiCheck } from '@mdi/js'
import { useTypedI18n, type Locale } from '@/i18n'
import { usePreferencesStore } from '@/stores/preferences'

const { t } = useTypedI18n()
const prefs = usePreferencesStore()
const options: Array<{ value: Locale; key: 'lang.en' | 'lang.km' }> = [
  { value: 'en', key: 'lang.en' },
  { value: 'km', key: 'lang.km' },
]
</script>

<template>
  <v-menu location="bottom end">
    <template #activator="{ props }">
      <v-btn
        v-bind="props"
        variant="text"
        size="small"
        :icon="mdiTranslate"
        :aria-label="t('nav.language')"
        :title="t('nav.language')"
      />
    </template>
    <v-list density="compact" min-width="160">
      <v-list-subheader>{{ t('nav.language') }}</v-list-subheader>
      <v-list-item
        v-for="opt in options"
        :key="opt.value"
        :prepend-icon="prefs.locale === opt.value ? mdiCheck : undefined"
        :active="prefs.locale === opt.value"
        link
        @click="prefs.setLocale(opt.value)"
      >
        <v-list-item-title>{{ t(opt.key) }}</v-list-item-title>
      </v-list-item>
    </v-list>
  </v-menu>
</template>
