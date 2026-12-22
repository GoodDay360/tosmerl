import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { api, refreshCsrf } from '@/lib/http'
import { useAuthStore } from '@/stores/auth'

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
  })
})
