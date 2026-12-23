import palette from './catppuccin.json'

export type FlavorKey = keyof typeof palette
export const FLAVOR_KEYS = ['latte', 'frappe', 'macchiato', 'mocha'] as const
export type ThemeMode = FlavorKey | 'system'
export const THEME_MODES = ['system', ...FLAVOR_KEYS] as const
export const DEFAULT_FLAVOR: FlavorKey = 'mocha'

export const ACCENT_KEYS = [
  'rosewater',
  'flamingo',
  'pink',
  'mauve',
  'red',
  'peach',
  'yellow',
  'green',
  'teal',
  'sky',
  'blue',
  'lavender',
] as const
export type AccentKey = (typeof ACCENT_KEYS)[number]
export const DEFAULT_ACCENT: AccentKey = 'mauve'

export function isFlavorKey(value: unknown): value is FlavorKey {
  return (FLAVOR_KEYS as readonly unknown[]).includes(value)
}

export function isThemeMode(value: unknown): value is ThemeMode {
  return value === 'system' || isFlavorKey(value)
}

export function isAccentKey(value: unknown): value is AccentKey {
  return (ACCENT_KEYS as readonly unknown[]).includes(value)
}

export function resolveFlavor(mode: ThemeMode, prefersDark = false): FlavorKey {
  if (mode === 'system') return prefersDark ? 'mocha' : 'latte'
  return mode
}

export function prefersDarkScheme(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return true
  return window.matchMedia('(prefers-color-scheme: dark)').matches
}

export function resolveInitialFlavor(): FlavorKey {
  return resolveFlavor(getStoredFlavor(), prefersDarkScheme())
}

export interface FlavorInfo {
  key: FlavorKey
  name: string
  dark: boolean
  colors: Record<string, string>
}

export function getFlavor(key: string | null | undefined): FlavorInfo | null {
  if (!key || !(FLAVOR_KEYS as readonly string[]).includes(key)) return null
  const flavor = palette[key as FlavorKey]
  return { key: key as FlavorKey, name: flavor.name, dark: flavor.dark, colors: flavor.colors }
}

function toRgb(hex: string): [number, number, number] {
  const h = hex.replace('#', '')
  const n = parseInt(
    h.length === 3
      ? h
          .split('')
          .map((c) => c + c)
          .join('')
      : h,
    16,
  )
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255]
}

function luminance(hex: string): number {
  const [r, g, b] = toRgb(hex).map((v) => {
    const s = v / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

export function contrastRatio(a: string, b: string): number {
  const la = luminance(a)
  const lb = luminance(b)
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
}

export function bestOn(background: string, colors: Record<string, string>): string {
  const candidates = [colors.base, colors.crust, colors.text, colors.mantle, palette.mocha.colors.crust]
  return candidates.reduce(
    (best, c) => (contrastRatio(background, c) > contrastRatio(background, best) ? c : best),
    candidates[0],
  )
}

export interface ThemeDefinition {
  dark: boolean
  colors: Record<string, string>
}

export function buildTheme(key: FlavorKey, accent: AccentKey = DEFAULT_ACCENT): ThemeDefinition {
  const flavor = palette[key]
  const c = flavor.colors
  const primary = c[accent] ?? c.mauve
  const semantic: Record<string, string> = {
    primary,
    secondary: c.blue,
    accent: primary === c.peach ? c.mauve : c.peach,
    error: c.red,
    info: c.sky,
    success: c.green,
    warning: c.yellow,
    background: c.base,
    surface: c.mantle,
    'surface-variant': c.surface0,
    'on-background': c.text,
    'on-surface': c.text,
    'on-surface-variant': c.subtext1,
  }
  const onColors: Record<string, string> = {}
  for (const role of ['primary', 'secondary', 'accent', 'error', 'info', 'success', 'warning']) {
    onColors[`on-${role}`] = bestOn(semantic[role], c)
  }
  return {
    dark: flavor.dark,
    colors: {
      ...c,
      ...semantic,
      ...onColors,
    },
  }
}

export function buildThemes(accent: AccentKey = DEFAULT_ACCENT): Record<string, ThemeDefinition> {
  return {
    latte: buildTheme('latte', accent),
    frappe: buildTheme('frappe', accent),
    macchiato: buildTheme('macchiato', accent),
    mocha: buildTheme('mocha', accent),
  }
}

export function getStoredFlavor(storage: Pick<Storage, 'getItem'> = localStorage): ThemeMode {
  try {
    const v = storage.getItem('tosmerl.theme')
    return isThemeMode(v) ? v : DEFAULT_FLAVOR
  } catch {
    return DEFAULT_FLAVOR
  }
}

export function persistFlavor(flavor: ThemeMode, storage: Pick<Storage, 'setItem'> = localStorage): void {
  try {
    storage.setItem('tosmerl.theme', flavor)
  } catch {
    /* storage can be unavailable */
  }
  applyFlavorToDocument(resolveFlavor(flavor, prefersDarkScheme()))
}

export function getStoredAccent(storage: Pick<Storage, 'getItem'> = localStorage): AccentKey {
  try {
    const v = storage.getItem('tosmerl.accent')
    return isAccentKey(v) ? v : DEFAULT_ACCENT
  } catch {
    return DEFAULT_ACCENT
  }
}

export function persistAccent(accent: AccentKey, storage: Pick<Storage, 'setItem'> = localStorage): void {
  try {
    storage.setItem('tosmerl.accent', accent)
  } catch {
    /* storage can be unavailable */
  }
}

export function applyFlavorToDocument(flavor: FlavorKey, accent?: AccentKey): void {
  if (typeof document === 'undefined') return
  document.documentElement.setAttribute('data-flavor', flavor)
  if (accent) document.documentElement.setAttribute('data-accent', accent)
  const icon = document.getElementById('app-favicon')
  if (icon) icon.setAttribute('href', `/favicon-${flavor}.svg?v=2`)
  const base = getFlavor(flavor)?.colors.base
  const themeColor = document.getElementById('app-theme-color')
  if (base && themeColor) themeColor.setAttribute('content', base)
}
