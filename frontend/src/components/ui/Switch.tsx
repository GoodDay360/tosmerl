import { Show, splitProps } from 'solid-js'
import {
  Root as SwitchRoot,
  Control as SwitchControl,
  Thumb as SwitchThumb,
  Label as SwitchLabel,
  Input as SwitchInput,
} from '@kobalte/core/switch'

export interface SwitchProps {
  checked?: boolean
  onChange?: (checked: boolean) => void
  onCheckedChange?: (checked: boolean) => void
  label?: string
  disabled?: boolean
  loading?: boolean
  color?: string
  ariaLabel?: string
  hideDetails?: boolean
  density?: string
  inset?: boolean
  class?: string
}

export function Switch(props: SwitchProps) {
  const [local, rest] = splitProps(props, [
    'checked',
    'onChange',
    'onCheckedChange',
    'label',
    'disabled',
    'loading',
    'color',
    'ariaLabel',
    'hideDetails',
    'density',
    'inset',
    'class',
  ])
  return (
    <SwitchRoot
      checked={Boolean(local.checked)}
      onChange={(checked) => {
        if (local.onCheckedChange) local.onCheckedChange(checked)
        else local.onChange?.(checked)
      }}
      disabled={Boolean(local.disabled || local.loading)}
      aria-label={local.ariaLabel ?? local.label}
      class={`fx-switch${local.class ? ` ${local.class}` : ''}`}
      data-color={local.color}
      {...(rest as Record<string, unknown>)}
    >
      <SwitchInput />
      <SwitchControl class="fx-switch-track">
        <SwitchThumb class="fx-switch-thumb" />
      </SwitchControl>
      <Show when={local.label}>
        <SwitchLabel class="fx-switch-label">{local.loading ? `${local.label}…` : local.label}</SwitchLabel>
      </Show>
    </SwitchRoot>
  )
}
