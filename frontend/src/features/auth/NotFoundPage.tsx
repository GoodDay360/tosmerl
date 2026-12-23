import { useTypedI18n } from '@/i18n'
import StatePanel from '@/components/common/StatePanel'
import { Button } from '@/components/ui'

export default function NotFoundPage() {
  const { t } = useTypedI18n()
  return (
    <div class="fx-wrap py-10">
      <StatePanel kind="empty" title={t('states.notFoundTitle')} body={t('states.notFoundBody')}>
        <Button to="/" color="primary" variant="tonal">
          {t('states.goHome')}
        </Button>
      </StatePanel>
    </div>
  )
}
