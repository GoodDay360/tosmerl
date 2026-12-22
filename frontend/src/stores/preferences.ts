import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { api } from '@/lib/http'
import {
  applyFlavorToDocument,
  getStoredAccent,
  getStoredFlavor,
  isAccentKey,
  isThemeMode,
  persistAccent,
  persistFlavor,
  prefersDarkScheme,
  resolveFlavor,
  type AccentKey,
  type FlavorKey,
  type ThemeMode,
} from '@/theme'
import { getStoredLocale, isLocale, persistLocale, resolveInitialLocale, type Locale } from '@/i18n'
import type { UserSettings } from '@/lib/types'

export const usePreferencesStore = defineStore('preferences', () => {
  const theme = ref<ThemeMode>(getStoredFlavor())
  const accent = ref<AccentKey>(getStoredAccent())
  const locale = ref<Locale>(resolveInitialLocale(getStoredLocale()))
  const systemDark = ref(prefersDarkScheme())
  let hydratedUserId: string | null = null

  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    const media = window.matchMedia('(prefers-color-scheme: dark)')
    const onSchemeChange = (event: MediaQueryListEvent) => {
      systemDark.value = event.matches
    }
    if (typeof media.addEventListener === 'function') {
      media.addEventListener('change', onSchemeChange)
    }
  }

  const resolvedFlavor = computed<FlavorKey>(() => resolveFlavor(theme.value, systemDark.value))

  function setTheme(value: ThemeMode, sync = true): void {
    if (!isThemeMode(value)) return
    theme.value = value
    persistFlavor(value)
    applyFlavorToDocument(resolvedFlavor.value, accent.value)
    if (sync) void syncServer({ theme: value })
  }

  function setAccent(value: AccentKey, sync = true): void {
    if (!isAccentKey(value)) return
    accent.value = value
    persistAccent(value)
    applyFlavorToDocument(resolvedFlavor.value, value)
    if (sync) void syncServer({ accent: value })
  }

  function setLocale(value: Locale, sync = true): void {
    if (!isLocale(value)) return
    locale.value = value
    persistLocale(value)
    if (sync) void syncServer({ locale: value })
  }

  async function syncServer(patch: { locale?: Locale; theme?: ThemeMode; accent?: AccentKey }): Promise<void> {
    try {
      await api.patch<UserSettings>('/user/settings', patch)
    } catch {
      /* local preference still applies; server sync retries on next change */
    }
  }

  async function hydrateFromServer(userId: string | null, force = false): Promise<void> {
    if (!userId) {
      hydratedUserId = null
      return
    }
    if (!force && hydratedUserId === userId) return
    hydratedUserId = userId
    try {
      const settings = await api.get<UserSettings>('/user/settings')
      if (settings.theme && isThemeMode(settings.theme)) {
        theme.value = settings.theme
        persistFlavor(settings.theme)
      }
      if (settings.accent && isAccentKey(settings.accent)) {
        accent.value = settings.accent
        persistAccent(settings.accent)
      }
      if (settings.locale && isLocale(settings.locale)) {
        locale.value = settings.locale
        persistLocale(settings.locale)
      }
      applyFlavorToDocument(resolvedFlavor.value, accent.value)
    } catch {
      /* keep cached preferences */
    }
  }

  function resetHydration(): void {
    hydratedUserId = null
  }

  return {
    theme,
    accent,
    resolvedFlavor,
    locale,
    setTheme,
    setAccent,
    setLocale,
    hydrateFromServer,
    resetHydration,
  }
})
