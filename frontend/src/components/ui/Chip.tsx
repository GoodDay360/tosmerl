import { Show, splitProps, type JSX, type ParentProps } from 'solid-js'
import { Icon } from './Icon'

export interface ChipProps extends Omit<JSX.HTMLAttributes<HTMLSpanElement>, 'color' | 'children'> {
  variant?: 'flat' | 'tonal' | 'outlined' | 'text'
  color?: string
  size?: 'x-small' | 'small' | 'default' | 'large'
  prependIcon?: string
  filter?: boolean
  link?: boolean
  clickable?: boolean
  selected?: boolean
  value?: unknown
  class?: string
  children?: JSX.Element
}

export function Chip(props: ChipProps) {
  const [local, rest] = splitProps(props, [
    'variant',
    'color',
    'size',
    'prependIcon',
    'filter',
    'link',
    'clickable',
    'selected',
    'value',
    'class',
    'children',
  ])
  const isClickable = () => Boolean(local.clickable || local.link || local.filter || rest.onClick)
  const cls = () =>
    [
      'fx-chip',
      `fx-chip--${local.variant ?? 'flat'}`,
      local.size && local.size !== 'default' ? `fx-chip--${local.size}` : '',
      isClickable() ? 'fx-chip--clickable fx-ripple' : '',
      local.selected ? 'is-selected' : '',
      local.class ?? '',
    ]
      .filter(Boolean)
      .join(' ')
  const color = () => (local.color && local.color !== 'default' ? local.color : undefined)
  return (
    <span {...(rest as JSX.HTMLAttributes<HTMLSpanElement>)} class={cls()} data-color={color()}>
      <Show when={local.prependIcon}>
        <Icon icon={local.prependIcon!} size={local.size === 'small' || local.size === 'x-small' ? 14 : 16} />
      </Show>
      {local.children}
    </span>
  )
}

export function ChipGroup(props: ParentProps<{ class?: string; multiple?: boolean }>) {
  return <div class={`fx-chip-group${props.class ? ` ${props.class}` : ''}`}>{props.children}</div>
}
