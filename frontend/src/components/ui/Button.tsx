import { Show, splitProps, type JSX } from 'solid-js'
import { Button as KButton } from '@kobalte/core/button'
import { A } from '@solidjs/router'
import { mdiLoading } from '@mdi/js'
import { Icon } from './Icon'

export type ButtonVariant = 'flat' | 'tonal' | 'outlined' | 'text' | 'elevated'
export type ButtonSize = 'x-small' | 'small' | 'default' | 'large'

export interface ButtonProps extends Omit<JSX.ButtonHTMLAttributes<HTMLButtonElement>, 'color' | 'children'> {
  variant?: ButtonVariant
  color?: string
  size?: ButtonSize
  icon?: string
  prependIcon?: string
  appendIcon?: string
  loading?: boolean
  block?: boolean
  rounded?: 'pill' | 'lg' | 'xl'
  to?: string
  href?: string
  target?: string
  rel?: string
  type?: 'button' | 'submit' | 'reset'
  disableRipple?: boolean
  iconClass?: string
  class?: string
  children?: JSX.Element
  ref?: HTMLButtonElement | ((el: HTMLButtonElement) => void)
}

function buildClass(props: ButtonProps): string {
  const size = props.size ?? 'default'
  return [
    'fx-btn',
    `fx-btn--${props.variant ?? 'flat'}`,
    size !== 'default' ? `fx-btn--${size}` : '',
    props.icon ? 'fx-btn--icon' : '',
    props.rounded && props.rounded !== 'pill' ? `fx-btn--rounded-${props.rounded}` : '',
    props.block ? 'fx-btn--block' : '',
    props.loading ? 'fx-btn--loading' : '',
    !props.disableRipple ? 'fx-ripple' : '',
    props.class ?? '',
  ]
    .filter(Boolean)
    .join(' ')
}

function colorAttr(props: ButtonProps): string | undefined {
  return props.color && props.color !== 'default' && props.color !== 'transparent' ? props.color : undefined
}

function iconSize(props: ButtonProps): number {
  if (props.size === 'x-small') return 15
  if (props.size === 'small') return 18
  if (props.size === 'large') return 24
  return 21
}

export function Button(props: ButtonProps) {
  const [local, rest] = splitProps(props, [
    'variant',
    'color',
    'size',
    'icon',
    'prependIcon',
    'appendIcon',
    'loading',
    'block',
    'rounded',
    'to',
    'href',
    'target',
    'rel',
    'type',
    'disableRipple',
    'iconClass',
    'class',
    'children',
    'disabled',
    'onClick',
  ])

  const content = () => (
    <span class="fx-btn-content">
      <Show
        when={local.loading}
        fallback={
          <>
            <Show when={local.icon}>
              <Icon icon={local.icon!} size={iconSize(props)} class={local.iconClass} />
            </Show>
            <Show when={!local.icon && local.prependIcon}>
              <Icon icon={local.prependIcon!} size={iconSize(props)} />
            </Show>
          </>
        }
      >
        <Icon icon={mdiLoading} size={iconSize(props)} class="fx-spin" />
      </Show>
      <Show when={!local.icon && local.children !== undefined}>{local.children}</Show>
      <Show when={!local.icon && local.appendIcon}>
        <Icon icon={local.appendIcon!} size={iconSize(props)} />
      </Show>
    </span>
  )

  const isDisabled = () => Boolean(local.disabled) || Boolean(local.loading)

  return (
    <Show
      when={local.to}
      fallback={
        <Show
          when={local.href}
          fallback={
            <KButton
              {...(rest as Record<string, unknown>)}
              ref={props.ref}
              type={local.type ?? 'button'}
              class={buildClass(props)}
              data-color={colorAttr(props)}
              disabled={isDisabled()}
              aria-busy={local.loading ? 'true' : undefined}
              onClick={local.onClick as JSX.EventHandlerUnion<HTMLButtonElement, MouseEvent>}
            >
              {content()}
            </KButton>
          }
        >
          <a
            {...(rest as JSX.AnchorHTMLAttributes<HTMLAnchorElement>)}
            href={local.href}
            target={local.target}
            rel={local.rel ?? (local.target === '_blank' ? 'noopener noreferrer' : undefined)}
            class={buildClass(props)}
            data-color={colorAttr(props)}
            aria-disabled={isDisabled() ? 'true' : undefined}
            onClick={local.onClick as unknown as JSX.EventHandlerUnion<HTMLAnchorElement, MouseEvent>}
          >
            {content()}
          </a>
        </Show>
      }
    >
      <A
        {...(rest as Record<string, unknown>)}
        href={local.to!}
        class={buildClass(props)}
        data-color={colorAttr(props)}
        activeClass=""
        inactiveClass=""
        onClick={local.onClick as unknown as JSX.EventHandlerUnion<HTMLAnchorElement, MouseEvent>}
      >
        {content()}
      </A>
    </Show>
  )
}
