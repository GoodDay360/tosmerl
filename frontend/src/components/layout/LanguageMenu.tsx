import { For } from 'solid-js'
import { mdiCheck, mdiTranslate } from '@mdi/js'
import { useTypedI18n, type Locale } from '@/i18n'
import { usePreferencesStore } from '@/stores/preferences'
import { Menu, MenuContent, MenuItem, MenuLabel, MenuTrigger } from '@/components/ui'

export default function LanguageMenu() {
  const { t } = useTypedI18n()
  const prefs = usePreferencesStore()
  const options: Array<{ value: Locale; key: 'lang.en' | 'lang.km' }> = [
    { value: 'en', key: 'lang.en' },
    { value: 'km', key: 'lang.km' },
  ]
  return (
    <Menu>
      <MenuTrigger
        variant="text"
        size="small"
        icon={mdiTranslate}
        aria-label={t('nav.language')}
        title={t('nav.language')}
      />
      <MenuContent>
        <MenuLabel>{t('nav.language')}</MenuLabel>
        <For each={options}>
          {(opt) => (
            <MenuItem
              title={t(opt.key)}
              prependIcon={prefs.locale === opt.value ? mdiCheck : undefined}
              active={prefs.locale === opt.value}
              onSelect={() => prefs.setLocale(opt.value)}
            />
          )}
        </For>
      </MenuContent>
    </Menu>
  )
}
