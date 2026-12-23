import { Show, type JSX } from 'solid-js'
import { mdiAlertCircle, mdiInboxOutline, mdiLockOutline, mdiLoading } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { Card, Button, Icon } from '@/components/ui'
import './StatePanel.css'

export interface StatePanelProps {
  kind?: 'loading' | 'empty' | 'error' | 'forbidden'
  title?: string
  body?: string
  retryLabel?: string
  showRetry?: boolean
  onRetry?: () => void
  children?: JSX.Element
}

export default function StatePanel(props: StatePanelProps) {
  const { t } = useTypedI18n()
  const kind = () => props.kind ?? 'empty'
  const icon = () => {
    if (kind() === 'error') return mdiAlertCircle
    if (kind() === 'forbidden') return mdiLockOutline
    if (kind() === 'loading') return mdiLoading
    return mdiInboxOutline
  }
  const resolvedTitle = () => {
    if (props.title) return props.title
    if (kind() === 'error') return t('states.errorTitle')
    if (kind() === 'forbidden') return t('states.forbiddenTitle')
    return t('states.emptyTitle')
  }
  const resolvedBody = () => props.body ?? (kind() === 'loading' ? t('app.loading') : '')
  const iconColor = () => (kind() === 'error' ? 'error' : kind() === 'forbidden' ? 'warning' : 'primary')

  return (
    <Card class="fx-glass pa-6 pa-md-8 text-center" disableRipple>
      <Show
        when={kind() === 'loading'}
        fallback={
          <div class="d-flex flex-column align-center ga-3 py-4">
            <Icon icon={icon()} size={42} color={iconColor()} />
            <h3 class="text-h6">{resolvedTitle()}</h3>
            <Show when={resolvedBody()}>
              <p class="text-body-2 text-medium-emphasis fx-max-copy">{resolvedBody()}</p>
            </Show>
            <Show when={props.showRetry || props.children}>
              <div class="d-flex flex-wrap justify-center ga-2 pt-2">
                <Show when={props.showRetry}>
                  <Button color="primary" variant="flat" onClick={() => props.onRetry?.()}>
                    {props.retryLabel ?? t('common.retry')}
                  </Button>
                </Show>
                {props.children}
              </div>
            </Show>
          </div>
        }
      >
        <div class="d-flex flex-column align-center ga-4 py-6">
          <Icon icon={icon()} size={40} class="fx-spin text-primary" />
          <div class="text-body-2 text-medium-emphasis">{resolvedBody()}</div>
          {props.children}
        </div>
      </Show>
    </Card>
  )
}
