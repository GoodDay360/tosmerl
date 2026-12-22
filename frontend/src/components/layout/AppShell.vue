<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  mdiAccount,
  mdiApi,
  mdiBookshelf,
  mdiClose,
  mdiHome,
  mdiLogout,
  mdiMagnify,
  mdiMenu,
  mdiMovie,
  mdiShieldAccount,
  mdiTelevisionClassic,
  mdiViewDashboard,
} from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import AppLogo from './AppLogo.vue'
import LanguageMenu from './LanguageMenu.vue'
import ThemeMenu from './ThemeMenu.vue'
import SearchDialog from '@/features/search/SearchDialog.vue'

const { t } = useTypedI18n()
const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const prefs = usePreferencesStore()

const searchOpen = ref(false)
const mobileMenuOpen = ref(false)
const isScrolled = ref(false)

const navItems = computed(() => [
  { to: '/', label: t('nav.home'), icon: mdiHome, exact: true },
  { to: '/movies', label: t('nav.movies'), icon: mdiMovie, exact: false },
  { to: '/tv', label: t('nav.tv'), icon: mdiTelevisionClassic, exact: false },
  { to: '/anime', label: t('nav.anime'), icon: mdiBookshelf, exact: false },
])

function isActive(item: { to: string; exact: boolean }): boolean {
  if (item.exact) return route.path === item.to
  return route.path === item.to || route.path.startsWith(`${item.to}/`)
}

function onScroll(): void {
  isScrolled.value = window.scrollY > 12
}

async function logout(): Promise<void> {
  mobileMenuOpen.value = false
  await auth.logout()
  prefs.resetHydration()
  await router.push({ name: 'login' })
}

function openSearchFromMobile(): void {
  mobileMenuOpen.value = false
  searchOpen.value = true
}

onMounted(() => {
  window.addEventListener('scroll', onScroll, { passive: true })
  onScroll()
})
onBeforeUnmount(() => window.removeEventListener('scroll', onScroll))
</script>

