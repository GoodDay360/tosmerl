import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { api, refreshCsrf } from '@/lib/http'
import { clearAuthTokens, setSessionToken } from '@/lib/authTokens'
import { clearCsrfToken } from '@/lib/csrf'

function jsonResponse(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  })
}

describe('cross-origin auth header fallback', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    clearAuthTokens()
    clearCsrfToken()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
  })

  afterEach(() => {
    clearAuthTokens()
    clearCsrfToken()
    vi.unstubAllGlobals()
  })

  it('stores the preauth token and sends it with the CSRF header on login', async () => {
    fetchMock
      .mockResolvedValueOnce(jsonResponse({ csrf_token: 'csrf-1', preauth_token: 'pre-1' }))
      .mockResolvedValueOnce(
        jsonResponse({
          user: { id: 'u1', username: 'alice', role: 'user' },
          csrf_token: 'csrf-2',
          session_token: 'session-1',
          must_change_password: false,
        }),
      )
    await refreshCsrf('login')
    setSessionToken('header-session')
    await api.post('/auth/login', { username: 'alice', password: 'secret' })

    const [, init] = fetchMock.mock.calls[1] as [string, RequestInit]
    const headers = init.headers as Record<string, string>
    expect(headers['X-CSRF-Token']).toBe('csrf-1')
    expect(headers['X-Preauth-Token']).toBe('pre-1')
    expect(headers['X-Session-Token']).toBe('header-session')
  })

  it('persists the session token and clears it with auth tokens', () => {
    setSessionToken('session-2')
    expect(localStorage.getItem('tosmerl.auth.sessionToken')).toBe('session-2')
    clearAuthTokens()
    expect(localStorage.getItem('tosmerl.auth.sessionToken')).toBeNull()
  })
})
