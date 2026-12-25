const SESSION_TOKEN_KEY = 'tosmerl.auth.sessionToken'

let sessionToken: string | null = null
let preauthToken: string | null = null

function normalize(token: string | null | undefined): string | null {
  const value = token?.trim()
  return value ? value : null
}

/**
 * Session token fallback used when the deployment is cross-site and the
 * browser blocks third-party cookies (for example Safari on iOS).
 */
export function getSessionToken(): string | null {
  if (sessionToken) return sessionToken
  try {
    if (typeof localStorage !== 'undefined') {
      const stored = normalize(localStorage.getItem(SESSION_TOKEN_KEY))
      if (stored) sessionToken = stored
      return stored
    }
  } catch {
    /* storage can be unavailable */
  }
  return null
}

export function setSessionToken(token: string | null | undefined): void {
  sessionToken = normalize(token)
  try {
    if (typeof localStorage === 'undefined') return
    if (sessionToken) localStorage.setItem(SESSION_TOKEN_KEY, sessionToken)
    else localStorage.removeItem(SESSION_TOKEN_KEY)
  } catch {
    /* storage can be unavailable */
  }
}

export function getPreauthToken(): string | null {
  return preauthToken
}

export function setPreauthToken(token: string | null | undefined): void {
  preauthToken = normalize(token)
}

export function clearAuthTokens(): void {
  setSessionToken(null)
  preauthToken = null
}