<template>
  <div class="d-flex flex-column min-h-screen">
    <a href="#fx-main" class="fx-skip-link">{{ t('a11y.skipToContent') }}</a>
    <header class="fx-header-shell" :class="{ 'is-scrolled': isScrolled }">
      <div :class="isScrolled ? 'fx-wrap pt-2 pb-1' : ''">
        <div
          class="fx-glass fx-header-bar d-flex align-center"
          :class="isScrolled ? 'rounded-pill ga-2 px-3 px-sm-4' : 'fx-header-bar-flat'"
        >
          <div class="d-flex align-center ga-2 flex-grow-1" :class="{ 'fx-wrap': !isScrolled }">
            <RouterLink to="/" class="d-flex align-center text-decoration-none" :aria-label="t('app.logoLabel')">
              <AppLogo :height="30" />
            </RouterLink>
            <nav class="fx-desktop-nav align-center ga-1 ml-2" :aria-label="t('a11y.mainNavigation')">
              <v-btn
                v-for="item in navItems"
                :key="item.to"
                :to="item.to"
                variant="text"
                size="small"
                rounded="pill"
                :color="isActive(item) ? 'primary' : undefined"
                :class="{ 'fx-nav-active': isActive(item) }"
              >
                {{ item.label }}
              </v-btn>
            </nav>
            <v-spacer />
            <div class="fx-desktop-actions align-center ga-1">
              <v-btn
                class="fx-search-pill"
                variant="tonal"
                rounded="pill"
                size="small"
                :prepend-icon="mdiMagnify"
                @click="searchOpen = true"
              >
                {{ t('nav.search') }}
                <v-chip size="x-small" variant="outlined" class="ml-2">{{ t('search.shortcut') }}</v-chip>
              </v-btn>
              <LanguageMenu />
              <ThemeMenu />
              <v-menu location="bottom end">
                <template #activator="{ props }">
                  <v-btn
                    v-bind="props"
                    variant="tonal"
                    size="small"
                    :icon="mdiAccount"
                    :aria-label="t('a11y.openUserMenu')"
                  />
                </template>
                <v-list density="compact" min-width="220">
                  <v-list-subheader>{{ auth.user?.username ?? t('nav.account') }}</v-list-subheader>
                  <v-list-item to="/dashboard" :prepend-icon="mdiViewDashboard" :title="t('nav.dashboard')" />
                  <v-list-item to="/api-access" :prepend-icon="mdiApi" :title="t('nav.apiAccess')" />
                  <v-list-item to="/docs" :prepend-icon="mdiBookshelf" :title="t('nav.docs')" />
                  <template v-if="auth.isAdmin">
                    <v-divider class="my-1" />
                    <v-list-item to="/admin" :prepend-icon="mdiShieldAccount" :title="t('nav.admin')" />
                    <v-list-item to="/admin/api" :prepend-icon="mdiApi" :title="t('nav.adminApi')" />
                    <v-list-item to="/admin/simkl" :prepend-icon="mdiBookshelf" :title="t('nav.adminSimkl')" />
                  </template>
                  <v-divider class="my-1" />
                  <v-list-item :prepend-icon="mdiLogout" :title="t('nav.logout')" link @click="logout" />
                </v-list>
              </v-menu>
            </div>
            <v-menu v-model="mobileMenuOpen" location="bottom end" :close-on-content-click="false" offset="8">
              <template #activator="{ props }">
                <v-btn
                  v-bind="props"
                  class="fx-mobile-menu-btn"
                  variant="tonal"
                  size="small"
                  :icon="mdiMenu"
                  :aria-label="t('nav.openMenu')"
                />
              </template>
              <v-card class="fx-glass-strong fx-mobile-menu pa-2" elevation="0" width="300">
                <div class="d-flex align-center justify-space-between pl-3 pr-1 py-1">
                  <span class="text-subtitle-2 font-weight-bold">{{ auth.user?.username ?? t('nav.account') }}</span>
                  <v-btn
                    variant="text"
                    size="small"
                    :icon="mdiClose"
                    :aria-label="t('nav.closeMenu')"
                    @click="mobileMenuOpen = false"
                  />
                </div>
                <v-btn
                  block
                  variant="tonal"
                  rounded="pill"
                  size="small"
                  :prepend-icon="mdiMagnify"
                  class="mb-2"
                  @click="openSearchFromMobile"
                >
                  {{ t('nav.search') }}
                  <v-chip size="x-small" variant="outlined" class="ml-2">{{ t('search.shortcut') }}</v-chip>
                </v-btn>
                <v-list density="comfortable" bg-color="transparent" nav class="py-0">
                  <v-list-item
                    v-for="item in navItems"
                    :key="item.to"
                    :to="item.to"
                    :prepend-icon="item.icon"
                    :title="item.label"
                    :active="isActive(item)"
                    color="primary"
                    @click="mobileMenuOpen = false"
                  />
                </v-list>
                <v-divider class="my-1" />
                <v-list density="comfortable" bg-color="transparent" nav class="py-0">
                  <v-list-item
                    to="/dashboard"
                    :prepend-icon="mdiViewDashboard"
                    :title="t('nav.dashboard')"
                    @click="mobileMenuOpen = false"
                  />
                  <v-list-item
                    to="/api-access"
                    :prepend-icon="mdiApi"
                    :title="t('nav.apiAccess')"
                    @click="mobileMenuOpen = false"
                  />
                  <v-list-item
                    to="/docs"
                    :prepend-icon="mdiBookshelf"
                    :title="t('nav.docs')"
                    @click="mobileMenuOpen = false"
                  />
                  <template v-if="auth.isAdmin">
                    <v-list-item
                      to="/admin"
                      :prepend-icon="mdiShieldAccount"
                      :title="t('nav.admin')"
                      @click="mobileMenuOpen = false"
                    />
                    <v-list-item
                      to="/admin/api"
                      :prepend-icon="mdiApi"
                      :title="t('nav.adminApi')"
                      @click="mobileMenuOpen = false"
                    />
                    <v-list-item
                      to="/admin/simkl"
                      :prepend-icon="mdiBookshelf"
                      :title="t('nav.adminSimkl')"
                      @click="mobileMenuOpen = false"
                    />
                  </template>
                </v-list>
                <v-divider class="my-1" />
                <div class="d-flex align-center justify-space-between px-3 py-1">
                  <span class="text-caption text-medium-emphasis">{{ t('nav.theme') }} · {{ t('nav.language') }}</span>
                  <div class="d-flex align-center ga-1">
                    <LanguageMenu />
                    <ThemeMenu />
                  </div>
                </div>
                <v-divider class="my-1" />
                <v-list density="comfortable" bg-color="transparent" nav class="py-0">
                  <v-list-item :prepend-icon="mdiLogout" :title="t('nav.logout')" link @click="logout" />
                </v-list>
              </v-card>
            </v-menu>
          </div>
        </div>
      </div>
    </header>

    <main id="fx-main" class="flex-grow-1 pb-10">
      <slot />
    </main>

    <nav class="fx-mobile-dock md:hidden fx-glass" :aria-label="t('a11y.mobileNavigation')">
      <v-btn
        v-for="item in navItems"
        :key="item.to"
        :to="item.to"
        variant="text"
        class="fx-dock-item flex-grow-1"
        :class="{ 'fx-dock-active': isActive(item) }"
        :aria-label="item.label"
      >
        <span class="fx-dock-inner d-flex flex-column align-center ga-1">
          <v-icon :icon="item.icon" size="20" />
          <span class="text-caption">{{ item.label }}</span>
        </span>
      </v-btn>
      <v-btn
        variant="text"
        class="fx-dock-item flex-grow-1"
        :aria-label="t('search.openSearch')"
        @click="searchOpen = true"
      >
        <span class="fx-dock-inner d-flex flex-column align-center ga-1">
          <v-icon :icon="mdiMagnify" size="20" />
          <span class="text-caption">{{ t('nav.search') }}</span>
        </span>
      </v-btn>
    </nav>

    <SearchDialog v-model="searchOpen" />
  </div>
