import { Show } from 'solid-js'
import { useUiStore } from '@/stores/ui'

export function Snackbar() {
  const ui = useUiStore()
  return (
    <Show when={ui.snackbar}>
      <div
        class="fx-snackbar animate__animated animate__fadeInUp fx-anim-450"
        data-color={ui.color}
        role="status"
        aria-live="polite"
        onClick={() => ui.close()}
      >
        {ui.message}
      </div>
    </Show>
  )
}
