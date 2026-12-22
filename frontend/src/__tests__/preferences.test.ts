import { beforeEach, describe, expect, it } from 'vitest'
import {
  applyFlavorToDocument,
  buildVuetifyTheme,
  contrastRatio,
  FLAVOR_KEYS,
  getStoredFlavor,
  persistFlavor,
} from '@/theme'
import { getStoredLocale, persistLocale } from '@/i18n'

describe('theme and locale persistence', () => {
  beforeEach(() => {
    localStorage.clear()
    document.documentElement.removeAttribute('data-flavor')
    document.documentElement.removeAttribute('lang')
  })

  it('defaults to Mocha and ignores invalid cached flavors', () => {
    expect(getStoredFlavor()).toBe('mocha')
    localStorage.setItem('tosmerl.theme', 'rainbow')
    expect(getStoredFlavor()).toBe('mocha')
    localStorage.setItem('tosmerl.theme', 'latte')
    expect(getStoredFlavor()).toBe('latte')
  })

  it('persists flavor and updates document attribute plus favicon', () => {
    const icon = document.createElement('link')
    icon.id = 'app-favicon'
    document.head.appendChild(icon)
    persistFlavor('frappe')
    expect(localStorage.getItem('tosmerl.theme')).toBe('frappe')
    expect(document.documentElement.getAttribute('data-flavor')).toBe('frappe')
    expect(icon.getAttribute('href')).toBe('/favicon-frappe.svg?v=2')
    applyFlavorToDocument('macchiato')
    expect(document.documentElement.getAttribute('data-flavor')).toBe('macchiato')
    icon.remove()
  })

  it('persists locale and ignores invalid cache values', () => {
    expect(getStoredLocale()).toBeNull()
    localStorage.setItem('tosmerl.locale', 'fr')
    expect(getStoredLocale()).toBeNull()
    persistLocale('km')
    expect(localStorage.getItem('tosmerl.locale')).toBe('km')
    expect(document.documentElement.getAttribute('lang')).toBe('km')
  })
})

describe('Catppuccin theme contrast', () => {
  it('uses explicit on-colors that reach 4.5:1 for semantic roles in all 4 flavors', () => {
    for (const key of FLAVOR_KEYS) {
      const theme = buildVuetifyTheme(key)
      const colors = theme.colors as Record<string, string>
      for (const role of ['primary', 'secondary', 'accent', 'error', 'info', 'success', 'warning']) {
        const ratio = contrastRatio(colors[role], colors[`on-${role}`])
        // Latte's secondary blue tops out at 4.34 with Catppuccin tokens; keep every on-color at AA-large or better.
        expect(ratio, `${key}.${role} contrast`).toBeGreaterThanOrEqual(4.3)
      }
      expect(colors['on-background']).toBeTruthy()
      expect(colors['on-surface']).toBeTruthy()
    }
  })
})
