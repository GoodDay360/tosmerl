import { Show, splitProps, type JSX, type ParentProps } from 'solid-js'
import {
  MenuRoot,
  MenuTrigger as KMenuTrigger,
  MenuPortal,
  MenuContent as KMenuContent,
  MenuItem as KMenuItem,
} from '@kobalte/core/menu'
import { A, useNavigate } from '@solidjs/router'
import { Icon } from './Icon'
import { Button, type ButtonProps } from './Button'

export interface MenuProps extends ParentProps {
  placement?: string
  gutter?: number
  open?: boolean
  onOpenChange?: (open: boolean) => void
}

export function Menu(props: MenuProps) {
  return (
    <MenuRoot
      placement={(props.placement ?? 'bottom-end') as never}
      gutter={props.gutter ?? 8}
      open={props.open}
      onOpenChange={props.onOpenChange}
    >
      {props.children}
    </MenuRoot>
  )
}

export function MenuTrigger(props: ButtonProps) {
  return <KMenuTrigger as={Button} {...(props as Record<string, unknown>)} />
}

export function MenuContent(props: ParentProps<{ class?: string }>) {
  return (
    <MenuPortal>
      <KMenuContent class={`fx-menu${props.class ? ` ${props.class}` : ''}`}>{props.children}</KMenuContent>
    </MenuPortal>
  )
}

export interface MenuItemProps {
  title?: string
  prependIcon?: string
  to?: string
  href?: string
  target?: string
  active?: boolean
  disabled?: boolean
  onSelect?: () => void
  onClick?: () => void
  class?: string
  children?: JSX.Element
}

export function MenuItem(props: MenuItemProps) {
  const navigate = useNavigate()
  function handleSelect(): void {
    if (props.to) navigate(props.to)
    if (props.href) window.open(props.href, props.target ?? '_blank', 'noopener,noreferrer')
    props.onSelect?.()
    props.onClick?.()
  }
  return (
    <KMenuItem
      class={`fx-menu-item fx-ripple${props.active ? ' fx-menu-item--active' : ''}${props.class ? ` ${props.class}` : ''}`}
      disabled={props.disabled}
      onSelect={handleSelect}
    >
      <Show when={props.prependIcon}>
        <Icon icon={props.prependIcon!} size={24} />
      </Show>
      <Show when={props.title} fallback={props.children}>
        <span class="fx-list-item-title">{props.title}</span>
      </Show>
    </KMenuItem>
  )
}

export function MenuItemLink(
  props: ParentProps<{ to: string; prependIcon?: string; active?: boolean; class?: string }>,
) {
  const [local, rest] = splitProps(props, ['to', 'prependIcon', 'active', 'class', 'children'])
  return (
    <A
      href={local.to}
      class={`fx-menu-item fx-ripple${local.active ? ' fx-menu-item--active' : ''}${local.class ? ` ${local.class}` : ''}`}
      activeClass=""
      inactiveClass=""
      {...(rest as Record<string, unknown>)}
    >
      <Show when={local.prependIcon}>
        <Icon icon={local.prependIcon!} size={24} />
      </Show>
      <span class="fx-list-item-title">{local.children}</span>
    </A>
  )
}

export function MenuLabel(props: ParentProps<{ class?: string }>) {
  return <div class={`fx-menu-label${props.class ? ` ${props.class}` : ''}`}>{props.children}</div>
}

export function MenuSeparator(props: { class?: string }) {
  return <hr class={`fx-menu-separator${props.class ? ` ${props.class}` : ''}`} />
}
