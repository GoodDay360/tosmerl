import { For, Show, createMemo, createSignal, onCleanup, onMount, type ParentProps } from 'solid-js'
import { A, useLocation, useNavigate } from '@solidjs/router'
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
import { Button, Chip, Icon, Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from '@/components/ui'
import AppLogo from './AppLogo'
import LanguageMenu from './LanguageMenu'
import ThemeMenu from './ThemeMenu'
import SearchDialog from '@/features/search/SearchDialog'
import './AppShell.css'

export default function AppShell(props: ParentProps) {
  const { t } = useTypedI18n()
  const location = useLocation()
  const navigate = useNavigate()
  const auth = useAuthStore()
  const prefs = usePreferencesStore()

  const [searchOpen, setSearchOpen] = createSignal(false)
  const [mobileMenuOpen, setMobileMenuOpen] = createSignal(false)
  const [isScrolled, setIsScrolled] = createSignal(false)

  const pathname = () => location.pathname.replace(/\/+$/, '') || '/'
  const navItems = createMemo(() => [
    { to: '/', label: t('nav.home'), icon: mdiHome, exact: true },
    { to: '/movies', label: t('nav.movies'), icon: mdiMovie, exact: false },
    { to: '/tv', label: t('nav.tv'), icon: mdiTelevisionClassic, exact: false },
    { to: '/anime', label: t('nav.anime'), icon: mdiBookshelf, exact: false },
  ])

  function isActive(item: { to: string; exact: boolean }): boolean {
    if (item.exact) return pathname() === item.to
    return pathname() === item.to || pathname().startsWith(`${item.to}/`)
  }

  function onScroll(): void {
    setIsScrolled(window.scrollY > 12)
  }

  async function logout(): Promise<void> {
    setMobileMenuOpen(false)
    await auth.logout()
    prefs.resetHydration()
    navigate('/login')
  }

  function openSearchFromMobile(): void {
    setMobileMenuOpen(false)
    setSearchOpen(true)
  }

  onMount(() => {
    window.addEventListener('scroll', onScroll, { passive: true })
    onScroll()
  })
  onCleanup(() => window.removeEventListener('scroll', onScroll))

  return (
    <div class="d-flex flex-column min-h-screen">
      <a href="#fx-main" class="fx-skip-link">
        {t('a11y.skipToContent')}
      </a>
      <header class="fx-header-shell" classList={{ 'is-scrolled': isScrolled() }}>
        <div class={isScrolled() ? 'fx-wrap pt-2 pb-1' : ''}>
          <div
            class={`fx-glass fx-header-bar d-flex align-center ${
              isScrolled() ? 'rounded-pill ga-2 px-3 px-sm-4' : 'fx-header-bar-flat'
            }`}
          >
            <div class={`d-flex align-center ga-2 flex-grow-1 ${isScrolled() ? '' : 'fx-wrap'}`}>
              <A href="/" class="d-flex align-center text-decoration-none" aria-label={t('app.logoLabel')}>
                <AppLogo height={30} />
              </A>
              <nav class="fx-desktop-nav align-center ga-1 ml-2" aria-label={t('a11y.mainNavigation')}>
                <For each={navItems()}>
                  {(item) => (
                    <Button
                      to={item.to}
                      variant="text"
                      size="small"
                      rounded="pill"
                      color={isActive(item) ? 'primary' : undefined}
                      class={isActive(item) ? 'fx-nav-active' : ''}
                    >
                      {item.label}
                    </Button>
                  )}
                </For>
              </nav>
              <div class="flex-grow-1" />
              <div class="fx-desktop-actions align-center ga-1">
                <Button
                  class="fx-search-pill"
                  variant="tonal"
                  rounded="pill"
                  size="small"
                  prependIcon={mdiMagnify}
                  onClick={() => setSearchOpen(true)}
                >
                  {t('nav.search')}
                  <Chip size="x-small" variant="outlined" class="ml-2">
                    {t('search.shortcut')}
                  </Chip>
                </Button>
                <LanguageMenu />
                <ThemeMenu />
                <Menu>
                  <MenuTrigger variant="tonal" size="small" icon={mdiAccount} aria-label={t('a11y.openUserMenu')} />
                  <MenuContent class="fx-user-menu">
                    <MenuLabel>{auth.user?.username ?? t('nav.account')}</MenuLabel>
                    <MenuItem to="/dashboard" prependIcon={mdiViewDashboard} title={t('nav.dashboard')} />
                    <MenuItem to="/api-access" prependIcon={mdiApi} title={t('nav.apiAccess')} />
                    <MenuItem to="/docs" prependIcon={mdiBookshelf} title={t('nav.docs')} />
                    <Show when={auth.isAdmin}>
                      <MenuSeparator />
                      <MenuItem to="/admin" prependIcon={mdiShieldAccount} title={t('nav.admin')} />
                      <MenuItem to="/admin/api" prependIcon={mdiApi} title={t('nav.adminApi')} />
                      <MenuItem to="/admin/simkl" prependIcon={mdiBookshelf} title={t('nav.adminSimkl')} />
                    </Show>
                    <MenuSeparator />
                    <MenuItem prependIcon={mdiLogout} title={t('nav.logout')} onSelect={() => void logout()} />
                  </MenuContent>
                </Menu>
              </div>
              <Menu open={mobileMenuOpen()} onOpenChange={setMobileMenuOpen}>
                <MenuTrigger
                  class="fx-mobile-menu-btn"
                  variant="tonal"
                  size="small"
                  icon={mdiMenu}
                  aria-label={t('nav.openMenu')}
                />
                <MenuContent class="fx-mobile-menu fx-glass-strong pa-2">
                  <div class="d-flex align-center justify-space-between pl-3 pr-1 py-1">
                    <span class="text-subtitle-2 font-weight-bold">{auth.user?.username ?? t('nav.account')}</span>
                    <Button
                      variant="text"
                      size="small"
                      icon={mdiClose}
                      aria-label={t('nav.closeMenu')}
                      onClick={() => setMobileMenuOpen(false)}
                    />
                  </div>
                  <Button
                    block
                    variant="tonal"
                    rounded="pill"
                    size="small"
                    prependIcon={mdiMagnify}
                    class="mb-2"
                    onClick={openSearchFromMobile}
                  >
                    {t('nav.search')}
                    <Chip size="x-small" variant="outlined" class="ml-2">
                      {t('search.shortcut')}
                    </Chip>
                  </Button>
                  <div class="fx-list py-0">
                    <For each={navItems()}>
                      {(item) => (
                        <MenuItem
                          to={item.to}
                          prependIcon={item.icon}
                          title={item.label}
                          active={isActive(item)}
                          onSelect={() => setMobileMenuOpen(false)}
                        />
                      )}
                    </For>
                  </div>
                  <MenuSeparator />
                  <div class="fx-list py-0">
                    <MenuItem
                      to="/dashboard"
                      prependIcon={mdiViewDashboard}
                      title={t('nav.dashboard')}
                      onSelect={() => setMobileMenuOpen(false)}
                    />
                    <MenuItem
                      to="/api-access"
                      prependIcon={mdiApi}
                      title={t('nav.apiAccess')}
                      onSelect={() => setMobileMenuOpen(false)}
                    />
                    <MenuItem
                      to="/docs"
                      prependIcon={mdiBookshelf}
                      title={t('nav.docs')}
                      onSelect={() => setMobileMenuOpen(false)}
                    />
                    <Show when={auth.isAdmin}>
                      <MenuItem
                        to="/admin"
                        prependIcon={mdiShieldAccount}
                        title={t('nav.admin')}
                        onSelect={() => setMobileMenuOpen(false)}
                      />
                      <MenuItem
                        to="/admin/api"
                        prependIcon={mdiApi}
                        title={t('nav.adminApi')}
                        onSelect={() => setMobileMenuOpen(false)}
                      />
                      <MenuItem
                        to="/admin/simkl"
                        prependIcon={mdiBookshelf}
                        title={t('nav.adminSimkl')}
                        onSelect={() => setMobileMenuOpen(false)}
                      />
                    </Show>
                  </div>
                  <MenuSeparator />
                  <div class="d-flex align-center justify-space-between px-3 py-1">
                    <span class="text-caption text-medium-emphasis">
                      {t('nav.theme')} · {t('nav.language')}
                    </span>
                    <div class="d-flex align-center ga-1">
                      <LanguageMenu />
                      <ThemeMenu />
                    </div>
                  </div>
                  <MenuSeparator />
                  <MenuItem prependIcon={mdiLogout} title={t('nav.logout')} onSelect={() => void logout()} />
                </MenuContent>
              </Menu>
            </div>
          </div>
        </div>
      </header>

      <main id="fx-main" class="fx-shell-main flex-grow-1 pb-10">
        {props.children}
      </main>

      <nav class="fx-mobile-dock md:hidden fx-glass" aria-label={t('a11y.mobileNavigation')}>
        <For each={navItems()}>
          {(item) => (
            <Button
              to={item.to}
              variant="text"
              class={`fx-dock-item flex-grow-1${isActive(item) ? ' fx-dock-active' : ''}`}
              aria-label={item.label}
            >
              <span class="fx-dock-inner d-flex flex-column align-center ga-1">
                <Icon icon={item.icon} size={20} />
                <span class="text-caption">{item.label}</span>
              </span>
            </Button>
          )}
        </For>
        <Button
          variant="text"
          class="fx-dock-item flex-grow-1"
          aria-label={t('search.openSearch')}
          onClick={() => setSearchOpen(true)}
        >
          <span class="fx-dock-inner d-flex flex-column align-center ga-1">
            <Icon icon={mdiMagnify} size={20} />
            <span class="text-caption">{t('nav.search')}</span>
          </span>
        </Button>
      </nav>

      <SearchDialog open={searchOpen()} onOpenChange={setSearchOpen} />
    </div>
  )
}
