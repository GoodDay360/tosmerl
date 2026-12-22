import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { appI18n, type MessageKey } from '@/i18n'
import { useAuthStore } from '@/stores/auth'

export function sanitizeRedirect(raw: unknown): string {
  if (typeof raw !== 'string') return '/'
  const value = raw.trim()
  if (!value.startsWith('/') || value.startsWith('//') || value.includes('\\')) return '/'
  if (/[\u0000-\u001f\u007f]/.test(value)) return '/'
  if (/^\/[a-z][a-z0-9+.-]*:/i.test(value)) return '/'
  try {
    const parsed = new URL(value, 'http://tosmerl.local')
    if (parsed.origin !== 'http://tosmerl.local') return '/'
    return `${parsed.pathname}${parsed.search}${parsed.hash}`
  } catch {
    return '/'
  }
}

export interface AuthGuardState {
  authenticated: boolean
  mustChangePassword: boolean
  isAdmin: boolean
}

export type GuardTarget =
  | {
      name: 'login' | 'change-password' | 'forbidden' | 'home'
      query?: Record<string, string>
    }
  | true

export function resolveAuthNavigation(
  to: { name?: string | symbol | null; fullPath: string; meta: Record<string, unknown> },
  auth: AuthGuardState,
): GuardTarget {
  const isPublic = to.meta.public === true
  const allowDuringPasswordChange = to.meta.allowDuringPasswordChange === true

  if (isPublic) {
    if (to.name === 'login' && auth.authenticated) {
      if (auth.mustChangePassword) return { name: 'change-password' }
      return true
    }
    return true
  }

  if (!auth.authenticated) {
    return {
      name: 'login',
      query: to.fullPath && to.fullPath !== '/' ? { redirect: sanitizeRedirect(to.fullPath) } : {},
    }
  }

  if (auth.mustChangePassword && !allowDuringPasswordChange) {
    const redirect = sanitizeRedirect(to.fullPath)
    return { name: 'change-password', query: redirect !== '/' ? { redirect } : {} }
  }

  if (to.meta.admin === true && !auth.isAdmin) return { name: 'forbidden' }
  return true
}

const routes: RouteRecordRaw[] = [
  {
    path: '/login',
    name: 'login',
    component: () => import('@/features/auth/LoginPage.vue'),
    meta: { public: true, bare: true, titleKey: 'auth.title' },
  },
  {
    path: '/change-password',
    name: 'change-password',
    component: () => import('@/features/auth/ChangePasswordPage.vue'),
    meta: { bare: true, allowDuringPasswordChange: true, titleKey: 'auth.forcedTitle' },
  },
  {
    path: '/',
    name: 'home',
    component: () => import('@/features/home/HomePage.vue'),
    meta: { titleKey: 'nav.home' },
  },
  {
    path: '/movies',
    name: 'movies',
    component: () => import('@/features/catalog/BrowsePage.vue'),
    props: { type: 'movie' },
    meta: { titleKey: 'nav.movies' },
  },
  {
    path: '/tv',
    name: 'tv',
    component: () => import('@/features/catalog/BrowsePage.vue'),
    props: { type: 'tv' },
    meta: { titleKey: 'nav.tv' },
  },
  {
    path: '/anime',
    name: 'anime',
    component: () => import('@/features/catalog/BrowsePage.vue'),
    props: { type: 'anime' },
    meta: { titleKey: 'nav.anime' },
  },
  {
    path: '/title/:type/:simklId',
    name: 'title',
    component: () => import('@/features/title/TitleDetailPage.vue'),
    meta: { titleKey: 'title.overview' },
  },
  {
    path: '/watch/:type/:simklId',
    name: 'watch',
    component: () => import('@/features/watch/WatchPage.vue'),
    meta: { titleKey: 'watch.nowPlaying' },
  },
  {
    path: '/dashboard',
    name: 'dashboard',
    component: () => import('@/features/dashboard/UserDashboardPage.vue'),
    meta: { titleKey: 'dashboard.title' },
  },
  {
    path: '/api-access',
    name: 'api-access',
    component: () => import('@/features/api/UserApiPage.vue'),
    meta: { titleKey: 'apiAccess.title' },
  },
  {
    path: '/docs',
    name: 'docs',
    component: () => import('@/features/docs/DocsPage.vue'),
    meta: { titleKey: 'docs.title' },
  },
  {
    path: '/admin',
    name: 'admin',
    component: () => import('@/features/admin/AdminDashboardPage.vue'),
    meta: { admin: true, titleKey: 'admin.title' },
  },
  {
    path: '/admin/api',
    name: 'admin-api',
    component: () => import('@/features/admin/AdminApiControlsPage.vue'),
    meta: { admin: true, titleKey: 'admin.apiControls' },
  },
  {
    path: '/admin/simkl',
    name: 'admin-simkl',
    component: () => import('@/features/admin/AdminSimklPage.vue'),
    meta: { admin: true, titleKey: 'admin.simkl' },
  },
  {
    path: '/forbidden',
    name: 'forbidden',
    component: () => import('@/features/auth/ForbiddenPage.vue'),
    meta: { titleKey: 'admin.forbiddenTitle' },
  },
  {
    path: '/:pathMatch(.*)*',
    name: 'not-found',
    component: () => import('@/features/auth/NotFoundPage.vue'),
    meta: { titleKey: 'states.notFoundTitle' },
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
  scrollBehavior(_to, _from, savedPosition) {
    return savedPosition ?? { top: 0 }
  },
})

router.beforeEach(async (to) => {
  const auth = useAuthStore()
  await auth.bootstrap()
  const target = resolveAuthNavigation(to, {
    authenticated: auth.authenticated,
    mustChangePassword: auth.mustChangePassword,
    isAdmin: auth.isAdmin,
  })
  if (target === true) return true
  return target
})

router.afterEach((to) => {
  const key = to.meta.titleKey
  const pageTitle = typeof key === 'string' ? appI18n.global.t(key as MessageKey) : ''
  document.title = pageTitle ? `${pageTitle} | TosMerl` : 'TosMerl'
})

export default router
