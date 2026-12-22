import { defineStore } from 'pinia'
import { ref } from 'vue'

export const useUiStore = defineStore('ui', () => {
  const snackbar = ref(false)
  const message = ref('')
  const color = ref<'success' | 'error' | 'info'>('info')
  const timeout = ref(3500)

  function notify(text: string, kind: 'success' | 'error' | 'info' = 'info', duration = 3500): void {
    message.value = text
    color.value = kind
    timeout.value = duration
    snackbar.value = true
  }

  return { snackbar, message, color, timeout, notify }
})
