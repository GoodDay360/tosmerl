import { defineStore } from 'pinia'
import { ref, computed } from 'vue'
import { api, refreshCsrf } from '@/lib/http'
import { clearCsrfToken, setCsrfToken } from '@/lib/csrf'
import type { LoginResponse, SessionResponse, User } from '@/lib/types'

export const useAuthStore = defineStore('auth', () => {
  const user = ref<User | null>(null)
  const initialized = ref(false)
  const mustChangePassword = ref(false)
  const apiAccessEnabled = ref(false)

  const authenticated = computed(() => user.value !== null)
  const isAdmin = computed(() => user.value?.role === 'admin')

  function applySession(payload: { user?: User; csrf_token?: string; must_change_password?: boolean }): void {
    user.value = payload.user ?? null
    if (payload.csrf_token) setCsrfToken(payload.csrf_token)
    mustChangePassword.value = Boolean(payload.must_change_password ?? payload.user?.must_change_password)
    apiAccessEnabled.value = Boolean(payload.user?.api_access_enabled)
  }

  function clear(): void {
    user.value = null
    mustChangePassword.value = false
    apiAccessEnabled.value = false
    clearCsrfToken()
  }

  async function bootstrap(): Promise<void> {
    if (initialized.value) return
    try {
      const session = await api.get<SessionResponse>('/auth/session')
      if (session.authenticated && session.user) {
        applySession(session)
        try {
          const me = await api.get<{ user?: User; api_access_enabled?: boolean; must_change_password?: boolean }>(
            '/auth/me',
          )
          if (me.user) user.value = { ...user.value, ...me.user }
          if (typeof me.api_access_enabled === 'boolean') apiAccessEnabled.value = me.api_access_enabled
          if (typeof me.must_change_password === 'boolean') mustChangePassword.value = me.must_change_password
        } catch {
          /* session already gives the essentials */
        }
      } else {
        clear()
      }
    } catch {
      clear()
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
  }

  async function refreshMe(): Promise<void> {
    try {
      const me = await api.get<{ user?: User; api_access_enabled?: boolean }>('/auth/me')
      if (me.user) user.value = { ...user.value, ...me.user }
      if (typeof me.api_access_enabled === 'boolean') apiAccessEnabled.value = me.api_access_enabled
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
