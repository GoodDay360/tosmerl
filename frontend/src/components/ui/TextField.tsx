import { Show, splitProps, type JSX } from 'solid-js'
import { Root as TextFieldRoot, Input as TextFieldInput } from '@kobalte/core/text-field'
import { Icon } from './Icon'

export interface TextFieldProps {
  value?: string
  onValueChange?: (value: string) => void
  label?: string
  placeholder?: string
  type?: string
  disabled?: boolean
  readOnly?: boolean
  errorMessages?: string | string[]
  hint?: string
  persistentHint?: boolean
  hideDetails?: boolean | 'auto'
  density?: 'default' | 'comfortable' | 'compact'
  prependInnerIcon?: string
  appendInnerIcon?: string
  onAppendClick?: () => void
  autocomplete?: string
  autofocus?: boolean
  maxlength?: number
  min?: number | string
  name?: string
  ariaLabel?: string
  class?: string
  inputClass?: string
  id?: string
  ref?: HTMLInputElement | ((el: HTMLInputElement) => void)
  onKeyDown?: JSX.EventHandlerUnion<HTMLInputElement, KeyboardEvent>
  onKeyUp?: JSX.EventHandlerUnion<HTMLInputElement, KeyboardEvent>
  onBlur?: JSX.EventHandlerUnion<HTMLInputElement, FocusEvent>
  onFocus?: JSX.EventHandlerUnion<HTMLInputElement, FocusEvent>
  onClick?: JSX.EventHandlerUnion<HTMLInputElement, MouseEvent>
}

export function TextField(props: TextFieldProps) {
  const [local, rest] = splitProps(props, [
    'value',
    'onValueChange',
    'label',
    'placeholder',
    'type',
    'disabled',
    'readOnly',
    'errorMessages',
    'hint',
    'persistentHint',
    'hideDetails',
    'density',
    'prependInnerIcon',
    'appendInnerIcon',
    'onAppendClick',
    'autocomplete',
    'autofocus',
    'maxlength',
    'min',
    'name',
    'ariaLabel',
    'class',
    'inputClass',
    'id',
    'ref',
  ])
  const errors = () => {
    if (!local.errorMessages) return []
    return Array.isArray(local.errorMessages) ? local.errorMessages : [local.errorMessages]
  }
  const dense = () => local.density === 'compact'
  const filled = () => String(local.value ?? '').length > 0
  const showDetails = () =>
    local.hideDetails !== true && !(local.hideDetails === 'auto' && errors().length === 0 && !local.hint)
  return (
    <TextFieldRoot
      value={local.value ?? ''}
      onChange={(value) => local.onValueChange?.(value)}
      validationState={errors().length ? 'invalid' : undefined}
      disabled={local.disabled}
      readOnly={local.readOnly}
      name={local.name}
      id={local.id}
      class={[
        'fx-field',
        local.label ? 'fx-field--labeled' : '',
        local.prependInnerIcon ? 'fx-field--prepend' : '',
        dense() ? 'fx-field--dense' : '',
        filled() ? 'fx-field--filled' : '',
        errors().length ? 'fx-field--invalid' : '',
        local.class ?? '',
      ]
        .filter(Boolean)
        .join(' ')}
    >
      <div class="fx-field-control">
        <fieldset class="fx-field-outline" aria-hidden="true">
          <Show when={local.label}>
            <legend>
              <span>{local.label}</span>
            </legend>
          </Show>
        </fieldset>
        <Show when={local.label}>
          <span class="fx-field-label">{local.label}</span>
        </Show>
        <Show when={local.prependInnerIcon}>
          <span class="fx-field-affix fx-field-affix--prepend">
            <Icon icon={local.prependInnerIcon!} size={20} />
          </span>
        </Show>
        <TextFieldInput
          {...(rest as Record<string, unknown>)}
          ref={local.ref}
          class={`fx-field-input${local.inputClass ? ` ${local.inputClass}` : ''}`}
          type={local.type ?? 'text'}
          placeholder={local.placeholder}
          autocomplete={local.autocomplete}
          autofocus={local.autofocus}
          maxlength={local.maxlength}
          min={local.min}
          aria-label={local.ariaLabel ?? local.label}
        />
        <Show when={local.appendInnerIcon}>
          <span class="fx-field-affix fx-field-affix--append">
            <button
              type="button"
              class="fx-field-affix-btn"
              tabIndex={-1}
              aria-label={local.ariaLabel ? `${local.ariaLabel} action` : 'Clear'}
              onClick={() => local.onAppendClick?.()}
            >
              <Icon icon={local.appendInnerIcon!} size={20} />
            </button>
          </span>
        </Show>
      </div>
      <Show when={showDetails()}>
        <div class={`fx-field-message${errors().length ? ' fx-field-message--error' : ''}`}>
          {errors()[0] ?? local.hint ?? ''}
        </div>
      </Show>
    </TextFieldRoot>
  )
}
