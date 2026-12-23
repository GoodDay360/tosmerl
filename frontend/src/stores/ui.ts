import { createStore } from 'solid-js/store'

export type SnackbarKind = 'success' | 'error' | 'info'

interface UiState {
  snackbar: boolean
  message: string
  color: SnackbarKind
  timeout: number
}

const [state, setState] = createStore<UiState>({
  snackbar: false,
  message: '',
  color: 'info',
  timeout: 3500,
})

let timer: ReturnType<typeof setTimeout> | null = null

function clearTimer(): void {
  if (timer) clearTimeout(timer)
  timer = null
}

const uiStore = {
  get snackbar() {
    return state.snackbar
  },
  get message() {
    return state.message
  },
  get color() {
    return state.color
  },
  get timeout() {
    return state.timeout
  },
  notify(text: string, kind: SnackbarKind = 'info', duration = 3500): void {
    clearTimer()
    setState({ snackbar: true, message: text, color: kind, timeout: duration })
    timer = setTimeout(() => {
      setState('snackbar', false)
      timer = null
    }, duration)
  },
  close(): void {
    clearTimer()
    setState('snackbar', false)
  },
  reset(): void {
    clearTimer()
    setState({ snackbar: false, message: '', color: 'info', timeout: 3500 })
  },
}

export function useUiStore() {
  return uiStore
}
