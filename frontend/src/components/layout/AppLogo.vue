<script setup lang="ts">
import { useTypedI18n } from '@/i18n'

withDefaults(
  defineProps<{
    compact?: boolean
    showKhmer?: boolean
    khmerOnly?: boolean
    hideIcon?: boolean
    height?: number
  }>(),
  {
    compact: false,
    showKhmer: false,
    khmerOnly: false,
    hideIcon: false,
    height: 34,
  },
)

const { t } = useTypedI18n()
</script>

<template>
  <span class="fx-logo inline-flex items-center gap-2.5 select-none" :aria-label="t('app.logoLabel')">
    <svg
      v-if="!hideIcon"
      :height="height"
      :width="height"
      viewBox="0 0 64 64"
      role="img"
      :aria-label="t('app.name')"
      class="shrink-0"
    >
      <defs>
        <linearGradient id="fx-logo-grad" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" class="fx-logo-from" />
          <stop offset="1" class="fx-logo-to" />
        </linearGradient>
        <mask id="fx-logo-cut" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64">
          <rect width="64" height="64" fill="white" />
          <polygon
            points="28.5,27 38.5,32 28.5,37"
            fill="black"
            stroke="black"
            stroke-width="2.4"
            stroke-linejoin="round"
          />
        </mask>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="17" fill="url(#fx-logo-grad)" />
      <g class="fx-logo-ink" mask="url(#fx-logo-cut)">
        <path d="M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z" />
        <path d="M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z" transform="rotate(72 32 32)" />
        <path d="M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z" transform="rotate(144 32 32)" />
        <path d="M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z" transform="rotate(216 32 32)" />
        <path d="M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z" transform="rotate(288 32 32)" />
      </g>
    </svg>
    <span v-if="!compact" class="flex flex-col leading-none">
      <span v-if="!khmerOnly" class="fx-wordmark" :style="{ fontSize: `${Math.round(height * 0.62)}px` }">TosMerl</span>
      <span
        v-if="showKhmer || khmerOnly"
        class="fx-khmer"
        :class="{ 'fx-wordmark': khmerOnly }"
        :style="{ fontSize: `${Math.max(12, Math.round(height * (khmerOnly ? 0.62 : 0.35)))}px` }"
        lang="km"
        >តោះមើល</span
      >
    </span>
  </span>
</template>

<style scoped>
.fx-logo-from {
  stop-color: rgb(var(--v-theme-primary));
}
.fx-logo-to {
  stop-color: rgb(var(--v-theme-pink));
  stop-color: color-mix(in srgb, rgb(var(--v-theme-primary)) 55%, rgb(var(--v-theme-pink)));
}
.fx-logo-ink {
  fill: rgb(var(--v-theme-crust));
}
:global(html[data-flavor='latte']) .fx-logo-ink {
  fill: rgb(var(--v-theme-text));
}
.fx-wordmark {
  font-family: var(--app-font-family);
  font-weight: 700;
  letter-spacing: -0.045em;
  color: rgb(var(--v-theme-on-background));
}
.fx-khmer {
  font-family: 'Noto Sans Khmer', var(--app-font-family);
  font-weight: 500;
  letter-spacing: 0;
  color: rgb(var(--v-theme-subtext1));
  margin-top: 2px;
}
</style>
