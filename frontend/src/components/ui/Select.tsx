import { Show, createMemo, splitProps } from 'solid-js'
import {
  Root as SelectRoot,
  Trigger as SelectTrigger,
  Value as SelectValue,
  Portal as SelectPortal,
  Content as SelectContent,
  Listbox as SelectListbox,
  Item as SelectItem,
  ItemLabel as SelectItemLabel,
} from '@kobalte/core/select'
import { mdiChevronDown } from '@mdi/js'
import { Icon } from './Icon'

interface NormalizedOption {
  key: string
  value: unknown
  label: string
  disabled?: boolean
  raw: unknown
}

export interface SelectProps {
  items: readonly unknown[]
  value?: unknown
  onChange?: (value: unknown) => void
  onValueChange?: (value: unknown) => void
  itemTitle?: string
  itemValue?: string
  label?: string
  placeholder?: string
  disabled?: boolean
  density?: 'default' | 'comfortable' | 'compact'
  variant?: string
  rounded?: string
  hideDetails?: boolean | 'auto'
  hint?: string
  persistentHint?: boolean
  prependInnerIcon?: string
  ariaLabel?: string
  class?: string
  id?: string
}

function OptionRow(props: { item: { rawValue: NormalizedOption } }) {
  return (
    <SelectItem item={props.item as never} class="fx-select-option">
      <SelectItemLabel>{props.item.rawValue.label}</SelectItemLabel>
    </SelectItem>
  )
}

export function Select(props: SelectProps) {
  const [local, rest] = splitProps(props, [
    'items',
    'value',
    'onChange',
    'onValueChange',
    'itemTitle',
    'itemValue',
    'label',
    'placeholder',
    'disabled',
    'density',
    'variant',
    'rounded',
    'hideDetails',
    'hint',
    'persistentHint',
    'prependInnerIcon',
    'ariaLabel',
    'class',
    'id',
  ])

  const options = createMemo<NormalizedOption[]>(() => {
    const titleKey = local.itemTitle ?? 'title'
    const valueKey = local.itemValue ?? 'value'
    return (local.items ?? []).map((item) => {
      if (item !== null && typeof item === 'object') {
        const record = item as Record<string, unknown>
        const value = valueKey in record ? record[valueKey] : item
        const title = titleKey in record ? record[titleKey] : String(value ?? '')
        return {
          key: String(value),
          value,
          label: String(title ?? ''),
          disabled: Boolean(record.disabled),
          raw: item,
        }
      }
      return { key: String(item), value: item, label: String(item ?? ''), raw: item }
    })
  })

  const selected = createMemo(() => options().find((option) => option.key === String(local.value ?? '')) ?? null)
  const hasValue = () => selected() !== null && local.value !== null && local.value !== undefined && local.value !== ''
  const dense = () => local.density === 'compact'
  const showDetails = () => local.hideDetails !== true

  function handleChange(option: NormalizedOption | null): void {
    const value = option ? option.value : null
    if (local.onValueChange) local.onValueChange(value)
    else local.onChange?.(value)
  }

  return (
    <SelectRoot<NormalizedOption>
      options={options()}
      optionValue={(option) => option.key}
      optionTextValue={(option) => option.label}
      optionDisabled={(option) => Boolean(option.disabled)}
      itemComponent={OptionRow}
      value={selected()}
      onChange={(option) => handleChange(option ?? null)}
      gutter={2}
      disabled={local.disabled}
      class={[
        'fx-field',
        'fx-field--select',
        local.label ? 'fx-field--labeled' : '',
        local.prependInnerIcon ? 'fx-field--prepend' : '',
        dense() ? 'fx-field--dense' : '',
        hasValue() ? 'fx-field--filled' : '',
        local.class ?? '',
      ]
        .filter(Boolean)
        .join(' ')}
      {...(rest as Record<string, unknown>)}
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
        <SelectTrigger class="fx-select-trigger" id={local.id} aria-label={local.ariaLabel ?? local.label}>
          <Show when={local.prependInnerIcon}>
            <Icon icon={local.prependInnerIcon!} size={dense() ? 18 : 20} class="fx-select-prefix" />
          </Show>
          <SelectValue<NormalizedOption> class="fx-select-value">
            {(state) => (state.selectedOption() as NormalizedOption | undefined)?.label ?? local.placeholder ?? ''}
          </SelectValue>
          <Icon icon={mdiChevronDown} size={20} class="fx-select-chevron" />
        </SelectTrigger>
      </div>
      <Show when={showDetails()}>
        <div class="fx-field-message">{local.hint ?? ''}</div>
      </Show>
      <SelectPortal>
        <SelectContent class="fx-select-content">
          <SelectListbox class="fx-select-listbox" />
        </SelectContent>
      </SelectPortal>
    </SelectRoot>
  )
}
