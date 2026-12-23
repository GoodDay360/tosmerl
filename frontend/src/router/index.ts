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

export interface RouteMeta {
  [key: string]: unknown
  public?: boolean
  bare?: boolean
  allowDuringPasswordChange?: boolean
  admin?: boolean
  titleKey?: string
}

export interface RouteInfo {
  name: string
  meta: RouteMeta
}

interface RouteRecord {
  name: string
  pattern: RegExp
  meta: RouteMeta
}

const ROUTE_RECORDS: RouteRecord[] = [
  {
    name: 'login',
    pattern: /^\/login\/?$/,
    meta: { public: true, bare: true, titleKey: 'auth.title' },
  },
  {
    name: 'change-password',
    pattern: /^\/change-password\/?$/,
    meta: { bare: true, allowDuringPasswordChange: true, titleKey: 'auth.forcedTitle' },
  },
  {
    name: 'home',
    pattern: /^\/(?:index\.html)?\/?$/,
    meta: { titleKey: 'nav.home' },
  },
  { name: 'movies', pattern: /^\/movies\/?$/, meta: { titleKey: 'nav.movies' } },
  { name: 'tv', pattern: /^\/tv\/?$/, meta: { titleKey: 'nav.tv' } },
  { name: 'anime', pattern: /^\/anime\/?$/, meta: { titleKey: 'nav.anime' } },
  { name: 'title', pattern: /^\/title\/[^/]+\/[^/]+\/?$/, meta: { titleKey: 'title.overview' } },
  { name: 'watch', pattern: /^\/watch\/[^/]+\/[^/]+\/?$/, meta: { titleKey: 'watch.nowPlaying' } },
  { name: 'dashboard', pattern: /^\/dashboard\/?$/, meta: { titleKey: 'dashboard.title' } },
  { name: 'api-access', pattern: /^\/api-access\/?$/, meta: { titleKey: 'apiAccess.title' } },
  { name: 'docs', pattern: /^\/docs\/?$/, meta: { titleKey: 'docs.title' } },
  { name: 'admin', pattern: /^\/admin\/?$/, meta: { admin: true, titleKey: 'admin.title' } },
  { name: 'admin-api', pattern: /^\/admin\/api\/?$/, meta: { admin: true, titleKey: 'admin.apiControls' } },
  { name: 'admin-simkl', pattern: /^\/admin\/simkl\/?$/, meta: { admin: true, titleKey: 'admin.simkl' } },
  { name: 'forbidden', pattern: /^\/forbidden\/?$/, meta: { titleKey: 'admin.forbiddenTitle' } },
]

export function matchRouteMeta(pathname: string): RouteInfo {
  const normalized = pathname.replace(/\/+$/, '') || '/'
  for (const record of ROUTE_RECORDS) {
    if (record.pattern.test(normalized)) return { name: record.name, meta: record.meta }
  }
  return { name: 'not-found', meta: { titleKey: 'states.notFoundTitle' } }
}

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

const TARGET_PATHS: Record<string, string> = {
  login: '/login',
  'change-password': '/change-password',
  forbidden: '/forbidden',
  home: '/',
}

export function navigationTargetToPath(target: GuardTarget): string | null {
  if (target === true) return null
  const path = TARGET_PATHS[target.name] ?? '/'
  const query = new URLSearchParams()
  for (const [key, value] of Object.entries(target.query ?? {})) query.set(key, value)
  const qs = query.toString()
  return qs ? `${path}?${qs}` : path
}
