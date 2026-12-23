import { describe, expect, it } from 'vitest'
import { matchRouteMeta, navigationTargetToPath, resolveAuthNavigation, sanitizeRedirect } from '@/router'

describe('router auth guard', () => {
  const authed = { authenticated: true, mustChangePassword: false, isAdmin: false }
  const guest = { authenticated: false, mustChangePassword: false, isAdmin: false }

  it('sanitizes redirects to internal paths only', () => {
    expect(sanitizeRedirect('/movies?genre=action#top')).toBe('/movies?genre=action#top')
    expect(sanitizeRedirect('//evil.example/path')).toBe('/')
    expect(sanitizeRedirect('https://evil.example/path')).toBe('/')
    expect(sanitizeRedirect('/\\evil.example')).toBe('/')
    expect(sanitizeRedirect('/ok\u0000bad')).toBe('/')
    expect(sanitizeRedirect(undefined)).toBe('/')
    expect(sanitizeRedirect('/javascript:alert(1)')).toBe('/')
  })

  it('redirects unauthenticated navigation to login with internal redirect', () => {
    const target = resolveAuthNavigation({ name: 'movies', fullPath: '/movies?genre=action', meta: {} }, guest)
    expect(target).toEqual({ name: 'login', query: { redirect: '/movies?genre=action' } })
    const home = resolveAuthNavigation({ name: 'home', fullPath: '/', meta: {} }, guest)
    expect(home).toEqual({ name: 'login', query: {} })
  })

  it('allows public login only when signed out and redirects signed-in users', () => {
    expect(resolveAuthNavigation({ name: 'login', fullPath: '/login', meta: { public: true } }, guest)).toBe(true)
    expect(resolveAuthNavigation({ name: 'login', fullPath: '/login', meta: { public: true } }, authed)).toBe(true)
    expect(
      resolveAuthNavigation(
        { name: 'login', fullPath: '/login', meta: { public: true } },
        { ...authed, mustChangePassword: true },
      ),
    ).toEqual({ name: 'change-password' })
  })

  it('forces password change and blocks non-admin admin routes', () => {
    expect(
      resolveAuthNavigation({ name: 'home', fullPath: '/', meta: {} }, { ...authed, mustChangePassword: true }),
    ).toEqual({ name: 'change-password', query: {} })
    expect(
      resolveAuthNavigation(
        { name: 'movies', fullPath: '/movies?genre=action', meta: {} },
        { ...authed, mustChangePassword: true },
      ),
    ).toEqual({ name: 'change-password', query: { redirect: '/movies?genre=action' } })
    expect(
      resolveAuthNavigation(
        { name: 'change-password', fullPath: '/change-password', meta: { allowDuringPasswordChange: true } },
        { ...authed, mustChangePassword: true },
      ),
    ).toBe(true)
    expect(resolveAuthNavigation({ name: 'admin', fullPath: '/admin', meta: { admin: true } }, authed)).toEqual({
      name: 'forbidden',
    })
    expect(
      resolveAuthNavigation({ name: 'admin', fullPath: '/admin', meta: { admin: true } }, { ...authed, isAdmin: true }),
    ).toBe(true)
  })
})

describe('route metadata and target paths', () => {
  it('matches route metadata for pages, params and fallback', () => {
    expect(matchRouteMeta('/login')).toMatchObject({ name: 'login', meta: { public: true, bare: true } })
    expect(matchRouteMeta('/title/movie/53992')).toMatchObject({ name: 'title', meta: { titleKey: 'title.overview' } })
    expect(matchRouteMeta('/admin/api')).toMatchObject({ name: 'admin-api', meta: { admin: true } })
    expect(matchRouteMeta('/missing/page')).toMatchObject({ name: 'not-found' })
  })

  it('builds navigation paths from guard targets', () => {
    expect(navigationTargetToPath(true)).toBeNull()
    expect(navigationTargetToPath({ name: 'home' })).toBe('/')
    expect(navigationTargetToPath({ name: 'login', query: { redirect: '/movies?genre=action' } })).toBe(
      '/login?redirect=%2Fmovies%3Fgenre%3Daction',
    )
  })
})
