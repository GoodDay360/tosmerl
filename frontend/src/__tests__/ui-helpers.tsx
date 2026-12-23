import { render } from '@solidjs/testing-library'
import { MemoryRouter, Route, createMemoryHistory, useLocation, useNavigate } from '@solidjs/router'
import type { JSX } from 'solid-js'
import { buildThemes, type FlavorKey } from '@/theme'
import { applyDocumentLocale, setLocale, type Locale } from '@/i18n'
import { usePreferencesStore } from '@/stores/preferences'
import { useAuthStore } from '@/stores/auth'
import { useUiStore } from '@/stores/ui'

export function createUiContext(flavor: FlavorKey, locale: Locale) {
  localStorage.setItem('tosmerl.theme', flavor)
  localStorage.setItem('tosmerl.locale', locale)
  applyDocumentLocale(locale)
  const prefs = usePreferencesStore()
  const auth = useAuthStore()
  const ui = useUiStore()
  auth.reset()
  ui.reset()
  prefs.resetHydration()
  prefs.setTheme(flavor, false)
  prefs.setAccent('mauve', false)
  prefs.setLocale(locale, false)
  setLocale(locale)
  return { flavor, locale, themes: buildThemes('mauve'), prefs, auth, ui }
}

function routePathFor(path: string): string {
  if (path.startsWith('/title/')) return '/title/:type/:simklId'
  if (path.startsWith('/watch/')) return '/watch/:type/:simklId'
  if (/^\/movies(?:\?|$)/.test(path)) return '/movies'
  if (/^\/tv(?:\?|$)/.test(path)) return '/tv'
  if (/^\/anime(?:\?|$)/.test(path)) return '/anime'
  return path.split('?')[0] || '/'
}

export interface MountOptions {
  path?: string
  container?: HTMLElement
}

export function mountWithApp(
  ui: () => JSX.Element,
  context: ReturnType<typeof createUiContext>,
  options: MountOptions = {},
) {
  const path = options.path ?? '/'
  const history = createMemoryHistory()
  history.set({ value: path })
  let currentLocation: ReturnType<typeof useLocation> | undefined
  let navigateFn: ReturnType<typeof useNavigate> | undefined
  const Page = () => {
    currentLocation = useLocation()
    navigateFn = useNavigate()
    return ui()
  }
  const routePath = routePathFor(path)
  const result = render(
    () => (
      <MemoryRouter history={history} root={(rootProps) => <>{rootProps.children}</>}>
        <Route path={routePath} component={Page} />
        <Route path="*" component={Page} />
      </MemoryRouter>
    ),
    options.container ? { container: options.container } : {},
  )
  return {
    ...result,
    history,
    context,
    get location() {
      return currentLocation
    },
    get navigate() {
      return navigateFn
    },
  }
}

export async function mountWithVApp(
  component: (props: Record<string, unknown>) => JSX.Element,
  context: ReturnType<typeof createUiContext>,
  props: Record<string, unknown> = {},
  path = '/',
) {
  return mountWithApp(() => component(props), context, { path })
}
