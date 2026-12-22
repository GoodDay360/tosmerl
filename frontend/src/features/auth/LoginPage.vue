<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { mdiEye, mdiEyeOff, mdiLock, mdiLogin } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { sanitizeRedirect } from '@/router'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import { translateError } from '@/lib/errors'
import { api } from '@/lib/http'
import AppLogo from '@/components/layout/AppLogo.vue'
import LanguageMenu from '@/components/layout/LanguageMenu.vue'
import ThemeMenu from '@/components/layout/ThemeMenu.vue'

const { t } = useTypedI18n()
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const prefs = usePreferencesStore()

const username = ref('')
const password = ref('')
const showPassword = ref(false)
const loading = ref(false)
const error = ref('')

interface BackdropPoster {
  title: string
  poster_url: string
}
const backdropPosters = ref<BackdropPoster[]>([])
const posterRows = computed(() => {
  const items = backdropPosters.value
  if (!items.length) return []
  const perRow = 12
  const rows: BackdropPoster[][] = []
  for (let row = 0; row < 7; row++) {
    const tiles: BackdropPoster[] = []
    for (let col = 0; col < perRow; col++) {
      tiles.push(items[(row * perRow + col) % items.length])
    }
    rows.push(tiles)
  }
  return rows
})

onMounted(async () => {
  try {
    const response = await api.get<{ items: BackdropPoster[] }>('/auth/backdrop')
    backdropPosters.value = response.items ?? []
  } catch {
    /* decorative background only */
  }
})

const canSubmit = computed(() => username.value.trim().length > 0 && password.value.length > 0 && !loading.value)

async function submit(): Promise<void> {
  error.value = ''
  if (!username.value.trim()) {
    error.value = t('auth.usernameRequired')
    return
  }
  if (!password.value) {
    error.value = t('auth.passwordRequired')
    return
  }
  loading.value = true
  try {
    const result = await auth.login(username.value.trim(), password.value)
    await prefs.hydrateFromServer(result.user.id, true)
    const redirect = sanitizeRedirect(route.query.redirect)
    if (result.must_change_password) {
      await router.replace({ name: 'change-password', query: redirect !== '/' ? { redirect } : {} })
      return
    }
    await router.replace(redirect)
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="fx-login-page position-relative min-h-screen d-flex flex-column">
    <div class="fx-login-collage" aria-hidden="true">
      <div class="fx-login-collage-grid">
        <div v-for="(row, rowIndex) in posterRows" :key="rowIndex" class="fx-login-collage-row">
          <div v-for="(poster, index) in row" :key="`${rowIndex}-${index}`" class="fx-login-poster">
            <img :src="poster.poster_url" alt="" loading="lazy" decoding="async" draggable="false" />
          </div>
        </div>
      </div>
    </div>
    <div class="fx-login-shade" aria-hidden="true" />
    <header class="fx-wrap d-flex align-center justify-between py-3">
      <AppLogo :height="36" />
      <div class="d-flex align-center ga-1">
        <LanguageMenu />
        <ThemeMenu />
      </div>
    </header>

    <main class="fx-wrap flex-grow-1 d-flex align-center justify-center py-6">
      <v-card class="fx-glass-strong fx-login-card w-full pa-6 pa-sm-8" elevation="0">
        <div class="d-flex flex-column align-center text-center ga-2 mb-6">
          <AppLogo :height="42" :khmer-only="prefs.locale === 'km'" hide-icon />
          <p class="text-body-2 text-medium-emphasis">{{ t('auth.subtitle') }}</p>
        </div>

        <v-alert v-if="error" type="error" variant="tonal" density="compact" class="mb-4">{{ error }}</v-alert>

        <form class="d-flex flex-column ga-4" @submit.prevent="submit">
          <v-text-field
            v-model="username"
            :label="t('auth.username')"
            autocomplete="email"
            :prepend-inner-icon="mdiLock"
            autofocus
            :disabled="loading"
          />
          <v-text-field
            v-model="password"
            :label="t('auth.password')"
            :type="showPassword ? 'text' : 'password'"
            autocomplete="current-password"
            :append-inner-icon="showPassword ? mdiEyeOff : mdiEye"
            :disabled="loading"
            @click:append-inner="showPassword = !showPassword"
          />
          <v-btn
            type="submit"
            color="primary"
            size="large"
            block
            :loading="loading"
            :disabled="!canSubmit"
            :prepend-icon="mdiLogin"
            class="fx-login-submit"
          >
            {{ loading ? t('auth.signingIn') : t('auth.signIn') }}
          </v-btn>
        </form>
      </v-card>
    </main>
  </div>
</template>

<style scoped>
.fx-login-page {
  position: relative;
  isolation: isolate;
  overflow: hidden;
  padding-bottom: 56px;
  background: rgb(var(--v-theme-base));
}
.fx-login-collage {
  position: absolute;
  inset: 0;
  z-index: -3;
  overflow: hidden;
  pointer-events: none;
}
.fx-login-collage-grid {
  --poster-w: clamp(118px, 10vw, 178px);
  --poster-gap: clamp(8px, 0.8vw, 14px);
  position: absolute;
  top: 50%;
  left: 50%;
  display: flex;
  flex-direction: column;
  gap: var(--poster-gap);
  width: max-content;
  transform: translate(-50%, -50%) rotate(-14deg) scale(1.08);
}
.fx-login-collage-row {
  display: flex;
  gap: var(--poster-gap);
}
.fx-login-collage-row:nth-child(even) {
  transform: translateX(calc(var(--poster-w) * -0.6));
}
.fx-login-poster {
  flex: 0 0 auto;
  width: var(--poster-w);
  aspect-ratio: 2 / 3;
  overflow: hidden;
  border-radius: 10px;
  background: rgb(var(--v-theme-surface0));
  box-shadow: 0 18px 38px rgba(var(--v-theme-crust), 0.55);
}
.fx-login-poster img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
  user-select: none;
}
.fx-login-shade {
  position: absolute;
  inset: 0;
  z-index: -2;
  pointer-events: none;
  background:
    radial-gradient(
      ellipse at 50% 50%,
      rgba(var(--v-theme-base), 0.34) 0%,
      rgba(var(--v-theme-base), 0.68) 62%,
      rgba(var(--v-theme-base), 0.9) 100%
    ),
    linear-gradient(
      to bottom,
      rgba(var(--v-theme-base), 0.78) 0%,
      rgba(var(--v-theme-base), 0.4) 26%,
      rgba(var(--v-theme-base), 0.5) 66%,
      rgba(var(--v-theme-crust), 0.96) 100%
    );
}
.fx-login-card {
  max-width: 430px;
}
.fx-login-submit {
  min-height: 48px;
}
</style>
