import { For, Show, createMemo } from 'solid-js'
import { mdiCheck, mdiChevronDown, mdiMonitor, mdiPalette } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { usePreferencesStore } from '@/stores/preferences'
import { ACCENT_KEYS, bestOn, FLAVOR_KEYS, getFlavor, type AccentKey, type FlavorKey, type ThemeMode } from '@/theme'
import { Icon, Menu, MenuContent, MenuTrigger } from '@/components/ui'
import './ThemeMenu.css'

type FlavorLabelKey = 'theme.latte' | 'theme.frappe' | 'theme.macchiato' | 'theme.mocha'
type AccentLabelKey =
  | 'theme.accentRosewater'
  | 'theme.accentFlamingo'
  | 'theme.accentPink'
  | 'theme.accentMauve'
  | 'theme.accentRed'
  | 'theme.accentPeach'
  | 'theme.accentYellow'
  | 'theme.accentGreen'
  | 'theme.accentTeal'
  | 'theme.accentSky'
  | 'theme.accentBlue'
  | 'theme.accentLavender'

const flavorLabels: Record<FlavorKey, FlavorLabelKey> = {
  latte: 'theme.latte',
  frappe: 'theme.frappe',
  macchiato: 'theme.macchiato',
  mocha: 'theme.mocha',
}

const accentLabels: Record<AccentKey, AccentLabelKey> = {
  rosewater: 'theme.accentRosewater',
  flamingo: 'theme.accentFlamingo',
  pink: 'theme.accentPink',
  mauve: 'theme.accentMauve',
  red: 'theme.accentRed',
  peach: 'theme.accentPeach',
  yellow: 'theme.accentYellow',
  green: 'theme.accentGreen',
  teal: 'theme.accentTeal',
  sky: 'theme.accentSky',
  blue: 'theme.accentBlue',
  lavender: 'theme.accentLavender',
}

interface ModeOption {
  value: ThemeMode
  title: string
  subtitle: string
  swatchClass: string
  swatchStyle?: Record<string, string>
  icon?: string
}

export default function ThemeMenu() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()

  const currentColors = () => getFlavor(prefs.resolvedFlavor)?.colors ?? {}
  const currentLabel = () => (prefs.theme === 'system' ? t('theme.system') : t(flavorLabels[prefs.theme as FlavorKey]))

  const modeOptions = createMemo<ModeOption[]>(() => [
    {
      value: 'system',
      title: t('theme.system'),
      subtitle: t('theme.systemSubtitle'),
      swatchClass: 'is-icon',
      icon: mdiMonitor,
    },
    ...FLAVOR_KEYS.map((key) => {
      const info = getFlavor(key)!
      const accentColor = info.colors[prefs.accent] ?? info.colors.mauve
      return {
        value: key,
        title: t(flavorLabels[key]),
        subtitle: info.dark ? t('theme.dark') : t('theme.light'),
        swatchClass: '',
        swatchStyle: {
          background: `linear-gradient(90deg, ${info.colors.base} 50%, ${accentColor} 50%)`,
        },
      }
    }),
  ])

  function accentSwatchStyle(accent: AccentKey): Record<string, string> {
    const colors = currentColors()
    const bg = colors[accent] ?? colors.mauve ?? 'currentColor'
    return { background: bg, color: bestOn(bg, colors) }
  }

  return (
    <Menu>
      <MenuTrigger
        variant="tonal"
        size="small"
        rounded="lg"
        prependIcon={mdiPalette}
        appendIcon={mdiChevronDown}
        aria-label={t('nav.theme')}
        title={t('nav.theme')}
      >
        {currentLabel()}
      </MenuTrigger>
      <MenuContent class="fx-theme-menu fx-glass-strong pa-3">
        <div class="fx-theme-section-label mb-2">{t('theme.flavor')}</div>
        <div class="d-flex flex-column ga-1">
          <For each={modeOptions()}>
            {(opt) => (
              <button
                type="button"
                class={`fx-theme-option fx-ripple${prefs.theme === opt.value ? ' is-active' : ''}`}
                aria-pressed={prefs.theme === opt.value}
                onClick={() => prefs.setTheme(opt.value)}
              >
                <span class={`fx-theme-swatch ${opt.swatchClass}`} style={opt.swatchStyle}>
                  <Show when={opt.icon}>
                    <Icon icon={opt.icon!} size={16} />
                  </Show>
                </span>
                <span class="fx-theme-option-text">
                  <span class="fx-theme-option-title">{opt.title}</span>
                  <span class="fx-theme-option-sub">{opt.subtitle}</span>
                </span>
                <Show when={prefs.theme === opt.value}>
                  <Icon icon={mdiCheck} size={18} class="fx-theme-check" />
                </Show>
              </button>
            )}
          </For>
        </div>

        <div class="fx-theme-section-label mt-4 mb-3">{t('theme.accent')}</div>
        <div class="fx-accent-grid">
          <For each={ACCENT_KEYS}>
            {(accent) => (
              <button
                type="button"
                class={`fx-accent-swatch fx-ripple${prefs.accent === accent ? ' is-active' : ''}`}
                style={accentSwatchStyle(accent)}
                aria-label={t(accentLabels[accent])}
                title={t(accentLabels[accent])}
                aria-pressed={prefs.accent === accent}
                onClick={() => prefs.setAccent(accent)}
              >
                <Show when={prefs.accent === accent}>
                  <Icon icon={mdiCheck} size={18} />
                </Show>
              </button>
            )}
          </For>
        </div>
      </MenuContent>
    </Menu>
  )
}
