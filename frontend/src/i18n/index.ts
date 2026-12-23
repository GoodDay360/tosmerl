import { createSignal } from 'solid-js'
import en from './locales/en.json'
import km from './locales/km.json'

export type Locale = 'en' | 'km'
export const LOCALES: readonly Locale[] = ['en', 'km']
export const DEFAULT_LOCALE: Locale = 'en'
export type MessageSchema = typeof en
export type Messages = MessageSchema

type Paths<T> =
  T extends Record<string, unknown>
    ? { [K in keyof T & string]: T[K] extends Record<string, unknown> ? `${K}.${Paths<T[K]>}` : K }[keyof T & string]
    : never
export type MessageKey = Paths<MessageSchema>

export const messages: Record<Locale, MessageSchema> = { en, km }

export function isLocale(value: unknown): value is Locale {
  return value === 'en' || value === 'km'
}

export function getStoredLocale(storage: Pick<Storage, 'getItem'> = localStorage): Locale | null {
  try {
    const v = storage.getItem('tosmerl.locale')
    return isLocale(v) ? v : null
  } catch {
    return null
  }
}

export function persistLocale(locale: Locale, storage: Pick<Storage, 'setItem'> = localStorage): void {
  try {
    storage.setItem('tosmerl.locale', locale)
  } catch {
    /* storage unavailable */
  }
  applyDocumentLocale(locale)
}

export function resolveInitialLocale(
  stored: Locale | null,
  browserLanguages: readonly string[] = typeof navigator !== 'undefined'
    ? (navigator.languages ?? [navigator.language])
    : [],
): Locale {
  if (stored) return stored
  const match = browserLanguages.find((lang) => /^km\b/i.test(lang))
  return match ? 'km' : DEFAULT_LOCALE
}

export function applyDocumentLocale(locale: Locale): void {
  if (typeof document !== 'undefined') document.documentElement.setAttribute('lang', locale)
}

const [locale, setLocaleSignal] = createSignal<Locale>(resolveInitialLocale(getStoredLocale()))
export { locale }

export function setLocale(value: Locale): void {
  if (!isLocale(value)) return
  setLocaleSignal(value)
  applyDocumentLocale(value)
}

function lookup(dict: Record<string, unknown>, key: string): string | undefined {
  let current: unknown = dict
  for (const part of key.split('.')) {
    if (!current || typeof current !== 'object') return undefined
    current = (current as Record<string, unknown>)[part]
  }
  return typeof current === 'string' ? current : undefined
}

export function t(key: MessageKey | string, params?: Record<string, unknown>): string {
  const active = locale()
  const template =
    lookup(messages[active] as Record<string, unknown>, key) ??
    lookup(messages[DEFAULT_LOCALE] as Record<string, unknown>, key) ??
    key
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (match, name: string) =>
    Object.prototype.hasOwnProperty.call(params, name) ? String(params[name]) : match,
  )
}

export function useTypedI18n() {
  return { t, locale }
}

export const appI18n = {
  t,
  locale,
  setLocale,
}
