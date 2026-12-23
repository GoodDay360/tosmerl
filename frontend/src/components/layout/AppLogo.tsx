import { Show } from 'solid-js'
import { useTypedI18n } from '@/i18n'
import './AppLogo.css'

export interface AppLogoProps {
  compact?: boolean
  showKhmer?: boolean
  khmerOnly?: boolean
  hideIcon?: boolean
  height?: number
}

export default function AppLogo(props: AppLogoProps) {
  const { t } = useTypedI18n()
  const height = () => props.height ?? 34
  return (
    <span class="fx-logo inline-flex items-center gap-2.5 select-none" aria-label={t('app.logoLabel')}>
      <Show when={!props.hideIcon}>
        <svg
          height={height()}
          width={height()}
          viewBox="0 0 64 64"
          role="img"
          aria-label={t('app.name')}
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
      </Show>
      <Show when={!props.compact}>
        <span class="flex flex-col leading-none">
          <Show when={!props.khmerOnly}>
            <span class="fx-wordmark" style={{ 'font-size': `${Math.round(height() * 0.62)}px` }}>
              TosMerl
            </span>
          </Show>
          <Show when={props.showKhmer || props.khmerOnly}>
            <span
              class={props.khmerOnly ? 'fx-khmer fx-wordmark' : 'fx-khmer'}
              style={{ 'font-size': `${Math.max(12, Math.round(height() * (props.khmerOnly ? 0.62 : 0.35)))}px` }}
              lang="km"
            >
              តោះមើល
            </span>
          </Show>
        </span>
      </Show>
    </span>
  )
}
