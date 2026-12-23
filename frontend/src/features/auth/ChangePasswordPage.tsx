import { Show, createMemo, createSignal } from 'solid-js'
import { useLocation, useNavigate } from '@solidjs/router'
import { mdiLockReset, mdiLogout } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { sanitizeRedirect } from '@/router'
import { MIN_PASSWORD_LENGTH } from '@/lib/validation'
import { useAuthStore } from '@/stores/auth'
import { useUiStore } from '@/stores/ui'
import { translateError } from '@/lib/errors'
import AppLogo from '@/components/layout/AppLogo'
import LanguageMenu from '@/components/layout/LanguageMenu'
import ThemeMenu from '@/components/layout/ThemeMenu'
import { Alert, Button, Card, TextField } from '@/components/ui'
import './ChangePasswordPage.css'

export default function ChangePasswordPage() {
  const { t } = useTypedI18n()
  const location = useLocation()
  const navigate = useNavigate()
  const auth = useAuthStore()
  const ui = useUiStore()

  const [currentPassword, setCurrentPassword] = createSignal('')
  const [newPassword, setNewPassword] = createSignal('')
  const [confirmPassword, setConfirmPassword] = createSignal('')
  const [loading, setLoading] = createSignal(false)
  const [error, setError] = createSignal('')

  const canSubmit = createMemo(
    () =>
      currentPassword().length > 0 &&
      newPassword().length >= MIN_PASSWORD_LENGTH &&
      confirmPassword().length > 0 &&
      !loading(),
  )

  async function submit(): Promise<void> {
    setError('')
    if (newPassword().length < MIN_PASSWORD_LENGTH) {
      setError(t('auth.passwordHint'))
      return
    }
    if (newPassword() !== confirmPassword()) {
      setError(t('auth.passwordsMismatch'))
      return
    }
    setLoading(true)
    try {
      await auth.changePassword(currentPassword(), newPassword())
      ui.notify(t('auth.passwordChanged'), 'success')
      navigate(sanitizeRedirect(location.query.redirect), { replace: true })
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  async function logout(): Promise<void> {
    await auth.logout()
    navigate('/login', { replace: true })
  }

  return (
    <div class="fx-login-page position-relative min-h-screen d-flex flex-column">
      <div class="fx-hero-backdrop" aria-hidden="true" />
      <div class="fx-hero-scrim" aria-hidden="true" />
      <header class="fx-wrap d-flex align-center justify-between py-3">
        <AppLogo height={32} />
        <div class="d-flex align-center ga-1">
          <LanguageMenu />
          <ThemeMenu />
        </div>
      </header>
      <main class="fx-wrap flex-grow-1 d-flex align-center justify-center py-6">
        <Card class="fx-glass-strong fx-password-card w-full pa-6 pa-sm-8" disableRipple>
          <div class="d-flex flex-column ga-2 mb-5">
            <h1 class="text-h5">{t('auth.forcedTitle')}</h1>
            <p class="text-body-2 text-medium-emphasis">{t('auth.forcedSubtitle')}</p>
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
              value={currentPassword()}
              onValueChange={setCurrentPassword}
              label={t('auth.currentPassword')}
              type="password"
              autocomplete="current-password"
              disabled={loading()}
            />
            <TextField
              value={newPassword()}
              onValueChange={setNewPassword}
              label={t('auth.newPassword')}
              type="password"
              autocomplete="new-password"
              hint={t('auth.passwordHint')}
              persistentHint
              disabled={loading()}
            />
            <TextField
              value={confirmPassword()}
              onValueChange={setConfirmPassword}
              label={t('auth.confirmPassword')}
              type="password"
              autocomplete="new-password"
              disabled={loading()}
            />
            <Button
              type="submit"
              color="primary"
              size="large"
              block
              loading={loading()}
              disabled={!canSubmit()}
              prependIcon={mdiLockReset}
            >
              {loading() ? t('auth.changingPassword') : t('auth.changePassword')}
            </Button>
          </form>
          <Button variant="text" block class="mt-3" prependIcon={mdiLogout} onClick={() => void logout()}>
            {t('auth.logout')}
          </Button>
        </Card>
      </main>
    </div>
  )
}
