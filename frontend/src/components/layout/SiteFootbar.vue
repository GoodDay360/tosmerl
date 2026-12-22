<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { mdiGithub } from '@mdi/js'
import { useTypedI18n } from '@/i18n'

const { t } = useTypedI18n()
const route = useRoute()
const visible = ref(false)
let resizeObserver: InstanceType<typeof window.ResizeObserver> | null = null

function updateVisibility(): void {
  const doc = document.documentElement
  const remaining = doc.scrollHeight - window.innerHeight - window.scrollY
  visible.value = remaining <= 4
}

onMounted(() => {
  window.addEventListener('scroll', updateVisibility, { passive: true })
  window.addEventListener('resize', updateVisibility)
  if (typeof window.ResizeObserver !== 'undefined') {
    resizeObserver = new window.ResizeObserver(updateVisibility)
    resizeObserver.observe(document.body)
  }
  updateVisibility()
})

onBeforeUnmount(() => {
  window.removeEventListener('scroll', updateVisibility)
  window.removeEventListener('resize', updateVisibility)
  resizeObserver?.disconnect()
})

watch(
  () => route.fullPath,
  async () => {
    await nextTick()
    updateVisibility()
    window.setTimeout(updateVisibility, 250)
  },
)
</script>

<template>
  <footer
    class="fx-footbar"
    :class="{ 'is-visible': visible, 'fx-footbar--docked': route.meta.bare !== true }"
    :aria-hidden="!visible"
  >
    <div class="fx-wrap fx-footbar-inner d-flex flex-wrap align-center justify-space-between ga-2 py-2">
      <span class="fx-footbar-text">
        {{ t('footer.createdBy') }}
        <a
          class="fx-footbar-link"
          href="https://github.com/GoodDay360"
          target="_blank"
          rel="noopener noreferrer"
          :tabindex="visible ? 0 : -1"
          >@GoodDay360</a
        >
      </span>
      <a
        class="fx-footbar-link fx-footbar-source"
        href="https://github.com/GoodDay360/tosmerl"
        target="_blank"
        rel="noopener noreferrer"
        :tabindex="visible ? 0 : -1"
      >
        <v-icon :icon="mdiGithub" size="16" />
        {{ t('footer.source') }}
      </a>
    </div>
  </footer>
</template>

<style scoped>
.fx-footbar {
  position: fixed;
  right: 0;
  bottom: 0;
  left: 0;
  z-index: 35;
  background: rgba(var(--v-theme-mantle), 0.88);
  border-top: 1px solid rgba(var(--v-theme-overlay0), 0.28);
  backdrop-filter: blur(24px) saturate(160%);
  -webkit-backdrop-filter: blur(24px) saturate(160%);
  box-shadow: 0 -12px 32px rgba(var(--v-theme-crust), 0.35);
  transform: translateY(105%);
  opacity: 0;
  pointer-events: none;
  transition:
    transform 0.25s ease,
    opacity 0.25s ease;
}
.fx-footbar.is-visible {
  transform: translateY(0);
  opacity: 1;
  pointer-events: auto;
}
.fx-footbar-inner {
  font-size: 12.5px;
  line-height: 1.4;
}
.fx-footbar-text {
  color: rgb(var(--v-theme-subtext0));
}
.fx-footbar-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: rgb(var(--v-theme-primary));
  font-weight: 600;
  text-decoration: none;
}
.fx-footbar-link:hover,
.fx-footbar-link:focus-visible {
  text-decoration: underline;
}
@media (max-width: 959px) {
  .fx-footbar.fx-footbar--docked {
    bottom: calc(82px + env(safe-area-inset-bottom, 0px));
  }
}
</style>
