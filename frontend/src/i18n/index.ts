import { createI18n, useI18n } from 'vue-i18n'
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

export function createAppI18n(initial: Locale = DEFAULT_LOCALE) {
  applyDocumentLocale(initial)
  return createI18n({
    legacy: false,
    locale: initial,
    fallbackLocale: DEFAULT_LOCALE,
    messages,
    missingWarn: false,
    fallbackWarn: false,
  })
}

export type AppI18n = ReturnType<typeof createAppI18n>

export const appI18n = createAppI18n(resolveInitialLocale(getStoredLocale()))

export function useTypedI18n() {
  return useI18n<{ message: MessageSchema }, Locale>()
}
