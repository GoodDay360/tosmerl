<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { mdiAlertCircle } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import type { Capabilities, MediaType, ResolveSource } from '@/lib/types'
import type { AdapterParseState, PlayerEvent } from '@/providers/adapters/types'
import { getAdapter, parseProviderMessage, sendProviderCommand, validateSourceUrl } from '@/providers/adapters/registry'
import { providerDisplayName } from '@/lib/endpoints'

const props = withDefaults(
  defineProps<{
    providerId: string
    source: ResolveSource
    titleRef: string
    type: MediaType
    season?: number | null
    episode?: number | null
    title?: string
    resumePosition?: number
    capabilities?: Capabilities
    loadTimeoutMs?: number
  }>(),
  { resumePosition: 0, loadTimeoutMs: 12_000 },
)
const emit = defineEmits<{
  'player-event': [event: PlayerEvent]
  'source-change': [payload: { mediaType?: string; externalId?: string; season?: number; episode?: number }]
  failed: [providerId: string]
  ready: []
}>()

const { t } = useTypedI18n()
const iframeRef = ref<HTMLIFrameElement | null>(null)
const loading = ref(true)
const failed = ref(false)
const ready = ref(false)
let loadTimer: ReturnType<typeof setTimeout> | null = null
let settleTimer: ReturnType<typeof setTimeout> | null = null
let resumeSent = false
let adapterState: AdapterParseState = {}

const adapter = computed(() => getAdapter(props.providerId))
const capabilities = computed<Capabilities>(
  () =>
    props.capabilities ??
    props.source.capabilities ??
    adapter.value?.capabilities ?? {
      progress: false,
      seek: false,
      resume: false,
      subtitles: false,
    },
)
const embedUrl = computed(() => {
  if (!adapter.value) return null
  return validateSourceUrl(adapter.value, props.source)
})
const providerLabel = computed(() => providerDisplayName(props.providerId))
const iframeTitle = computed(() => t('watch.providerIframeTitle', { provider: providerLabel.value }))
const isArchive = computed(() => props.providerId === 'internet_archive')

function clearTimers(): void {
  if (loadTimer) clearTimeout(loadTimer)
  if (settleTimer) clearTimeout(settleTimer)
  loadTimer = null
  settleTimer = null
}

function fail(): void {
  if (failed.value) return
  failed.value = true
  loading.value = false
  clearTimers()
  emit('failed', props.providerId)
}

function markReady(): void {
  if (ready.value || failed.value) return
  ready.value = true
  loading.value = false
  clearTimers()
  if (!resumeSent && props.resumePosition > 0 && capabilities.value.resume && capabilities.value.seek) {
    resumeSent = true
    settleTimer = setTimeout(() => {
      sendProviderCommand(
        props.providerId,
        iframeRef.value?.contentWindow,
        {
          name: 'seek',
          payload: { time: props.resumePosition },
        },
        props.source.allowed_origins ?? adapter.value?.allowedOrigins,
      )
    }, 450)
  }
  emit('ready')
}

function onMessage(event: MessageEvent): void {
  if (!iframeRef.value) return
  const parsed = parseProviderMessage(
    props.providerId,
    { origin: event.origin, source: event.source, data: event.data },
    iframeRef.value.contentWindow,
    props.source.allowed_origins ?? adapter.value?.allowedOrigins,
    adapterState,
  )
  if (!parsed) return
  if (parsed.type === 'error') {
    fail()
    return
  }
  if (parsed.type === 'ready') {
    markReady()
    return
  }
  if (parsed.type === 'autoplay-preference') {
    markReady()
    return
  }
  if (parsed.type === 'source-change') {
    emit('source-change', {
      mediaType: parsed.mediaType,
      externalId: parsed.externalId,
      season: parsed.season,
      episode: parsed.episode,
    })
    return
  }
  if (parsed.type === 'player') {
    markReady()
    emit('player-event', parsed.event)
  }
}

function onIframeLoad(): void {
  if (isArchive.value || capabilities.value.progress === false) markReady()
}

function startLoading(): void {
  clearTimers()
  ready.value = false
  failed.value = false
  loading.value = true
  resumeSent = false
  adapterState = adapter.value?.createState?.() ?? {}
  if (!embedUrl.value) {
    fail()
    return
  }
  loadTimer = setTimeout(() => {
    if (!ready.value) fail()
  }, props.loadTimeoutMs)
}

watch(
  () => [props.source.url, props.providerId, props.resumePosition],
  () => startLoading(),
)
function retry(): void {
  startLoading()
}

function pause(): void {
  sendProviderCommand(
    props.providerId,
    iframeRef.value?.contentWindow,
    { name: 'pause' },
    props.source.allowed_origins ?? adapter.value?.allowedOrigins,
  )
}

function play(): void {
  sendProviderCommand(
    props.providerId,
    iframeRef.value?.contentWindow,
    { name: 'play' },
    props.source.allowed_origins ?? adapter.value?.allowedOrigins,
  )
}

defineExpose({ play, pause, retry })
onMounted(() => {
  window.addEventListener('message', onMessage)
  startLoading()
})
onBeforeUnmount(() => {
  window.removeEventListener('message', onMessage)
  clearTimers()
})
</script>

<template>
  <div class="fx-player-frame position-relative w-full overflow-hidden rounded-xl">
    <iframe
      v-if="embedUrl && !failed"
      ref="iframeRef"
      :src="embedUrl"
      :title="iframeTitle"
      class="fx-player-iframe w-full h-full border-0 d-block"
      allow="fullscreen; picture-in-picture"
      referrerpolicy="strict-origin-when-cross-origin"
      allowfullscreen
      @load="onIframeLoad"
    />
    <div v-if="loading && !failed" class="fx-player-overlay d-flex flex-column align-center justify-center ga-3">
      <v-progress-circular indeterminate color="primary" />
      <span class="text-body-2 text-medium-emphasis">{{ t('watch.loadingPlayer') }}</span>
    </div>
    <div v-if="failed" class="fx-player-overlay d-flex flex-column align-center justify-center ga-3 pa-4 text-center">
      <v-icon :icon="mdiAlertCircle" size="38" color="error" />
      <span class="text-body-2">{{ t('watch.playbackError') }}</span>
      <v-btn color="primary" variant="tonal" size="small" @click="retry">{{ t('watch.retryProvider') }}</v-btn>
    </div>
  </div>
</template>

<style scoped>
.fx-player-frame {
  aspect-ratio: 16 / 9;
  background: rgb(var(--v-theme-crust));
  border: 1px solid rgba(var(--v-theme-overlay0), 0.28);
}
.fx-player-iframe {
  position: absolute;
  inset: 0;
}
.fx-player-overlay {
  position: absolute;
  inset: 0;
  background: rgba(var(--v-theme-crust), 0.72);
  backdrop-filter: blur(8px);
  z-index: 2;
}
</style>
