<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { mdiFilmstrip, mdiPlay, mdiStar } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { formatNumber } from '@/lib/intl'
import { usePreferencesStore } from '@/stores/preferences'
import type { TitleCard as TitleCardType } from '@/lib/types'
import FavoriteButton from './FavoriteButton.vue'

const props = withDefaults(
  defineProps<{
    title: TitleCardType
    showFavorite?: boolean
    favorite?: boolean
    progressPercent?: number | null
    widthClass?: string
    aosDelay?: number
    aosAnimation?: string
  }>(),
  {
    showFavorite: true,
    favorite: false,
    progressPercent: null,
    widthClass: '',
    aosDelay: 0,
    aosAnimation: 'animate__fadeInUp',
  },
)
const emit = defineEmits<{ favoriteUpdated: [favorited: boolean] }>()
const { t } = useTypedI18n()
const prefs = usePreferencesStore()

const titleRoute = computed(() => ({
  name: 'title',
  params: { type: props.title.type, simklId: String(props.title.simkl_id) },
}))
const yearLabel = computed(() => (props.title.year ? String(props.title.year) : ''))
const ratingLabel = computed(() =>
  props.title.rating !== null && props.title.rating !== undefined ? formatNumber(props.title.rating, prefs.locale) : '',
)
const progressWidth = computed(() => `${Math.max(0, Math.min(100, props.progressPercent ?? 0))}%`)
const aosStyle = computed(() => ({ animationDelay: `${props.aosDelay}ms` }))
const isFavorite = ref(props.favorite)

watch(
  () => props.favorite,
  (value) => {
    isFavorite.value = value
  },
)

function onFavoriteUpdated(value: boolean): void {
  isFavorite.value = value
  emit('favoriteUpdated', value)
}
</script>

<template>
  <v-card
    :to="titleRoute"
    class="fx-poster-card d-flex flex-column"
    :class="[widthClass, aosAnimation, 'animate__animated', { 'is-favorite': isFavorite }]"
    :style="aosStyle"
    elevation="0"
    rounded="lg"
    v-ripple
  >
    <div class="fx-poster-media position-relative">
      <v-img
        v-if="title.poster_url"
        :src="title.poster_url"
        :alt="title.title"
        cover
        class="fx-poster-img"
        :class="{ 'opacity-50': title.stale }"
        loading="lazy"
      />
      <div v-else class="fx-poster-fallback d-flex align-center justify-center">
        <v-icon :icon="mdiFilmstrip" size="42" class="text-medium-emphasis" />
      </div>

      <div v-if="ratingLabel" class="fx-rating-chip position-absolute">
        <v-icon :icon="mdiStar" size="13" color="warning" />
        <span>{{ ratingLabel }}</span>
      </div>

      <div class="fx-poster-overlay d-flex align-center justify-center position-absolute">
        <div class="fx-play-disc d-flex align-center justify-center">
          <v-icon :icon="mdiPlay" size="26" />
        </div>
      </div>

      <div v-if="showFavorite" class="position-absolute fx-card-favorite">
        <FavoriteButton
          :title-ref="title.title_ref"
          :type="title.type"
          :title-name="title.title"
          :initial-favorited="favorite"
          size="small"
          @updated="onFavoriteUpdated"
        />
      </div>

      <div v-if="progressPercent !== null" class="fx-progress-track position-absolute fx-card-progress">
        <div class="fx-progress-fill" :style="{ width: progressWidth }" />
      </div>
    </div>

    <v-card-text class="fx-card-copy">
      <div class="fx-card-title" :title="title.title">{{ title.title }}</div>
      <div class="fx-card-meta">
        <span v-if="yearLabel">{{ yearLabel }}</span>
        <span v-if="yearLabel" aria-hidden="true">·</span>
        <span>{{ t(`type.${title.type}`) }}</span>
      </div>
    </v-card-text>
  </v-card>
</template>

