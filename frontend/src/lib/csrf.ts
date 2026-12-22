let csrfToken: string | null = null

export function getCsrfToken(): string | null {
  return csrfToken
}

export function setCsrfToken(token: string | null | undefined): void {
  csrfToken = token ?? null
}

export function clearCsrfToken(): void {
  csrfToken = null
}
