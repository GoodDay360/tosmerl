<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { sanitizeRedirect } from '@/router'
import { mdiLockReset, mdiLogout } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { MIN_PASSWORD_LENGTH } from '@/lib/validation'
import { useAuthStore } from '@/stores/auth'
import { useUiStore } from '@/stores/ui'
import { translateError } from '@/lib/errors'
import AppLogo from '@/components/layout/AppLogo.vue'
import LanguageMenu from '@/components/layout/LanguageMenu.vue'
import ThemeMenu from '@/components/layout/ThemeMenu.vue'

const { t } = useTypedI18n()
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const ui = useUiStore()

const currentPassword = ref('')
const newPassword = ref('')
const confirmPassword = ref('')
const loading = ref(false)
const error = ref('')

const canSubmit = computed(
  () =>
    currentPassword.value.length > 0 &&
    newPassword.value.length >= MIN_PASSWORD_LENGTH &&
    confirmPassword.value.length > 0 &&
    !loading.value,
)

async function submit(): Promise<void> {
  error.value = ''
  if (newPassword.value.length < MIN_PASSWORD_LENGTH) {
    error.value = t('auth.passwordHint')
    return
  }
  if (newPassword.value !== confirmPassword.value) {
    error.value = t('auth.passwordsMismatch')
    return
  }
  loading.value = true
  try {
    await auth.changePassword(currentPassword.value, newPassword.value)
    ui.notify(t('auth.passwordChanged'), 'success')
    await router.replace(sanitizeRedirect(route.query.redirect))
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}

async function logout(): Promise<void> {
  await auth.logout()
  await router.replace({ name: 'login' })
}
</script>

<template>
  <div class="fx-login-page position-relative min-h-screen d-flex flex-column">
    <div class="fx-hero-backdrop" aria-hidden="true" />
    <div class="fx-hero-scrim" aria-hidden="true" />
    <header class="fx-wrap d-flex align-center justify-between py-3">
      <AppLogo :height="32" />
      <div class="d-flex align-center ga-1">
        <LanguageMenu />
        <ThemeMenu />
      </div>
    </header>
    <main class="fx-wrap flex-grow-1 d-flex align-center justify-center py-6">
      <v-card class="fx-glass-strong fx-password-card w-full pa-6 pa-sm-8" elevation="0">
        <div class="d-flex flex-column ga-2 mb-5">
          <h1 class="text-h5">{{ t('auth.forcedTitle') }}</h1>
          <p class="text-body-2 text-medium-emphasis">{{ t('auth.forcedSubtitle') }}</p>
        </div>
        <v-alert v-if="error" type="error" variant="tonal" density="compact" class="mb-4">{{ error }}</v-alert>
        <form class="d-flex flex-column ga-4" @submit.prevent="submit">
          <v-text-field
            v-model="currentPassword"
            :label="t('auth.currentPassword')"
            type="password"
            autocomplete="current-password"
            :disabled="loading"
          />
          <v-text-field
            v-model="newPassword"
            :label="t('auth.newPassword')"
            type="password"
            autocomplete="new-password"
            :hint="t('auth.passwordHint')"
            persistent-hint
            :disabled="loading"
          />
          <v-text-field
            v-model="confirmPassword"
            :label="t('auth.confirmPassword')"
            type="password"
            autocomplete="new-password"
            :disabled="loading"
          />
          <v-btn
            type="submit"
            color="primary"
            size="large"
            block
            :loading="loading"
            :disabled="!canSubmit"
            :prepend-icon="mdiLockReset"
          >
            {{ loading ? t('auth.changingPassword') : t('auth.changePassword') }}
          </v-btn>
        </form>
        <v-btn variant="text" block class="mt-3" :prepend-icon="mdiLogout" @click="logout">
          {{ t('auth.logout') }}
        </v-btn>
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
}
.fx-password-card {
  max-width: 480px;
}
</style>
