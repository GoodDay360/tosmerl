import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import { api, refreshCsrf } from '@/lib/http'
import { clearCsrfToken, setCsrfToken } from '@/lib/csrf'
import type { LoginResponse, SessionResponse, User } from '@/lib/types'

export const AUTH_CACHE_KEY = 'tosmerl.auth.user'
const BOOTSTRAP_RETRY_DELAYS_MS = [300, 600]

function readCachedUser(): User | null {
  try {
    if (typeof localStorage === 'undefined') return null
    const raw = localStorage.getItem(AUTH_CACHE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Record<string, unknown> | null
    if (!parsed || typeof parsed !== 'object') return null
    if (typeof parsed.id !== 'string' || typeof parsed.username !== 'string') return null
    if (parsed.role !== 'user' && parsed.role !== 'admin') return null
    return parsed as unknown as User
  } catch {
    return null
  }
}

function cacheUser(user: User | null): void {
  try {
    if (typeof localStorage === 'undefined') return
    if (user) localStorage.setItem(AUTH_CACHE_KEY, JSON.stringify(user))
    else localStorage.removeItem(AUTH_CACHE_KEY)
  } catch {
    /* storage can be unavailable */
  }
}

function isTransientAuthError(error: unknown): boolean {
  const status = (error as { status?: unknown } | null)?.status
  if (typeof status !== 'number') return true
  return status === 0 || status === 408 || status === 429 || status >= 500
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

export const useAuthStore = defineStore('auth', () => {
  const user = ref<User | null>(null)
  const initialized = ref(false)
  const mustChangePassword = ref(false)
  const apiAccessEnabled = ref(false)

  const authenticated = computed(() => user.value !== null)
  const isAdmin = computed(() => user.value?.role === 'admin')

  function persistCurrentUser(): void {
    cacheUser(user.value)
  }

  function applySession(payload: { user?: User; csrf_token?: string; must_change_password?: boolean }): void {
    const mustChange = Boolean(payload.must_change_password ?? payload.user?.must_change_password)
    mustChangePassword.value = mustChange
    apiAccessEnabled.value = Boolean(payload.user?.api_access_enabled)
    user.value = payload.user ? { ...payload.user, must_change_password: mustChange } : null
    if (payload.csrf_token) setCsrfToken(payload.csrf_token)
    persistCurrentUser()
  }

  function clear(): void {
    user.value = null
    mustChangePassword.value = false
    apiAccessEnabled.value = false
    clearCsrfToken()
    cacheUser(null)
  }

  async function requestSession(): Promise<SessionResponse> {
    let lastError: unknown
    for (let attempt = 0; attempt <= BOOTSTRAP_RETRY_DELAYS_MS.length; attempt++) {
      try {
        return await api.get<SessionResponse>('/auth/session')
      } catch (error) {
        lastError = error
        const offline = typeof navigator !== 'undefined' && navigator.onLine === false
        if (!isTransientAuthError(error) || offline || attempt === BOOTSTRAP_RETRY_DELAYS_MS.length) break
        await sleep(BOOTSTRAP_RETRY_DELAYS_MS[attempt])
      }
    }
    throw lastError
  }

  async function bootstrap(): Promise<void> {
    if (initialized.value) return
    const cached = readCachedUser()
    if (cached) {
      user.value = cached
      mustChangePassword.value = Boolean(cached.must_change_password)
      apiAccessEnabled.value = Boolean(cached.api_access_enabled)
    }
    try {
      const session = await requestSession()
      if (session.authenticated && session.user) {
        applySession(session)
        try {
          const me = await api.get<{ user?: User; api_access_enabled?: boolean; must_change_password?: boolean }>(
            '/auth/me',
          )
          if (me.user) {
            user.value = { ...user.value, ...me.user }
            persistCurrentUser()
          }
          if (typeof me.api_access_enabled === 'boolean') {
            apiAccessEnabled.value = me.api_access_enabled
            persistCurrentUser()
          }
          if (typeof me.must_change_password === 'boolean') {
            mustChangePassword.value = me.must_change_password
            persistCurrentUser()
          }
        } catch {
          /* session already gives the essentials */
        }
      } else {
        clear()
      }
    } catch (error) {
      // Keep the cached user through transient network/5xx failures (offline use and
      // deploys where the backend restarts) instead of forcing a fresh login.
      if (!isTransientAuthError(error) || !cached) clear()
    } finally {
      initialized.value = true
    }
  }

  async function login(username: string, password: string): Promise<LoginResponse> {
    await refreshCsrf('login')
    const response = await api.post<LoginResponse>('/auth/login', { username, password })
    applySession(response)
    await refreshMe()
    return response
  }

  async function logout(): Promise<void> {
    try {
      await api.post<void>('/auth/logout')
    } catch {
      /* session may already be gone */
    } finally {
      clear()
    }
  }

  async function changePassword(currentPassword: string, newPassword: string): Promise<void> {
    const response = await api.put<{ csrf_token: string }>('/user/password', {
      current_password: currentPassword,
      new_password: newPassword,
    })
    if (response?.csrf_token) setCsrfToken(response.csrf_token)
    mustChangePassword.value = false
    if (user.value) user.value = { ...user.value, must_change_password: false, password_set: true }
    persistCurrentUser()
  }

  async function refreshMe(): Promise<void> {
    try {
      const me = await api.get<{ user?: User; api_access_enabled?: boolean; must_change_password?: boolean }>(
        '/auth/me',
      )
      if (me.user) user.value = { ...user.value, ...me.user }
      if (typeof me.api_access_enabled === 'boolean') apiAccessEnabled.value = me.api_access_enabled
      if (typeof me.must_change_password === 'boolean') mustChangePassword.value = me.must_change_password
      persistCurrentUser()
    } catch {
      /* ignore */
    }
  }

  return {
    user,
    initialized,
    mustChangePassword,
    apiAccessEnabled,
    authenticated,
    isAdmin,
    bootstrap,
    login,
    logout,
    changePassword,
    refreshMe,
    clear,
  }
})
