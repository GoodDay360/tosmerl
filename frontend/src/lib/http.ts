import { getPreauthToken, getSessionToken, setPreauthToken } from './authTokens'
import { getCsrfToken, setCsrfToken } from './csrf'

export class ApiError extends Error {
  code: string
  status: number
  details: unknown

  constructor(code: string, status: number, message?: string, details?: unknown) {
    super(message ?? code)
    this.name = 'ApiError'
    this.code = code
    this.status = status
    this.details = details
  }
}

export function apiBase(): string {
  const base = import.meta.env.VITE_API_BASE_URL || '/api'
  return base.replace(/\/+$/, '')
}

type Query = Record<string, string | number | boolean | null | undefined>

interface RequestOptions {
  method?: string
  query?: Query
  body?: unknown
  signal?: AbortSignal
  keepalive?: boolean
  skipCsrfRetry?: boolean
  headers?: Record<string, string>
  rawBody?: BodyInit
}

function isUnsafe(method: string): boolean {
  return !['GET', 'HEAD', 'OPTIONS'].includes(method.toUpperCase())
}

export function buildUrl(path: string, query?: Query): string {
  const base = apiBase()
  const joined = path.startsWith('/') ? `${base}${path}` : `${base}/${path}`
  if (!query) return joined
  const params = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null || value === '') continue
    params.set(key, String(value))
  }
  const qs = params.toString()
  return qs ? `${joined}?${qs}` : joined
}

async function parseError(response: Response): Promise<ApiError> {
  let code = 'UNKNOWN_ERROR'
  let message = response.statusText
  let details: unknown = undefined
  try {
    const data = (await response.json()) as { error?: { code?: string; message?: string; details?: unknown } }
    if (data?.error?.code) {
      code = data.error.code
      message = data.error.message ?? code
      details = data.error.details
    }
  } catch {
    if (response.status === 0) code = 'NETWORK_ERROR'
  }
  return new ApiError(code, response.status, message, details)
}

export async function refreshCsrf(flow?: 'login'): Promise<string> {
  const response = await fetch(buildUrl('/auth/csrf', flow ? { flow } : undefined), {
    method: 'GET',
    credentials: 'include',
    headers: { Accept: 'application/json' },
  })
  if (!response.ok) throw await parseError(response)
  const data = (await response.json().catch(() => null)) as { csrf_token?: string; preauth_token?: string } | null
  if (!data?.csrf_token) {
    throw new ApiError('INVALID_RESPONSE', response.status, 'Invalid JSON response')
  }
  setCsrfToken(data.csrf_token)
  if (data.preauth_token !== undefined) setPreauthToken(data.preauth_token)
  return data.csrf_token
}

export async function apiFetch<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const method = (options.method ?? 'GET').toUpperCase()
  const headers: Record<string, string> = {
    Accept: 'application/json',
    ...(options.headers ?? {}),
  }
  let body: BodyInit | undefined = options.rawBody
  if (options.body !== undefined) {
    headers['Content-Type'] = 'application/json'
    body = JSON.stringify(options.body)
  }
  const sessionToken = getSessionToken()
  if (sessionToken) headers['X-Session-Token'] = sessionToken
  if (method === 'POST' && path === '/auth/login') {
    const preauthToken = getPreauthToken()
    if (preauthToken) headers['X-Preauth-Token'] = preauthToken
  }
  if (isUnsafe(method)) {
    const token = getCsrfToken()
    if (token) headers['X-CSRF-Token'] = token
  }
  const url = buildUrl(path, options.query)

  let response: Response
  try {
    response = await fetch(url, {
      method,
      credentials: 'include',
      headers,
      body,
      signal: options.signal,
      keepalive: options.keepalive,
    })
  } catch (err) {
    if ((err as Error)?.name === 'AbortError') throw err
    throw new ApiError('NETWORK_ERROR', 0, (err as Error)?.message)
  }

  if (response.status === 403 && !options.skipCsrfRetry && isUnsafe(method)) {
    const cloned = response.clone()
    const err = await parseError(cloned)
    if (err.code === 'CSRF_INVALID') {
      try {
        await refreshCsrf(path === '/auth/login' ? 'login' : undefined)
        return apiFetch<T>(path, { ...options, skipCsrfRetry: true })
      } catch {
        throw err
      }
    }
    throw err
  }

  if (!response.ok) {
    const err = await parseError(response)
    if (response.status === 401 && err.code === 'AUTH_REQUIRED' && typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('tosmerl:unauthorized'))
    }
    throw err
  }

  if (response.status === 204) return undefined as T
  const text = await response.text()
  if (!text) return undefined as T
  try {
    return JSON.parse(text) as T
  } catch {
    throw new ApiError('INVALID_RESPONSE', response.status, 'Invalid JSON response')
  }
}

export const api = {
  get<T>(path: string, query?: Query, signal?: AbortSignal) {
    return apiFetch<T>(path, { method: 'GET', query, signal })
  },
  post<T>(path: string, body?: unknown, query?: Query) {
    return apiFetch<T>(path, { method: 'POST', body, query })
  },
  put<T>(path: string, body?: unknown, query?: Query) {
    return apiFetch<T>(path, { method: 'PUT', body, query })
  },
  patch<T>(path: string, body?: unknown, query?: Query) {
    return apiFetch<T>(path, { method: 'PATCH', body, query })
  },
  delete<T>(path: string, query?: Query) {
    return apiFetch<T>(path, { method: 'DELETE', query })
  },
}
