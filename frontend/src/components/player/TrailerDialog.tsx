import { Show } from 'solid-js'
import { mdiClose } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { MediaType, ResolveSource } from '@/lib/types'
import { Button, Card, Chip, Dialog } from '@/components/ui'
import ProviderPlayer from './ProviderPlayer'

export interface TrailerDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  source: ResolveSource | null
  titleRef: string
  type: MediaType
  title?: string
}

export default function TrailerDialog(props: TrailerDialogProps) {
  const { t } = useTypedI18n()
  return (
    <Dialog open={props.open} onOpenChange={props.onOpenChange} maxWidth={960}>
      <Card class="fx-glass-strong overflow-hidden" disableRipple>
        <div class="d-flex align-center justify-space-between pa-3 pa-sm-4">
          <div class="d-flex align-center ga-2 min-w-0">
            <Chip size="small" color="primary" variant="tonal">
              {t('watch.trailer')}
            </Chip>
            <span class="font-weight-bold text-truncate">{props.title}</span>
          </div>
          <Button
            variant="text"
            icon={mdiClose}
            aria-label={t('common.close')}
            onClick={() => props.onOpenChange(false)}
          />
        </div>
        <Show when={props.source}>
          <div class="px-3 px-sm-4">
            <ProviderPlayer
              providerId={props.source!.provider_id}
              source={props.source!}
              titleRef={props.titleRef}
              type={props.type}
              title={props.title}
            />
          </div>
        </Show>
        <div class="pa-3 px-sm-4 text-caption text-medium-emphasis">{t('watch.trailerNote')}</div>
      </Card>
    </Dialog>
  )
}
