import { describe, expect, it } from 'vitest'
import { resolveAuthNavigation, sanitizeRedirect } from '@/router'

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
