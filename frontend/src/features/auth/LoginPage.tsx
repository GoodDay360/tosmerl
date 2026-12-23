import { For, Show, createMemo, createSignal, onMount } from 'solid-js'
import { useLocation, useNavigate } from '@solidjs/router'
import { mdiEye, mdiEyeOff, mdiLock, mdiLogin } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { sanitizeRedirect } from '@/router'
import { useAuthStore } from '@/stores/auth'
import { usePreferencesStore } from '@/stores/preferences'
import { translateError } from '@/lib/errors'
import { api } from '@/lib/http'
import AppLogo from '@/components/layout/AppLogo'
import LanguageMenu from '@/components/layout/LanguageMenu'
import ThemeMenu from '@/components/layout/ThemeMenu'
import { Alert, Button, Card, TextField } from '@/components/ui'
import './LoginPage.css'

interface BackdropPoster {
  title: string
  poster_url: string
}

export default function LoginPage() {
  const { t } = useTypedI18n()
  const location = useLocation()
  const navigate = useNavigate()
  const auth = useAuthStore()
  const prefs = usePreferencesStore()

  const [username, setUsername] = createSignal('')
  const [password, setPassword] = createSignal('')
  const [showPassword, setShowPassword] = createSignal(false)
  const [loading, setLoading] = createSignal(false)
  const [error, setError] = createSignal('')

  const [backdropPosters, setBackdropPosters] = createSignal<BackdropPoster[]>([])
  const posterRows = createMemo(() => {
    const items = backdropPosters()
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

  onMount(async () => {
    try {
      const response = await api.get<{ items: BackdropPoster[] }>('/auth/backdrop')
      setBackdropPosters(response.items ?? [])
    } catch {
      /* decorative background only */
    }
  })

  const canSubmit = createMemo(() => username().trim().length > 0 && password().length > 0 && !loading())

  async function submit(): Promise<void> {
    setError('')
    if (!username().trim()) {
      setError(t('auth.usernameRequired'))
      return
    }
    if (!password()) {
      setError(t('auth.passwordRequired'))
      return
    }
    setLoading(true)
    try {
      const result = await auth.login(username().trim(), password())
      await prefs.hydrateFromServer(result.user.id, true)
      const redirect = sanitizeRedirect(location.query.redirect)
      if (result.must_change_password) {
        const search = redirect !== '/' ? `?${new URLSearchParams({ redirect }).toString()}` : ''
        navigate(`/change-password${search}`, { replace: true })
        return
      }
      navigate(redirect, { replace: true })
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  return (
    <div class="fx-login-page position-relative min-h-screen d-flex flex-column">
      <div class="fx-login-collage" aria-hidden="true">
        <div class="fx-login-collage-grid">
          <For each={posterRows()}>
            {(row) => (
              <div class="fx-login-collage-row">
                <For each={row}>
                  {(poster) => (
                    <div class="fx-login-poster">
                      <img src={poster.poster_url} alt="" loading="lazy" decoding="async" draggable={false} />
                    </div>
                  )}
                </For>
              </div>
            )}
          </For>
        </div>
      </div>
      <div class="fx-login-shade" aria-hidden="true" />
      <header class="fx-wrap d-flex align-center justify-between py-3">
        <AppLogo height={36} />
        <div class="d-flex align-center ga-1">
          <LanguageMenu />
          <ThemeMenu />
        </div>
      </header>

      <main class="fx-wrap flex-grow-1 d-flex align-center justify-center py-6">
        <Card class="fx-glass-strong fx-login-card w-full pa-6 pa-sm-8" disableRipple>
          <div class="d-flex flex-column align-center text-center ga-2 mb-6">
            <AppLogo height={42} khmerOnly={prefs.locale === 'km'} hideIcon />
            <p class="text-body-2 text-medium-emphasis">{t('auth.subtitle')}</p>
          </div>

          <Show when={error()}>
            <Alert type="error" variant="tonal" density="compact" class="mb-4">
              {error()}
            </Alert>
          </Show>

          <form
            class="d-flex flex-column ga-4"
            onSubmit={(event) => {
              event.preventDefault()
              void submit()
            }}
          >
            <TextField
              value={username()}
              onValueChange={setUsername}
              label={t('auth.username')}
              autocomplete="email"
              prependInnerIcon={mdiLock}
              autofocus
              disabled={loading()}
            />
            <TextField
              value={password()}
              onValueChange={setPassword}
              label={t('auth.password')}
              type={showPassword() ? 'text' : 'password'}
              autocomplete="current-password"
              appendInnerIcon={showPassword() ? mdiEyeOff : mdiEye}
              disabled={loading()}
              onAppendClick={() => setShowPassword((value) => !value)}
            />
            <Button
              type="submit"
              color="primary"
              size="large"
              block
              loading={loading()}
              disabled={!canSubmit()}
              prependIcon={mdiLogin}
              class="fx-login-submit"
            >
              {loading() ? t('auth.signingIn') : t('auth.signIn')}
            </Button>
          </form>
        </Card>
      </main>
    </div>
  )
}
