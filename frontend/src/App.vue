<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useLocale, useTheme } from 'vuetify'
import { appI18n, applyDocumentLocale, type MessageKey } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import { useUiStore } from '@/stores/ui'
import { applyFlavorToDocument, buildThemes, type AccentKey, type FlavorKey } from '@/theme'
import { initAos, refreshAos } from '@/plugins/aos'
import type { Locale } from '@/i18n'
import AppShell from '@/components/layout/AppShell.vue'
import SiteFootbar from '@/components/layout/SiteFootbar.vue'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const prefs = usePreferencesStore()
const ui = useUiStore()
const theme = useTheme()
const { current: vuetifyLocale } = useLocale()

const bare = computed(() => route.meta.bare === true)

function syncTheme(flavor: FlavorKey, accent: AccentKey): void {
  theme.themes.value = {
    ...theme.themes.value,
    ...buildThemes(accent),
  } as unknown as typeof theme.themes.value
  void theme.change(flavor, false)
  applyFlavorToDocument(flavor, accent)
}

function syncLocale(value: Locale): void {
  appI18n.global.locale.value = value
  vuetifyLocale.value = value
  applyDocumentLocale(value)
}

function updateTitle(): void {
  const key = route.meta.titleKey
  const page = typeof key === 'string' ? appI18n.global.t(key as MessageKey) : ''
  document.title = page ? `${page} | TosMerl` : 'TosMerl'
}

watch([() => prefs.resolvedFlavor, () => prefs.accent], ([flavor, accent]) => syncTheme(flavor, accent), {
  immediate: true,
})
watch(() => prefs.locale, syncLocale, { immediate: true })
watch(() => prefs.locale, updateTitle)
watch(() => route.meta.titleKey, updateTitle)

watch(
  () => auth.user?.id ?? null,
  (userId) => {
    if (userId) void prefs.hydrateFromServer(userId)
    else prefs.resetHydration()
  },
  { immediate: true },
)

watch(
  () => route.fullPath,
  async () => {
    await nextTick()
    refreshAos(true)
  },
)

function onUnauthorized(): void {
  if (!auth.authenticated) return
  const current = router.currentRoute.value
  auth.clear()
  prefs.resetHydration()
  if (current.name !== 'login') {
    void router.push({
      name: 'login',
      query: current.fullPath && current.fullPath !== '/' ? { redirect: current.fullPath } : {},
    })
  }
}

onMounted(() => {
  void initAos()
  window.addEventListener('tosmerl:unauthorized', onUnauthorized)
})
onBeforeUnmount(() => window.removeEventListener('tosmerl:unauthorized', onUnauthorized))
</script>

<template>
  <v-app>
    <template v-if="bare">
      <router-view v-slot="{ Component, route: current }">
        <component :is="Component" :key="current.fullPath" />
      </router-view>
    </template>
    <AppShell v-else>
      <router-view v-slot="{ Component, route: current }">
        <component :is="Component" :key="current.fullPath" />
      </router-view>
    </AppShell>

    <SiteFootbar />

    <v-snackbar v-model="ui.snackbar" :color="ui.color" :timeout="ui.timeout" location="bottom center">
      {{ ui.message }}
    </v-snackbar>
  </v-app>
</template>
