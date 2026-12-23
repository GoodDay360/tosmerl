import { createEffect, createSignal, on, onCleanup, onMount } from 'solid-js'
import { useLocation } from '@solidjs/router'
import { mdiGithub } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { matchRouteMeta } from '@/router'
import { Icon } from '@/components/ui'
import './SiteFootbar.css'

export default function SiteFootbar() {
  const { t } = useTypedI18n()
  const location = useLocation()
  const [visible, setVisible] = createSignal(false)
  let resizeObserver: ResizeObserver | null = null

  function updateVisibility(): void {
    const doc = document.documentElement
    const remaining = doc.scrollHeight - window.innerHeight - window.scrollY
    setVisible(remaining <= 4)
  }

  onMount(() => {
    window.addEventListener('scroll', updateVisibility, { passive: true })
    window.addEventListener('resize', updateVisibility)
    if (typeof window.ResizeObserver !== 'undefined') {
      resizeObserver = new window.ResizeObserver(updateVisibility)
      resizeObserver.observe(document.body)
    }
    updateVisibility()
  })

  onCleanup(() => {
    window.removeEventListener('scroll', updateVisibility)
    window.removeEventListener('resize', updateVisibility)
    resizeObserver?.disconnect()
  })

  createEffect(
    on(
      () => location.pathname + location.search,
      () => {
        updateVisibility()
        window.setTimeout(updateVisibility, 250)
      },
    ),
  )

  const docked = () => matchRouteMeta(location.pathname).meta.bare !== true

  return (
    <footer
      class="fx-footbar"
      classList={{ 'is-visible': visible(), 'fx-footbar--docked': docked() }}
      aria-hidden={!visible()}
    >
      <div class="fx-wrap fx-footbar-inner d-flex flex-wrap align-center justify-space-between ga-2 py-2">
        <span class="fx-footbar-text">
          {t('footer.createdBy')}{' '}
          <a
            class="fx-footbar-link"
            href="https://github.com/GoodDay360"
            target="_blank"
            rel="noopener noreferrer"
            tabindex={visible() ? 0 : -1}
          >
            @GoodDay360
          </a>
        </span>
        <a
          class="fx-footbar-link fx-footbar-source"
          href="https://github.com/GoodDay360/tosmerl"
          target="_blank"
          rel="noopener noreferrer"
          tabindex={visible() ? 0 : -1}
        >
          <Icon icon={mdiGithub} size={16} />
          {t('footer.source')}
        </a>
      </div>
    </footer>
  )
}
