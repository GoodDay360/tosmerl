import { Suspense, Show, createEffect, createMemo, createSignal, lazy, onCleanup, onMount } from 'solid-js'
import { Router, Route, useLocation, useNavigate, type RouteSectionProps } from '@solidjs/router'
import { appI18n, applyDocumentLocale, type MessageKey } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import { applyFlavorToDocument } from '@/theme'
import { initAos, refreshAos } from '@/plugins/aos'
import { matchRouteMeta, navigationTargetToPath, resolveAuthNavigation } from '@/router'
import AppShell from '@/components/layout/AppShell'
import SiteFootbar from '@/components/layout/SiteFootbar'
import { Snackbar, ProgressCircular } from '@/components/ui'
import type { AccentKey, FlavorKey } from '@/theme'
import type { Locale } from '@/i18n'

const LoginPage = lazy(() => import('@/features/auth/LoginPage'))
const ChangePasswordPage = lazy(() => import('@/features/auth/ChangePasswordPage'))
const HomePage = lazy(() => import('@/features/home/HomePage'))
const BrowsePage = lazy(() => import('@/features/catalog/BrowsePage'))
const TitleDetailPage = lazy(() => import('@/features/title/TitleDetailPage'))
const WatchPage = lazy(() => import('@/features/watch/WatchPage'))
const UserDashboardPage = lazy(() => import('@/features/dashboard/UserDashboardPage'))
const UserApiPage = lazy(() => import('@/features/api/UserApiPage'))
const DocsPage = lazy(() => import('@/features/docs/DocsPage'))
const AdminDashboardPage = lazy(() => import('@/features/admin/AdminDashboardPage'))
const AdminApiControlsPage = lazy(() => import('@/features/admin/AdminApiControlsPage'))
const AdminSimklPage = lazy(() => import('@/features/admin/AdminSimklPage'))
const ForbiddenPage = lazy(() => import('@/features/auth/ForbiddenPage'))
const NotFoundPage = lazy(() => import('@/features/auth/NotFoundPage'))

function MoviesRoute() {
  return <BrowsePage type="movie" />
}
function TvRoute() {
  return <BrowsePage type="tv" />
}
function AnimeRoute() {
  return <BrowsePage type="anime" />
}

function syncTheme(flavor: FlavorKey, accent: AccentKey): void {
  applyFlavorToDocument(flavor, accent)
}

function syncLocale(value: Locale): void {
  applyDocumentLocale(value)
}

function updateTitle(key: string | undefined): void {
  const page = typeof key === 'string' ? appI18n.t(key as MessageKey) : ''
  document.title = page ? `${page} | TosMerl` : 'TosMerl'
}

function BootFallback() {
  return (
    <div class="min-h-screen d-flex align-center justify-center">
      <ProgressCircular size={36} />
    </div>
  )
}

function RouteBoundary(props: RouteSectionProps) {
  const location = useLocation()
  const navigate = useNavigate()
  const auth = useAuthStore()
  const prefs = usePreferencesStore()
  const [ready, setReady] = createSignal(false)

  const routeInfo = createMemo(() => matchRouteMeta(location.pathname))
  const fullPath = createMemo(() => location.pathname + location.search + location.hash)
  const guard = createMemo(() => {
    if (!ready()) return null
    const info = routeInfo()
    return resolveAuthNavigation(
      { name: info.name, fullPath: fullPath(), meta: info.meta },
      {
        authenticated: auth.authenticated,
        mustChangePassword: auth.mustChangePassword,
        isAdmin: auth.isAdmin,
      },
    )
  })

  createEffect(() => {
    const target = guard()
    if (target && target !== true) {
      const path = navigationTargetToPath(target)
      if (path) navigate(path, { replace: true })
    }
  })

  createEffect(() => {
    syncTheme(prefs.resolvedFlavor, prefs.accent)
  })
  createEffect(() => {
    syncLocale(prefs.locale)
  })
  createEffect(() => {
    updateTitle(routeInfo().meta.titleKey)
  })
  createEffect(() => {
    const userId = auth.user?.id ?? null
    if (userId) void prefs.hydrateFromServer(userId)
    else prefs.resetHydration()
  })
  createEffect(() => {
    void fullPath()
    window.setTimeout(() => refreshAos(true), 0)
  })

  function onUnauthorized(): void {
    if (!auth.authenticated) return
    const current = fullPath()
    auth.clear()
    prefs.resetHydration()
    if (routeInfo().name !== 'login') {
      const target = resolveAuthNavigation(
        { name: routeInfo().name, fullPath: current, meta: {} },
        { authenticated: false, mustChangePassword: false, isAdmin: false },
      )
      const path = target === true ? '/login' : navigationTargetToPath(target)
      if (path) navigate(path, { replace: true })
    }
  }

  onMount(() => {
    window.addEventListener('tosmerl:unauthorized', onUnauthorized)
    void initAos().then(() => refreshAos(true))
    void auth.bootstrap().finally(() => setReady(true))
  })
  onCleanup(() => {
    window.removeEventListener('tosmerl:unauthorized', onUnauthorized)
  })

  return (
    <>
      <Show when={ready() && guard() === true} fallback={<BootFallback />}>
        <Show
          when={routeInfo().meta.bare === true}
          fallback={
            <AppShell>
              <Suspense fallback={<BootFallback />}>{props.children}</Suspense>
            </AppShell>
          }
        >
          <Suspense fallback={<BootFallback />}>{props.children}</Suspense>
        </Show>
        <SiteFootbar />
      </Show>
      <Snackbar />
    </>
  )
}

export default function App() {
  return (
    <Router root={RouteBoundary}>
      <Route path="/login" component={LoginPage} />
      <Route path="/change-password" component={ChangePasswordPage} />
      <Route path="/" component={HomePage} />
      <Route path="/movies" component={MoviesRoute} />
      <Route path="/tv" component={TvRoute} />
      <Route path="/anime" component={AnimeRoute} />
      <Route path="/title/:type/:simklId" component={TitleDetailPage} />
      <Route path="/watch/:type/:simklId" component={WatchPage} />
      <Route path="/dashboard" component={UserDashboardPage} />
      <Route path="/api-access" component={UserApiPage} />
      <Route path="/docs" component={DocsPage} />
      <Route path="/admin" component={AdminDashboardPage} />
      <Route path="/admin/api" component={AdminApiControlsPage} />
      <Route path="/admin/simkl" component={AdminSimklPage} />
      <Route path="/forbidden" component={ForbiddenPage} />
      <Route path="*" component={NotFoundPage} />
    </Router>
  )
}
