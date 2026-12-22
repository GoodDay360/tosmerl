import { describe, expect, it } from 'vitest'
import en from '@/i18n/locales/en.json'
import km from '@/i18n/locales/km.json'
import { en as vuetifyEn, km as vuetifyKm } from 'vuetify/locale'
import { errorCodeOf, translateError } from '@/lib/errors'
import { ApiError } from '@/lib/http'
import { resolveInitialLocale } from '@/i18n'

type Dict = Record<string, unknown>

function flatten(obj: Dict, prefix = ''): Record<string, string> {
  const out: Record<string, string> = {}
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k
    if (v && typeof v === 'object' && !Array.isArray(v)) Object.assign(out, flatten(v as Dict, key))
    else out[key] = String(v)
  }
  return out
}

function placeholders(value: string): string[] {
  return [...value.matchAll(/\{([a-zA-Z0-9_]+)\}/g)].map((m) => m[1]).sort()
}

describe('i18n message files', () => {
  const flatEn = flatten(en as Dict)
  const flatKm = flatten(km as Dict)

  it('has identical key sets in en and km', () => {
    expect(Object.keys(flatKm).sort()).toEqual(Object.keys(flatEn).sort())
  })

  it('has no empty values', () => {
    for (const [k, v] of Object.entries({ ...flatEn, ...flatKm })) expect(v.trim(), k).not.toBe('')
  })

  it('has matching interpolation placeholders', () => {
    for (const key of Object.keys(flatEn)) {
      expect(placeholders(flatKm[key]), key).toEqual(placeholders(flatEn[key]))
    }
  })

  it('maps every backend error code to en and km', () => {
    const codes = [
      'AUTH_REQUIRED',
      'AUTH_INVALID_LOGIN',
      'ACCOUNT_DISABLED',
      'CSRF_INVALID',
      'ORIGIN_NOT_ALLOWED',
      'PASSWORD_CHANGE_REQUIRED',
      'PASSWORD_POLICY_FAILED',
      'CURRENT_PASSWORD_INCORRECT',
      'ROLE_REQUIRED',
      'RATE_LIMITED',
      'VALIDATION_ERROR',
      'INVALID_REQUEST',
      'INVALID_QUERY',
      'NOT_FOUND',
      'USER_NOT_FOUND',
      'USERNAME_CONFLICT',
      'LAST_ADMIN_PROTECTED',
      'TOKEN_NOT_FOUND',
      'TOKEN_LIMIT_REACHED',
      'API_ACCESS_DISABLED',
      'PUBLIC_API_DISABLED',
      'FAVORITE_NOT_FOUND',
      'CATEGORY_NOT_FOUND',
      'CATEGORY_NAME_CONFLICT',
      'CATEGORY_LIMIT_REACHED',
      'CATEGORY_DEFAULT_IMMUTABLE',
      'CATEGORY_ORDER_INVALID',
      'PROGRESS_NOT_FOUND',
      'TITLE_TYPE_CONFLICT',
      'TITLE_NOT_FOUND',
      'SEASON_NOT_FOUND',
      'PROVIDER_NOT_FOUND',
      'PROVIDER_DISABLED',
      'PROVIDER_MAPPING_UNSUPPORTED',
      'PROVIDER_UNAVAILABLE',
      'SIMKL_UNAVAILABLE',
      'SIMKL_RATE_LIMITED',
      'SIMKL_AUTH_ERROR',
      'MAPPING_NOT_FOUND',
      'INTERNAL_ERROR',
      'TOKEN_MISSING',
      'TOKEN_INVALID',
      'TOKEN_REVOKED',
      'TOKEN_EXPIRED',
      'USER_DISABLED',
      'INSUFFICIENT_SCOPE',
      'TITLE_REF_INVALID',
      'CLIENT_TIMESTAMP_FUTURE',
      'INVALID_CURSOR',
      'INVALID_IDEMPOTENCY_KEY',
      'IDEMPOTENCY_IN_PROGRESS',
      'IDEMPOTENCY_CONFLICT',
      'UNSUPPORTED_MEDIA_TYPE',
      'PAYLOAD_TOO_LARGE',
      'METHOD_NOT_ALLOWED',
    ]
    for (const code of codes) {
      expect((en.errors as Record<string, string>)[code], `en ${code}`).toBeTruthy()
      expect((km.errors as Record<string, string>)[code], `km ${code}`).toBeTruthy()
    }
  })

  it('translates ApiError codes and falls back for unknown codes', () => {
    const t = ((key: string) => flatEn[key] ?? key) as unknown as (key: never) => string
    expect(errorCodeOf(new ApiError('AUTH_INVALID_LOGIN', 401))).toBe('AUTH_INVALID_LOGIN')
    expect(translateError(t as never, new ApiError('AUTH_INVALID_LOGIN', 401))).toBe(
      flatEn['errors.AUTH_INVALID_LOGIN'],
    )
    expect(translateError(t as never, new ApiError('TOTALLY_UNKNOWN', 500))).toBe(flatEn['errors.UNKNOWN_ERROR'])
  })

  it('uses the backend 8-128 password policy in both languages', () => {
    expect((en.auth as Record<string, string>).passwordHint).toContain('8')
    expect((en.auth as Record<string, string>).passwordHint).toContain('128')
    expect((km.auth as Record<string, string>).passwordHint).toContain('8')
    expect((km.auth as Record<string, string>).passwordHint).toContain('128')
  })

  it('Vuetify km locale covers en keys', () => {
    const e = flatten(vuetifyEn as Dict)
    const k = flatten(vuetifyKm as Dict)
    expect(Object.keys(k).sort()).toEqual(Object.keys(e).sort())
  })

  it('resolves locale order: stored, browser km, fallback en', () => {
    expect(resolveInitialLocale('km', ['en-US'])).toBe('km')
    expect(resolveInitialLocale(null, ['km-KH', 'en-US'])).toBe('km')
    expect(resolveInitialLocale(null, ['fr-FR', 'en-US'])).toBe('en')
  })
})

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const srcRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')

