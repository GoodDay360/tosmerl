import { splitProps, type JSX, type ParentProps } from 'solid-js'
import { mdiAlert, mdiAlertCircle, mdiCheckCircle, mdiInformation } from '@mdi/js'
import { Icon } from './Icon'

export type AlertType = 'info' | 'error' | 'warning' | 'success'

export interface AlertProps extends ParentProps<{ class?: string }> {
  type?: AlertType
  variant?: 'tonal' | 'flat' | 'outlined' | 'text'
  density?: 'default' | 'compact'
  class?: string
  children?: JSX.Element
}

const ICONS: Record<AlertType, string> = {
  info: mdiInformation,
  error: mdiAlertCircle,
  warning: mdiAlert,
  success: mdiCheckCircle,
}

export function Alert(props: AlertProps) {
  const [local, rest] = splitProps(props, ['type', 'variant', 'density', 'class', 'children'])
  const kind = () => local.type ?? 'info'
  return (
    <div
      role="alert"
      {...(rest as JSX.HTMLAttributes<HTMLDivElement>)}
      class={`fx-alert${local.density === 'compact' ? ' fx-alert--compact' : ''}${local.class ? ` ${local.class}` : ''}`}
      data-color={kind()}
    >
      <Icon icon={ICONS[kind()]} size={28} class="fx-alert__icon" />
      <div class="min-w-0 flex-grow-1">{local.children}</div>
    </div>
  )
}
