import { Show, createEffect, createSignal, on, type JSX } from 'solid-js'
import { mdiFilmstrip, mdiPlay, mdiStar } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import type { TitleCard as TitleCardType } from '@/lib/types'
import { Card, CardText, Icon, Img } from '@/components/ui'
import FavoriteButton from './FavoriteButton'
import './TitleCard.css'

export interface TitleCardProps {
  title: TitleCardType
  showFavorite?: boolean
  favorite?: boolean
  progressPercent?: number | null
  widthClass?: string
  aosDelay?: number
  aosAnimation?: string
  style?: JSX.CSSProperties | string
  onFavoriteUpdated?: (favorited: boolean) => void
}

export default function TitleCard(props: TitleCardProps) {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const [isFavorite, setIsFavorite] = createSignal(Boolean(props.favorite))

  createEffect(
    on(
      () => props.favorite,
      (value) => setIsFavorite(Boolean(value)),
    ),
  )

  const yearLabel = () => (props.title.year ? String(props.title.year) : '')
  const ratingLabel = () =>
    props.title.rating !== null && props.title.rating !== undefined
      ? formatNumber(props.title.rating, prefs.locale)
      : ''
  const progressWidth = () => `${Math.max(0, Math.min(100, props.progressPercent ?? 0))}%`
  const showProgress = () => props.progressPercent !== null && props.progressPercent !== undefined
  const cardClass = () =>
    [
      'fx-poster-card',
      'd-flex',
      'flex-column',
      props.widthClass ?? '',
      props.aosAnimation ?? 'animate__fadeInUp',
      'animate__animated',
      isFavorite() ? 'is-favorite' : '',
    ]
      .filter(Boolean)
      .join(' ')

  function onFavoriteUpdated(value: boolean): void {
    setIsFavorite(value)
    props.onFavoriteUpdated?.(value)
  }

  return (
    <Card
      to={`/title/${props.title.type}/${props.title.simkl_id}`}
      class={cardClass()}
      ripple
      style={{
        ...(typeof props.style === 'object' && props.style ? props.style : {}),
        'animation-delay': `${props.aosDelay ?? 0}ms`,
      }}
    >
      <div class="fx-poster-media position-relative">
        <Show
          when={props.title.poster_url}
          fallback={
            <div class="fx-poster-fallback d-flex align-center justify-center">
              <Icon icon={mdiFilmstrip} size={42} class="text-medium-emphasis" />
            </div>
          }
        >
          <Img
            src={props.title.poster_url!}
            alt={props.title.title}
            class={`fx-poster-img${props.title.stale ? ' opacity-50' : ''}`}
            cover
            loading="lazy"
          />
        </Show>

        <Show when={ratingLabel()}>
          <div class="fx-rating-chip position-absolute">
            <Icon icon={mdiStar} size={13} color="warning" />
            <span>{ratingLabel()}</span>
          </div>
        </Show>

        <div class="fx-poster-overlay d-flex align-center justify-center position-absolute">
          <div class="fx-play-disc d-flex align-center justify-center">
            <Icon icon={mdiPlay} size={26} />
          </div>
        </div>

        <Show when={props.showFavorite !== false}>
          <div class="position-absolute fx-card-favorite">
            <FavoriteButton
              titleRef={props.title.title_ref}
              type={props.title.type}
              titleName={props.title.title}
              initialFavorited={props.favorite}
              size="small"
              onUpdated={onFavoriteUpdated}
            />
          </div>
        </Show>

        <Show when={showProgress()}>
          <div class="fx-progress-track position-absolute fx-card-progress">
            <div class="fx-progress-fill" style={{ width: progressWidth() }} />
          </div>
        </Show>
      </div>

      <CardText class="fx-card-copy">
        <div class="fx-card-title" title={props.title.title}>
          {props.title.title}
        </div>
        <div class="fx-card-meta">
          <Show when={yearLabel()}>
            <span>{yearLabel()}</span>
            <span aria-hidden="true">·</span>
          </Show>
          <span>{t(`type.${props.title.type}`)}</span>
        </div>
      </CardText>
    </Card>
  )
}
