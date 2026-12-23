import { createEffect, createSignal, on } from 'solid-js'
import { mdiHeart, mdiHeartOutline } from '@mdi/js'
import { api } from '@/lib/http'
import { translateError } from '@/lib/errors'
import { useTypedI18n } from '@/i18n'
import { useUiStore } from '@/stores/ui'
import type { MediaType } from '@/lib/types'
import { Button, Tooltip } from '@/components/ui'
import CategoryPickerDialog from './CategoryPickerDialog'
import './FavoriteButton.css'

export interface FavoriteButtonProps {
  titleRef: string
  type: MediaType
  titleName?: string
  initialFavorited?: boolean
  size?: 'small' | 'default' | 'large'
  iconOnly?: boolean
  quiet?: boolean
  onUpdated?: (favorited: boolean) => void
}

export default function FavoriteButton(props: FavoriteButtonProps) {
  const { t } = useTypedI18n()
  const ui = useUiStore()
  const [favorited, setFavorited] = createSignal(Boolean(props.initialFavorited))
  const [busy, setBusy] = createSignal(false)
  const [pickerOpen, setPickerOpen] = createSignal(false)
  let knownFavorite = Boolean(props.initialFavorited)

  createEffect(
    on(
      () => props.initialFavorited,
      (value) => {
        const next = Boolean(value)
        setFavorited(next)
        knownFavorite = next
      },
    ),
  )

  const label = () => (favorited() ? t('title.unfavorite') : t('title.favorite'))
  const icon = () => (favorited() ? mdiHeart : mdiHeartOutline)

  async function toggle(): Promise<void> {
    if (busy()) return
    if (!knownFavorite) {
      setPickerOpen(true)
      return
    }
    setBusy(true)
    try {
      const refPath = encodeURIComponent(props.titleRef)
      await api.delete(`/favorites/${refPath}`)
      knownFavorite = false
      setFavorited(false)
      props.onUpdated?.(false)
      ui.notify(t('title.unfavorited'), 'info')
    } catch (err) {
      ui.notify(translateError(t, err), 'error')
    } finally {
      setBusy(false)
    }
  }

  function onPickerSaved(): void {
    knownFavorite = true
    setFavorited(true)
    setPickerOpen(false)
    props.onUpdated?.(true)
  }

  return (
    <>
      <Tooltip text={label()}>
        <Button
          icon={icon()}
          iconClass={favorited() ? 'animate__animated animate__heartBeat fx-anim-450' : undefined}
          size={props.size ?? 'default'}
          variant={props.quiet ? 'text' : props.iconOnly === false ? 'flat' : 'tonal'}
          color={props.quiet ? undefined : favorited() ? 'error' : 'default'}
          class={props.quiet ? 'fx-hero-icon-btn' : 'fx-favorite-btn'}
          loading={busy()}
          rounded="pill"
          aria-label={label()}
          title={label()}
          onClick={(event) => {
            event.stopPropagation()
            event.preventDefault()
            void toggle()
          }}
        >
          {props.iconOnly === false ? label() : undefined}
        </Button>
      </Tooltip>
      <CategoryPickerDialog
        open={pickerOpen()}
        onOpenChange={setPickerOpen}
        titleRef={props.titleRef}
        type={props.type}
        titleName={props.titleName}
        onSaved={onPickerSaved}
      />
    </>
  )
}
