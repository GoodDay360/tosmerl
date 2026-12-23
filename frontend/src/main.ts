import { createApp } from 'vue'
import { createPinia } from 'pinia'
import 'animate.css/animate.min.css'
import '@/styles/layers.css'
import App from './App.vue'
import router from './router'
import { appI18n } from './i18n'
import { createAppVuetify } from './plugins/vuetify'
import { registerServiceWorker } from './pwa'

const app = createApp(App)
const pinia = createPinia()
const vuetify = createAppVuetify()

app.use(pinia)
app.use(appI18n)
app.use(vuetify)
app.use(router)
app.mount('#app')
registerServiceWorker()
