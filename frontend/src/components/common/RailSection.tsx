import { For, Show } from 'solid-js'
import { mdiChevronLeft, mdiChevronRight } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { TitleCard as TitleCardType } from '@/lib/types'
import { Button } from '@/components/ui'
import TitleCard from './TitleCard'
import './RailSection.css'

export interface RailSectionProps {
  title: string
  items: TitleCardType[]
  subtitle?: string
  cardWidth?: number
  aosAnimation?: string
}

export default function RailSection(props: RailSectionProps) {
  const { t } = useTypedI18n()
  let railRef: HTMLDivElement | undefined

  function scrollBy(delta: number): void {
    railRef?.scrollBy({ left: delta, behavior: 'smooth' })
  }

  return (
    <section class="fx-rail-section">
      <div class="d-flex align-end justify-space-between ga-3 mb-3">
        <div class="min-w-0">
          <h2 class="text-h6 text-sm-h5 fx-section-title">{props.title}</h2>
          <Show when={props.subtitle}>
            <p class="text-caption text-medium-emphasis mt-1">{props.subtitle}</p>
          </Show>
        </div>

        <Show when={props.items.length > 2}>
          <div class="d-flex flex-shrink-0 ga-1">
            <Button
              variant="tonal"
              size="small"
              icon={mdiChevronLeft}
              aria-label={t('home.railPrev')}
              onClick={() => scrollBy(-680)}
            />
            <Button
              variant="tonal"
              size="small"
              icon={mdiChevronRight}
              aria-label={t('home.railNext')}
              onClick={() => scrollBy(680)}
            />
          </div>
        </Show>
      </div>
      <div ref={railRef} class="fx-rail" style={{ '--fx-rail-card-width': `${props.cardWidth ?? 216}px` }}>
        <For each={props.items}>
          {(item, index) => (
            <TitleCard
              title={item}
              aosDelay={Math.min(index(), 7) * 45}
              aosAnimation={props.aosAnimation ?? 'animate__fadeInUp'}
              style={{ width: 'var(--fx-rail-card-width)' }}
            />
          )}
        </For>
      </div>
    </section>
  )
}
