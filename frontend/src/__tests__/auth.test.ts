import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { api, refreshCsrf } from '@/lib/http'
import { AUTH_CACHE_KEY, useAuthStore } from '@/stores/auth'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn(), post: vi.fn(), put: vi.fn() },
  refreshCsrf: vi.fn(),
}))

const mockedGet = vi.mocked(api.get)
const mockedPost = vi.mocked(api.post)
const mockedRefreshCsrf = vi.mocked(refreshCsrf)

describe('auth store', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    localStorage.clear()
    mockedGet.mockReset()
    mockedPost.mockReset()
    mockedRefreshCsrf.mockReset()
  })

  it('refreshes /auth/me after login so api_access_enabled is populated', async () => {
    mockedRefreshCsrf.mockResolvedValue('csrf-pre')
    mockedPost.mockResolvedValueOnce({
      user: { id: 'u1', username: 'admin', role: 'admin' },
      csrf_token: 'csrf-login',
      must_change_password: false,
    })
    mockedGet.mockResolvedValueOnce({
      user: { id: 'u1', username: 'admin', role: 'admin', api_access_enabled: true },
      api_access_enabled: true,
      must_change_password: false,
    })
    const auth = useAuthStore()
    await auth.login('admin', 'secret')
    expect(mockedRefreshCsrf).toHaveBeenCalledWith('login')
    expect(mockedGet).toHaveBeenCalledWith('/auth/me')
    expect(auth.apiAccessEnabled).toBe(true)
    expect(auth.authenticated).toBe(true)
  })

  it('loads api_access_enabled during bootstrap too', async () => {
    mockedGet
      .mockResolvedValueOnce({
        authenticated: true,
        user: { id: 'u1', username: 'admin', role: 'admin' },
        csrf_token: 'csrf-session',
        must_change_password: false,
      })
      .mockResolvedValueOnce({ user: { id: 'u1', username: 'admin', role: 'admin' }, api_access_enabled: true })
    const auth = useAuthStore()
    await auth.bootstrap()
    expect(auth.authenticated).toBe(true)
    expect(auth.apiAccessEnabled).toBe(true)
    expect(mockedGet.mock.calls.map((c) => c[0])).toEqual(['/auth/session', '/auth/me'])
    expect(JSON.parse(localStorage.getItem(AUTH_CACHE_KEY) ?? '{}')).toMatchObject({
      id: 'u1',
      username: 'admin',
      must_change_password: false,
    })
  })

  it('keeps the cached user through a transient session-check failure', async () => {
    vi.useFakeTimers()
    try {
      localStorage.setItem(
        AUTH_CACHE_KEY,
        JSON.stringify({ id: 'u1', username: 'alice', role: 'user', must_change_password: false }),
      )
      const networkError = Object.assign(new Error('network down'), { status: 0 })
      mockedGet.mockRejectedValue(networkError)
      const auth = useAuthStore()
      const pending = auth.bootstrap()
      await vi.runAllTimersAsync()
      await pending
      expect(auth.authenticated).toBe(true)
      expect(auth.user?.username).toBe('alice')
      expect(mockedGet).toHaveBeenCalledTimes(3)
      expect(localStorage.getItem(AUTH_CACHE_KEY)).not.toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('clears the cached user when the server explicitly reports no session', async () => {
    localStorage.setItem(AUTH_CACHE_KEY, JSON.stringify({ id: 'u1', username: 'alice', role: 'user' }))
    mockedGet.mockResolvedValueOnce({ authenticated: false })
    const auth = useAuthStore()
    await auth.bootstrap()
    expect(auth.authenticated).toBe(false)
    expect(localStorage.getItem(AUTH_CACHE_KEY)).toBeNull()
    expect(mockedGet).toHaveBeenCalledTimes(1)
  })

  it('removes the cached user on logout', async () => {
    mockedRefreshCsrf.mockResolvedValue('csrf-pre')
    mockedPost.mockResolvedValueOnce({
      user: { id: 'u1', username: 'admin', role: 'admin' },
      csrf_token: 'csrf-login',
      must_change_password: false,
    })
    mockedGet.mockResolvedValueOnce({ user: { id: 'u1', username: 'admin', role: 'admin' } })
    const auth = useAuthStore()
    await auth.login('admin', 'secret')
    expect(localStorage.getItem(AUTH_CACHE_KEY)).not.toBeNull()
    mockedPost.mockResolvedValueOnce(undefined)
    await auth.logout()
    expect(localStorage.getItem(AUTH_CACHE_KEY)).toBeNull()
  })
})