function walk(dir: string): string[] {
  const out: string[] = []
  for (const entry of fs.readdirSync(dir)) {
    const full = path.join(dir, entry)
    const stat = fs.statSync(full)
    if (stat.isDirectory()) out.push(...walk(full))
    else if (/\.(vue|ts)$/.test(entry) && !entry.endsWith('.test.ts') && !entry.endsWith('.d.ts')) out.push(full)
  }
  return out
}

function lookup(obj: Dict, key: string): unknown {
  return key
    .split('.')
    .reduce<unknown>((acc, part) => (acc && typeof acc === 'object' ? (acc as Dict)[part] : undefined), obj)
}

describe('translation key usage in source', () => {
  it('every literal t() key exists as a non-empty string in both languages', () => {
    const files = walk(srcRoot)
    const missing: string[] = []
    const nonString: string[] = []
    for (const file of files) {
      const source = fs.readFileSync(file, 'utf8')
      for (const match of source.matchAll(/\bt\(\s*['"]([A-Za-z0-9_.]+)['"]/g)) {
        const key = match[1]
        for (const [lang, dict] of [
          ['en', en],
          ['km', km],
        ] as const) {
          const value = lookup(dict as Dict, key)
          if (typeof value !== 'string') {
            if (value === undefined) missing.push(`${lang}:${key} (${path.relative(srcRoot, file)})`)
            else nonString.push(`${lang}:${key} (${path.relative(srcRoot, file)})`)
          } else if (!value.trim()) {
            nonString.push(`${lang}:${key} empty (${path.relative(srcRoot, file)})`)
          }
        }
      }
    }
    expect(missing).toEqual([])
    expect(nonString).toEqual([])
  })

  it('contains no hardcoded hex color literals in components/features/styles', () => {
    const dirs = ['components', 'features', 'styles', 'lib', 'providers', 'plugins', 'stores', 'router']
    const offenders: string[] = []
    for (const dir of dirs) {
      for (const file of walk(path.join(srcRoot, dir))) {
        const source = fs.readFileSync(file, 'utf8')
        if (/#[0-9a-fA-F]{3,8}\b/.test(source)) offenders.push(path.relative(srcRoot, file))
      }
    }
    const appSource = fs.readFileSync(path.join(srcRoot, 'App.vue'), 'utf8')
    if (/#[0-9a-fA-F]{3,8}\b/.test(appSource)) offenders.push('App.vue')
    expect(offenders).toEqual([])
  })
})
