import { describe, expect, it } from 'vitest'
import { formatDate, parseDateValue } from '@/lib/intl'

describe('date parsing and formatting', () => {
  it('parses date-only strings as local calendar dates without shifting a day', () => {
    const date = parseDateValue('2026-03-01')
    expect(date.getFullYear()).toBe(2026)
    expect(date.getMonth()).toBe(2)
    expect(date.getDate()).toBe(1)
    expect(date.getHours()).toBe(0)
    expect(formatDate('2026-03-01', 'en')).toContain('2026')
  })

  it('returns empty for missing values and handles invalid input', () => {
    expect(formatDate(null, 'en')).toBe('')
    expect(formatDate('not-a-date', 'en')).toBe('')
  })
})
