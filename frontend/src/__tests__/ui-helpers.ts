import { defineComponent, h, type Component } from 'vue'
import { mount } from '@vue/test-utils'
import { createVuetify } from 'vuetify'
import { VApp } from 'vuetify/components'
import { aliases, mdi } from 'vuetify/iconsets/mdi-svg'
import { en as vuetifyEn, km as vuetifyKm } from 'vuetify/locale'
import { createI18n } from 'vue-i18n'
import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { buildThemes, type FlavorKey } from '@/theme'
import { applyDocumentLocale, type Locale } from '@/i18n'
import en from '@/i18n/locales/en.json'
import km from '@/i18n/locales/km.json'

export function createUiContext(flavor: FlavorKey, locale: Locale) {
  localStorage.setItem('tosmerl.theme', flavor)
  localStorage.setItem('tosmerl.locale', locale)
  applyDocumentLocale(locale)
  const pinia = createPinia()
  setActivePinia(pinia)
  const themes = buildThemes()
  const vuetify = createVuetify({
    theme: { defaultTheme: flavor, themes, variations: false },
    locale: { locale, fallback: 'en', messages: { en: vuetifyEn, km: vuetifyKm } },
    icons: { defaultSet: 'mdi', aliases, sets: { mdi } },
  })
  const i18n = createI18n({
    legacy: false,
    locale,
    fallbackLocale: 'en',
    messages: { en, km },
  })
  const Dummy = defineComponent({ render: () => h('div') })
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/', name: 'home', component: Dummy },
      { path: '/title/:type/:simklId', name: 'title', component: Dummy },
      { path: '/watch/:type/:simklId', name: 'watch', component: Dummy },
      { path: '/dashboard', name: 'dashboard', component: Dummy },
      { path: '/api-access', name: 'api-access', component: Dummy },
      { path: '/docs', name: 'docs', component: Dummy },
      { path: '/admin', name: 'admin', component: Dummy },
    ],
  })
  return { pinia, vuetify, i18n, router, themes }
}

export async function mountWithVApp(
  component: Component,
  context: ReturnType<typeof createUiContext>,
  props: Record<string, unknown> = {},
  path = '/',
  extraGlobal: Record<string, unknown> = {},
) {
  await context.router.push(path)
  await context.router.isReady()
  const Host = defineComponent({
    setup() {
      return () => h(VApp, null, { default: () => h(component, props) })
    },
  })
  const wrapper = mount(Host, {
    attachTo: document.body,
    global: {
      plugins: [context.pinia, context.i18n, context.vuetify, context.router],
      ...extraGlobal,
    },
  })
  await context.router.isReady()
  return wrapper
}
