import { Show, splitProps, type JSX, type ParentProps } from 'solid-js'
import { A } from '@solidjs/router'

export interface CardProps extends Omit<JSX.HTMLAttributes<HTMLElement>, 'children'> {
  to?: string
  href?: string
  target?: string
  rel?: string
  rounded?: string
  ripple?: boolean
  disableRipple?: boolean
  class?: string
  children?: JSX.Element
}

export function Card(props: CardProps) {
  const [local, rest] = splitProps(props, [
    'to',
    'href',
    'target',
    'rel',
    'rounded',
    'ripple',
    'disableRipple',
    'class',
    'children',
  ])
  const cls = () =>
    [
      'fx-card',
      local.rounded ? `rounded-${local.rounded}` : '',
      local.ripple && !local.disableRipple ? 'fx-ripple' : '',
      local.class ?? '',
    ]
      .filter(Boolean)
      .join(' ')

  return (
    <Show
      when={local.to}
      fallback={
        <Show
          when={local.href}
          fallback={
            <div {...(rest as JSX.HTMLAttributes<HTMLDivElement>)} class={cls()}>
              {local.children}
            </div>
          }
        >
          <a
            {...(rest as JSX.AnchorHTMLAttributes<HTMLAnchorElement>)}
            href={local.href}
            target={local.target}
            rel={local.rel ?? (local.target === '_blank' ? 'noopener noreferrer' : undefined)}
            class={cls()}
          >
            {local.children}
          </a>
        </Show>
      }
    >
      <A {...(rest as Record<string, unknown>)} href={local.to!} class={cls()} activeClass="" inactiveClass="">
        {local.children}
      </A>
    </Show>
  )
}

export function CardText(props: ParentProps<{ class?: string }> & JSX.HTMLAttributes<HTMLDivElement>) {
  const [local, rest] = splitProps(props, ['class', 'children'])
  return (
    <div
      {...(rest as JSX.HTMLAttributes<HTMLDivElement>)}
      class={`fx-card-text${local.class ? ` ${local.class}` : ''}`}
    >
      {local.children}
    </div>
  )
}
