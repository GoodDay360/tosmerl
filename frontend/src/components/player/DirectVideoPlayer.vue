<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import type { PlayerEvent } from '@/providers/adapters/types'

const props = withDefaults(
  defineProps<{
    src: string
    poster?: string | null
    title?: string
    resumePosition?: number
  }>(),
  { resumePosition: 0 },
)
const emit = defineEmits<{ 'player-event': [event: PlayerEvent]; ready: [] }>()

const videoRef = ref<HTMLVideoElement | null>(null)
let seekedOnLoad = false

function duration(): number {
  const value = videoRef.value?.duration ?? 0
  return Number.isFinite(value) && value > 0 ? value : 0
}

function emitEvent(event: PlayerEvent['event'], position?: number): void {
  const dur = duration()
  if (!dur) return
  const pos = position ?? videoRef.value?.currentTime ?? 0
  emit('player-event', {
    event,
    position: Math.min(Math.max(pos, 0), dur),
    duration: dur,
  })
}

function onTimeUpdate(): void {
  emitEvent('time')
}
function onPlay(): void {
  emitEvent('play')
}
function onPause(): void {
  emitEvent('pause')
}
function onSeeked(): void {
  emitEvent('seeked')
}
function onEnded(): void {
  emitEvent('ended', duration())
}
function onLoadedMetadata(): void {
  const video = videoRef.value
  if (!video) return
  if (props.resumePosition > 0 && !seekedOnLoad) {
    seekedOnLoad = true
    video.currentTime = Math.min(props.resumePosition, Math.max(0, (video.duration || props.resumePosition) - 0.1))
  }
  emit('ready')
}

watch(
  () => props.resumePosition,
  (value) => {
    const video = videoRef.value
    if (video && value > 0 && !seekedOnLoad) {
      seekedOnLoad = true
      video.currentTime = value
    }
  },
)

onMounted(() => {
  const video = videoRef.value
  if (!video) return
  video.addEventListener('timeupdate', onTimeUpdate)
  video.addEventListener('play', onPlay)
  video.addEventListener('pause', onPause)
  video.addEventListener('seeked', onSeeked)
  video.addEventListener('ended', onEnded)
  video.addEventListener('loadedmetadata', onLoadedMetadata)
  if (video.readyState >= 1) onLoadedMetadata()
})

onBeforeUnmount(() => {
  const video = videoRef.value
  if (!video) return
  video.removeEventListener('timeupdate', onTimeUpdate)
  video.removeEventListener('play', onPlay)
  video.removeEventListener('pause', onPause)
  video.removeEventListener('seeked', onSeeked)
  video.removeEventListener('ended', onEnded)
  video.removeEventListener('loadedmetadata', onLoadedMetadata)
})
</script>

<template>
  <div class="fx-direct-frame overflow-hidden rounded-xl">
    <video
      ref="videoRef"
      :src="src"
      :poster="poster ?? undefined"
      :title="title"
      class="w-full h-full d-block"
      controls
      playsinline
      preload="metadata"
    />
  </div>
</template>

<style scoped>
.fx-direct-frame {
  aspect-ratio: 16 / 9;
  background: rgb(var(--v-theme-crust));
  border: 1px solid rgba(var(--v-theme-overlay0), 0.28);
}
.fx-direct-frame video {
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: rgb(var(--v-theme-crust));
}
</style>
