import { Show, splitProps } from 'solid-js'
import {
  Root as CheckboxRoot,
  Control as CheckboxControl,
  Indicator as CheckboxIndicator,
  Input as CheckboxInput,
  Label as CheckboxLabel,
} from '@kobalte/core/checkbox'
import { mdiCheck } from '@mdi/js'
import { Icon } from './Icon'

export interface CheckboxProps {
  checked?: boolean
  onChange?: (checked: boolean) => void
  onCheckedChange?: (checked: boolean) => void
  value?: string
  label?: string
  disabled?: boolean
  color?: string
  hideDetails?: boolean
  density?: string
  class?: string
}

export function Checkbox(props: CheckboxProps) {
  const [local, rest] = splitProps(props, [
    'checked',
    'onChange',
    'onCheckedChange',
    'value',
    'label',
    'disabled',
    'color',
    'hideDetails',
    'density',
    'class',
  ])
  return (
    <CheckboxRoot
      checked={Boolean(local.checked)}
      onChange={(checked) => {
        if (local.onCheckedChange) local.onCheckedChange(checked)
        else local.onChange?.(checked)
      }}
      value={local.value}
      disabled={local.disabled}
      class={`fx-checkbox${local.class ? ` ${local.class}` : ''}`}
      {...(rest as Record<string, unknown>)}
    >
      <CheckboxInput />
      <CheckboxControl class="fx-checkbox-control">
        <CheckboxIndicator class="fx-checkbox-indicator">
          <Icon icon={mdiCheck} size={14} />
        </CheckboxIndicator>
      </CheckboxControl>
      <Show when={local.label}>
        <CheckboxLabel class="fx-checkbox-label">{local.label}</CheckboxLabel>
      </Show>
    </CheckboxRoot>
  )
}
