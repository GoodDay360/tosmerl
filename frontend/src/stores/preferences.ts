import { createStore } from 'solid-js/store'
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
import {
  getStoredLocale,
  isLocale,
  persistLocale,
  resolveInitialLocale,
  setLocale as setI18nLocale,
  type Locale,
} from '@/i18n'
import type { UserSettings } from '@/lib/types'

interface PreferencesState {
  theme: ThemeMode
  accent: AccentKey
  locale: Locale
  systemDark: boolean
}

const [state, setState] = createStore<PreferencesState>({
  theme: getStoredFlavor(),
  accent: getStoredAccent(),
  locale: resolveInitialLocale(getStoredLocale()),
  systemDark: prefersDarkScheme(),
})

let hydratedUserId: string | null = null

if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
  const media = window.matchMedia('(prefers-color-scheme: dark)')
  const onSchemeChange = (event: MediaQueryListEvent) => {
    setState('systemDark', event.matches)
  }
  if (typeof media.addEventListener === 'function') {
    media.addEventListener('change', onSchemeChange)
  }
}

function resolvedFlavor(): FlavorKey {
  return resolveFlavor(state.theme, state.systemDark)
}

async function syncServer(patch: { locale?: Locale; theme?: ThemeMode; accent?: AccentKey }): Promise<void> {
  try {
    await api.patch<UserSettings>('/user/settings', patch)
  } catch {
    /* local preference still applies; server sync retries on next change */
  }
}

function setTheme(value: ThemeMode, sync = true): void {
  if (!isThemeMode(value)) return
  setState('theme', value)
  persistFlavor(value)
  applyFlavorToDocument(resolvedFlavor(), state.accent)
  if (sync) void syncServer({ theme: value })
}

function setAccent(value: AccentKey, sync = true): void {
  if (!isAccentKey(value)) return
  setState('accent', value)
  persistAccent(value)
  applyFlavorToDocument(resolvedFlavor(), value)
  if (sync) void syncServer({ accent: value })
}

function setLocale(value: Locale, sync = true): void {
  if (!isLocale(value)) return
  setState('locale', value)
  persistLocale(value)
  setI18nLocale(value)
  if (sync) void syncServer({ locale: value })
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
      setState('theme', settings.theme)
      persistFlavor(settings.theme)
    }
    if (settings.accent && isAccentKey(settings.accent)) {
      setState('accent', settings.accent)
      persistAccent(settings.accent)
    }
    if (settings.locale && isLocale(settings.locale)) {
      setState('locale', settings.locale)
      persistLocale(settings.locale)
      setI18nLocale(settings.locale)
    }
    applyFlavorToDocument(resolvedFlavor(), state.accent)
  } catch {
    /* keep cached preferences */
  }
}

function resetHydration(): void {
  hydratedUserId = null
}

const preferencesStore = {
  get theme() {
    return state.theme
  },
  get accent() {
    return state.accent
  },
  get resolvedFlavor() {
    return resolvedFlavor()
  },
  get locale() {
    return state.locale
  },
  setTheme,
  setAccent,
  setLocale,
  hydrateFromServer,
  resetHydration,
}

export function usePreferencesStore() {
  return preferencesStore
}
