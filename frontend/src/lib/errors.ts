import { ApiError } from './http'
import en from '@/i18n/locales/en.json'
import type { MessageKey } from '@/i18n'

type TranslateFn = (key: MessageKey, params?: Record<string, unknown>) => string

const errorKeys = new Set(Object.keys(en.errors))

export function errorCodeOf(err: unknown): string {
  if (err instanceof ApiError) return err.code
  if (err && typeof err === 'object' && 'code' in err && typeof (err as { code?: unknown }).code === 'string') {
    return (err as { code: string }).code
  }
  return 'UNKNOWN_ERROR'
}

export function translateError(t: TranslateFn, err: unknown): string {
  const code = errorCodeOf(err)
  if (errorKeys.has(code)) return t(`errors.${code}` as MessageKey)
  return t('errors.UNKNOWN_ERROR')
}