</template>

<style scoped>
.fx-skip-link {
  position: fixed;
  left: 12px;
  top: -60px;
  z-index: 100;
  padding: 10px 14px;
  border-radius: 999px;
  background: rgb(var(--v-theme-primary));
  color: rgb(var(--v-theme-on-primary));
  text-decoration: none;
  font-weight: 700;
  transition: top 0.15s ease;
}
.fx-skip-link:focus {
  top: 10px;
}
.fx-desktop-nav,
.fx-desktop-actions {
  display: flex;
  align-items: center;
}
.fx-mobile-menu-btn {
  display: none !important;
}
@media (max-width: 959px) {
  .fx-desktop-nav,
  .fx-desktop-actions {
    display: none !important;
  }
  .fx-mobile-menu-btn {
    display: inline-flex !important;
  }
}
.fx-mobile-menu {
  width: min(300px, calc(100vw - 24px)) !important;
  max-height: min(78dvh, 640px);
  overflow-y: auto;
  border-radius: 16px;
}
.fx-header-bar {
  min-height: 56px;
  transition:
    min-height 0.25s ease,
    border-radius 0.25s ease,
    background-color 0.25s ease;
}
.fx-header-bar-flat {
  min-height: 64px;
  border-top: 0;
  border-right: 0;
  border-left: 0;
  border-radius: 0;
  background: rgba(var(--v-theme-mantle), 0.88);
  box-shadow: none;
}
.fx-nav-active {
  background: rgba(var(--v-theme-primary), 0.12);
}
.fx-search-pill {
  min-width: 160px;
  justify-content: flex-start;
}
.fx-mobile-dock {
  position: fixed;
  left: 10px;
  right: 10px;
  bottom: calc(10px + env(safe-area-inset-bottom, 0px));
  z-index: 45;
  display: flex;
  align-items: stretch;
  border-radius: 22px;
  padding: 6px;
  min-height: 62px;
}
@media (min-width: 960px) {
  .fx-mobile-dock {
    display: none !important;
  }
}
.fx-dock-item {
  color: rgb(var(--v-theme-subtext0));
  background: transparent;
  border-radius: 16px;
  padding: 6px 4px;
  min-width: 0;
  min-height: 48px;
}
.fx-dock-item :deep(.v-btn__content) {
  flex-direction: column;
  gap: 2px;
  line-height: 1.15;
}
.fx-dock-active {
  color: rgb(var(--v-theme-primary));
  background: rgba(var(--v-theme-primary), 0.12);
}
@media (max-width: 959px) {
  main {
    padding-bottom: 160px;
  }
}
@media (min-width: 960px) {
  main {
    padding-bottom: 64px;
  }
}
</style>
