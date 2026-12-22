<script setup lang="ts">
import { ref } from 'vue'
import { mdiChevronLeft, mdiChevronRight } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { TitleCard as TitleCardType } from '@/lib/types'
import TitleCard from './TitleCard.vue'

withDefaults(
  defineProps<{
    title: string
    items: TitleCardType[]
    subtitle?: string
    cardWidth?: number
    aosAnimation?: string
  }>(),
  { cardWidth: 216, aosAnimation: 'animate__fadeInUp' },
)
const { t } = useTypedI18n()
const railRef = ref<HTMLElement | null>(null)

function scrollBy(delta: number): void {
  railRef.value?.scrollBy({ left: delta, behavior: 'smooth' })
}
</script>

<template>
  <section class="fx-rail-section">
    <div class="d-flex align-end justify-space-between ga-3 mb-3">
      <div class="min-w-0">
        <h2 class="text-h6 text-sm-h5 fx-section-title">{{ title }}</h2>
        <p v-if="subtitle" class="text-caption text-medium-emphasis mt-1">{{ subtitle }}</p>
      </div>

      <div v-if="items.length > 2" class="hidden md:flex ga-1">
        <v-btn
          variant="tonal"
          size="small"
          :icon="mdiChevronLeft"
          :aria-label="t('home.railPrev')"
          @click="scrollBy(-680)"
        />
        <v-btn
          variant="tonal"
          size="small"
          :icon="mdiChevronRight"
          :aria-label="t('home.railNext')"
          @click="scrollBy(680)"
        />
      </div>
    </div>
    <div ref="railRef" class="fx-rail" :style="{ '--fx-rail-card-width': `${cardWidth}px` }">
      <TitleCard
        v-for="(item, index) in items"
        :key="`${item.type}-${item.simkl_id}`"
        :title="item"
        :aos-delay="Math.min(index, 7) * 45"
        :aos-animation="aosAnimation"
        :style="{ width: 'var(--fx-rail-card-width)' }"
      />
    </div>
  </section>
</template>

<style scoped>
@media (max-width: 599px) {
  .fx-rail {
    --fx-rail-card-width: 168px !important;
  }
}
.fx-section-title {
  font-weight: 700;
  letter-spacing: -0.02em;
}
</style>
