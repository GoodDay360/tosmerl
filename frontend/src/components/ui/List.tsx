import { Show, splitProps, type JSX, type ParentProps } from 'solid-js'
import { useNavigate } from '@solidjs/router'
import { Icon } from './Icon'

export function List(props: ParentProps<{ class?: string; density?: string }>) {
  return <div class={`fx-list${props.class ? ` ${props.class}` : ''}`}>{props.children}</div>
}

export function ListSubheader(props: ParentProps<{ class?: string }>) {
  return <div class={`fx-list-subheader${props.class ? ` ${props.class}` : ''}`}>{props.children}</div>
}

export function Divider(props: { class?: string }) {
  return <hr class={`fx-divider${props.class ? ` ${props.class}` : ''}`} />
}

export interface ListItemProps {
  to?: string
  href?: string
  target?: string
  rel?: string
  active?: boolean
  prependIcon?: string
  title?: string
  subtitle?: string
  link?: boolean
  color?: string
  onClick?: JSX.EventHandlerUnion<HTMLElement, MouseEvent>
  class?: string
  children?: JSX.Element
}

export function ListItem(props: ListItemProps) {
  const navigate = useNavigate()
  const [local] = splitProps(props, [
    'to',
    'href',
    'target',
    'rel',
    'active',
    'prependIcon',
    'title',
    'subtitle',
    'link',
    'color',
    'onClick',
    'class',
    'children',
  ])
  const cls = () =>
    ['fx-list-item', 'fx-ripple', local.active ? 'fx-list-item--active' : '', local.class ?? '']
      .filter(Boolean)
      .join(' ')
  const content = () => (
    <>
      <Show when={local.prependIcon}>
        <Icon icon={local.prependIcon!} size={20} />
      </Show>
      <Show when={local.title || local.subtitle} fallback={local.children}>
        <span class="flex-grow-1 min-w-0 d-flex flex-column">
          <Show when={local.title}>
            <span class="fx-list-item-title">{local.title}</span>
          </Show>
          <Show when={local.subtitle}>
            <span class="fx-list-item-subtitle">{local.subtitle}</span>
          </Show>
        </span>
      </Show>
    </>
  )
  return (
    <Show
      when={local.to}
      fallback={
        <Show
          when={local.href}
          fallback={
            <Show when={local.onClick} fallback={<div class={cls()}>{content()}</div>}>
              <button
                type="button"
                class={cls()}
                onClick={local.onClick as JSX.EventHandlerUnion<HTMLButtonElement, MouseEvent>}
              >
                {content()}
              </button>
            </Show>
          }
        >
          <a
            href={local.href}
            target={local.target}
            rel={local.rel ?? (local.target === '_blank' ? 'noopener noreferrer' : undefined)}
            class={cls()}
            onClick={local.onClick as JSX.EventHandlerUnion<HTMLAnchorElement, MouseEvent>}
          >
            {content()}
          </a>
        </Show>
      }
    >
      <a
        href={local.to!}
        class={cls()}
        aria-current={local.active ? 'page' : undefined}
        onClick={(event) => {
          if (
            event.defaultPrevented ||
            event.button !== 0 ||
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.altKey
          ) {
            return
          }
          event.preventDefault()
          navigate(local.to!)
          const handler = local.onClick as unknown as ((ev: MouseEvent) => void) | undefined
          handler?.(event)
        }}
      >
        {content()}
      </a>
    </Show>
  )
}
