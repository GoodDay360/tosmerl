<script setup lang="ts">
import { computed } from 'vue'
import { mdiCheck, mdiChevronDown, mdiMonitor, mdiPalette } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { usePreferencesStore } from '@/stores/preferences'
import { ACCENT_KEYS, bestOn, FLAVOR_KEYS, getFlavor, type AccentKey, type FlavorKey, type ThemeMode } from '@/theme'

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

const { t } = useTypedI18n()
const prefs = usePreferencesStore()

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

const currentColors = computed(() => getFlavor(prefs.resolvedFlavor)?.colors ?? {})

const currentLabel = computed(() => (prefs.theme === 'system' ? t('theme.system') : t(flavorLabels[prefs.theme])))

interface ModeOption {
  value: ThemeMode
  title: string
  subtitle: string
  swatchClass: string
  swatchStyle?: Record<string, string>
  icon?: string
}

const modeOptions = computed<ModeOption[]>(() => [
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
  const colors = currentColors.value
  const bg = colors[accent] ?? colors.mauve ?? 'currentColor'
  return { background: bg, color: bestOn(bg, colors) }
}
</script>

<template>
  <v-menu location="bottom end" :close-on-content-click="false" offset="8">
    <template #activator="{ props }">
      <v-btn
        v-bind="props"
        variant="tonal"
        size="small"
        rounded="lg"
        :prepend-icon="mdiPalette"
        :append-icon="mdiChevronDown"
        :aria-label="t('nav.theme')"
        :title="t('nav.theme')"
      >
        {{ currentLabel }}
      </v-btn>
    </template>
    <v-card class="fx-theme-menu fx-glass-strong pa-3" elevation="0" width="316">
      <div class="fx-theme-section-label mb-2">{{ t('theme.flavor') }}</div>
      <div class="d-flex flex-column ga-1">
        <button
          v-for="opt in modeOptions"
          :key="opt.value"
          type="button"
          class="fx-theme-option"
          :class="{ 'is-active': prefs.theme === opt.value }"
          :aria-pressed="prefs.theme === opt.value"
          v-ripple
          @click="prefs.setTheme(opt.value)"
        >
          <span class="fx-theme-swatch" :class="opt.swatchClass" :style="opt.swatchStyle">
            <v-icon v-if="opt.icon" :icon="opt.icon" size="16" />
          </span>
          <span class="fx-theme-option-text">
            <span class="fx-theme-option-title">{{ opt.title }}</span>
            <span class="fx-theme-option-sub">{{ opt.subtitle }}</span>
          </span>
          <v-icon v-if="prefs.theme === opt.value" :icon="mdiCheck" size="18" class="fx-theme-check" />
        </button>
      </div>

      <div class="fx-theme-section-label mt-4 mb-3">{{ t('theme.accent') }}</div>
      <div class="fx-accent-grid">
        <button
          v-for="accent in ACCENT_KEYS"
          :key="accent"
          type="button"
          class="fx-accent-swatch"
          :class="{ 'is-active': prefs.accent === accent }"
          :style="accentSwatchStyle(accent)"
          :aria-label="t(accentLabels[accent])"
          :title="t(accentLabels[accent])"
          :aria-pressed="prefs.accent === accent"
          v-ripple
          @click="prefs.setAccent(accent)"
        >
          <v-icon v-if="prefs.accent === accent" :icon="mdiCheck" size="18" />
        </button>
      </div>
    </v-card>
  </v-menu>
</template>

<style scoped>
.fx-theme-menu {
  width: min(316px, calc(100vw - 24px)) !important;
  max-height: calc(100dvh - 24px);
  overflow-y: auto;
  border-radius: 16px;
}
.fx-theme-section-label {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: rgb(var(--v-theme-subtext0));
}
.fx-theme-option,
.fx-accent-swatch {
  appearance: none;
  border: 0;
  background: transparent;
  font: inherit;
  cursor: pointer;
}
.fx-theme-option {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  padding: 8px 10px;
  border-radius: 10px;
  text-align: left;
  color: rgb(var(--v-theme-text));
  transition: background-color 0.15s ease;
}
.fx-theme-option:focus-visible,
.fx-accent-swatch:focus-visible {
  outline: 2px solid rgba(var(--v-theme-primary), 0.7);
  outline-offset: 2px;
}
.fx-theme-option:hover {
  background: rgba(var(--v-theme-text), 0.06);
}
.fx-theme-option.is-active {
  background: rgba(var(--v-theme-primary), 0.18);
}
.fx-theme-swatch {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 24px;
  overflow: hidden;
  border: 1px solid rgba(var(--v-theme-overlay0), 0.55);
  border-radius: 6px;
}
.fx-theme-swatch.is-icon {
  background: transparent;
  color: rgb(var(--v-theme-subtext1));
}
.fx-theme-option-text {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-width: 0;
  line-height: 1.25;
}
.fx-theme-option-title {
  font-size: 14px;
  font-weight: 500;
}
.fx-theme-option-sub {
  font-size: 12px;
  color: rgb(var(--v-theme-subtext0));
}
.fx-theme-check {
  flex: 0 0 auto;
  color: rgb(var(--v-theme-primary));
}
.fx-accent-grid {
  display: grid;
  grid-template-columns: repeat(6, 1fr);
  gap: 10px 8px;
  justify-items: center;
}
.fx-accent-swatch {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 999px;
  transition: transform 0.15s ease;
}
.fx-accent-swatch:hover {
  transform: scale(1.08);
}
.fx-accent-swatch.is-active {
  outline: 2px solid rgba(var(--v-theme-overlay2), 0.9);
  outline-offset: 2px;
}
</style>