<style scoped>
.fx-poster-card.animate__animated {
  animation-duration: 450ms;
  animation-fill-mode: both;
}
.fx-poster-card,
.fx-poster-card:hover,
.fx-poster-card:focus,
.fx-poster-card:focus-within,
.fx-poster-card:active {
  color: inherit;
  text-decoration: none;
  background: transparent !important;
  border: none !important;
  box-shadow: none !important;
}
.fx-poster-card:hover,
.fx-poster-card:focus-within {
  transform: none;
}
.fx-poster-card :deep(.v-card__underlay),
.fx-poster-card :deep(.v-card__overlay) {
  display: none !important;
}
.fx-poster-media {
  position: relative;
  aspect-ratio: 2 / 3;
  width: 100%;
  background: rgb(var(--v-theme-surface0));
  border: 1px solid rgba(var(--v-theme-overlay0), 0.28);
  border-radius: 16px;
  overflow: hidden;
  box-shadow: 0 12px 30px -18px rgba(var(--v-theme-crust), 0.9);
  transition:
    border-color 0.25s ease,
    box-shadow 0.3s ease,
    transform 0.3s cubic-bezier(0.25, 1, 0.5, 1);
}
.fx-poster-card:hover .fx-poster-media,
.fx-poster-card:focus-within .fx-poster-media {
  border-color: rgba(var(--v-theme-primary), 0.55);
  box-shadow: 0 20px 42px -20px rgba(var(--v-theme-crust), 0.95);
  transform: translateY(-3px);
}
.fx-poster-img {
  display: block;
  width: 100%;
  height: 100%;
  transition: transform 0.5s cubic-bezier(0.25, 1, 0.5, 1);
}
.fx-poster-card:hover .fx-poster-img,
.fx-poster-card:focus-within .fx-poster-img {
  transform: scale(1.03);
}
.fx-poster-fallback {
  width: 100%;
  height: 100%;
  background: linear-gradient(160deg, rgba(var(--v-theme-surface1), 0.9), rgba(var(--v-theme-mantle), 0.95));
}
.fx-rating-chip {
  top: 10px;
  left: 10px;
  z-index: 2;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 4px 9px;
  border-radius: 999px;
  background: rgba(var(--v-theme-crust), 0.82);
  color: rgb(var(--v-theme-text));
  border: 1px solid rgba(var(--v-theme-overlay0), 0.32);
  font-size: 12px;
  font-weight: 700;
  backdrop-filter: blur(10px);
}
.fx-poster-overlay {
  inset: 0;
  background: rgba(var(--v-theme-crust), 0.32);
  opacity: 0;
  transition: opacity 0.22s ease;
  pointer-events: none;
}
.fx-poster-card:hover .fx-poster-overlay,
.fx-poster-card:focus-within .fx-poster-overlay {
  opacity: 1;
}
.fx-play-disc {
  width: 58px;
  height: 58px;
  border-radius: 999px;
  background: rgb(var(--v-theme-text));
  color: rgb(var(--v-theme-base));
  box-shadow: 0 12px 30px rgba(var(--v-theme-crust), 0.55);
  transition: transform 0.2s ease;
}
.fx-poster-card:hover .fx-play-disc {
  transform: scale(1.05);
}
.fx-card-favorite {
  top: 10px;
  right: 10px;
  z-index: 3;
  opacity: 0;
  transition: opacity 0.2s ease;
}
.fx-poster-card:hover .fx-card-favorite,
.fx-poster-card:focus-within .fx-card-favorite,
.fx-poster-card.is-favorite .fx-card-favorite {
  opacity: 1;
}
.fx-card-favorite :deep(.v-btn) {
  width: 36px;
  height: 36px;
  background: rgba(var(--v-theme-crust), 0.72) !important;
  color: rgb(var(--v-theme-text)) !important;
  border: 1px solid rgba(var(--v-theme-overlay0), 0.32);
  backdrop-filter: blur(10px);
}
.fx-card-progress {
  left: 10px;
  right: 10px;
  bottom: 10px;
  z-index: 4;
}
.fx-card-copy {
  padding: 10px 2px 2px;
}
.fx-card-title {
  font-size: 15px;
  font-weight: 700;
  line-height: 1.3;
  color: rgb(var(--v-theme-text));
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.fx-card-meta {
  display: flex;
  align-items: center;
  gap: 5px;
  margin-top: 3px;
  font-size: 12.5px;
  color: rgba(var(--v-theme-text), 0.62);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
@media (hover: none) {
  .fx-card-favorite {
    opacity: 1;
  }
}
@media (max-width: 599px) {
  .fx-poster-media {
    border-radius: 12px;
  }
  .fx-rating-chip {
    top: 6px;
    left: 6px;
    gap: 3px;
    padding: 3px 6px;
    font-size: 11px;
  }
  .fx-card-favorite {
    top: 6px;
    right: 6px;
  }
  .fx-card-favorite :deep(.v-btn) {
    width: 32px;
    height: 32px;
  }
  .fx-card-copy {
    padding: 8px 1px 2px;
  }
  .fx-card-title {
    font-size: 13.5px;
  }
  .fx-card-meta {
    gap: 4px;
    font-size: 11.5px;
  }
}
@media (max-width: 359px) {
  .fx-card-title {
    font-size: 13px;
  }
  .fx-card-meta {
    font-size: 11px;
  }
}
</style>
