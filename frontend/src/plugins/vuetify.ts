import { createVuetify } from 'vuetify'
import { aliases as mdiAliases, mdi } from 'vuetify/iconsets/mdi-svg'
import * as mdiIcons from '@mdi/js'
import { en as vuetifyEn, km as vuetifyKm } from 'vuetify/locale'
import { buildThemes, getStoredAccent, resolveInitialFlavor } from '@/theme'
import { dialogTransition } from '@/lib/motion'

const svgAliases: Record<string, string> = {
  complete: mdiIcons.mdiCheck,
  cancel: mdiIcons.mdiCloseCircle,
  close: mdiIcons.mdiClose,
  delete: mdiIcons.mdiDelete,
  clear: mdiIcons.mdiCloseCircle,
  success: mdiIcons.mdiCheckCircle,
  info: mdiIcons.mdiInformation,
  warning: mdiIcons.mdiAlert,
  error: mdiIcons.mdiAlertCircle,
  prev: mdiIcons.mdiChevronLeft,
  next: mdiIcons.mdiChevronRight,
  checkboxOn: mdiIcons.mdiCheckboxMarked,
  checkboxOff: mdiIcons.mdiCheckboxBlankOutline,
  checkboxIndeterminate: mdiIcons.mdiMinusBox,
  sortAsc: mdiIcons.mdiArrowUp,
  sortDesc: mdiIcons.mdiArrowDown,
  expand: mdiIcons.mdiChevronDown,
  collapse: mdiIcons.mdiChevronUp,
  menu: mdiIcons.mdiMenu,
  dropdown: mdiIcons.mdiChevronDown,
  search: mdiIcons.mdiMagnify,
  edit: mdiIcons.mdiPencil,
  plus: mdiIcons.mdiPlus,
  loading: mdiIcons.mdiLoading,
  first: mdiIcons.mdiPageFirst,
  last: mdiIcons.mdiPageLast,
  arrowLeft: mdiIcons.mdiChevronLeft,
  arrowRight: mdiIcons.mdiChevronRight,
  arrowUp: mdiIcons.mdiChevronUp,
  arrowDown: mdiIcons.mdiChevronDown,
  eye: mdiIcons.mdiEye,
  eyeOff: mdiIcons.mdiEyeOff,
  radioOn: mdiIcons.mdiRadioboxMarked,
  radioOff: mdiIcons.mdiRadioboxBlank,
  ratingEmpty: mdiIcons.mdiStarOutline,
  ratingFull: mdiIcons.mdiStar,
  ratingHalf: mdiIcons.mdiStarHalfFull,
  file: mdiIcons.mdiPaperclip,
  closeCircle: mdiIcons.mdiCloseCircle,
  refresh: mdiIcons.mdiRefresh,
  play: mdiIcons.mdiPlay,
  pause: mdiIcons.mdiPause,
}

function readCspNonce(): string | undefined {
  if (typeof document === 'undefined') return undefined
  const meta = document.querySelector('meta[name="csp-nonce"]')
  const content = meta?.getAttribute('content')
  if (!content || content.startsWith('__')) return undefined
  return content
}

export function createAppVuetify() {
  return createVuetify({
    theme: {
      defaultTheme: resolveInitialFlavor(),
      themes: buildThemes(getStoredAccent()),
      variations: false,
      cspNonce: readCspNonce(),
    },
    locale: {
      locale: 'en',
      fallback: 'en',
      messages: { en: vuetifyEn, km: vuetifyKm },
    },
    icons: {
      defaultSet: 'mdi',
      aliases: { ...mdiAliases, ...svgAliases },
      sets: { mdi },
    },
    defaults: {
      VBtn: { rounded: 'pill', variant: 'flat' },
      VCard: { rounded: 'xl', variant: 'flat' },
      VTextField: { variant: 'outlined', density: 'comfortable', rounded: 'lg' },
      VSelect: { variant: 'outlined', density: 'comfortable', rounded: 'lg' },
      VAutocomplete: { variant: 'outlined', density: 'comfortable', rounded: 'lg' },
      VTextarea: { variant: 'outlined', density: 'comfortable', rounded: 'lg' },
      VCombobox: { variant: 'outlined', density: 'comfortable', rounded: 'lg' },
      VChip: { rounded: 'pill' },
      VDialog: { maxWidth: 640, transition: dialogTransition },
      VSnackbar: { rounded: 'pill', location: 'bottom center' },
      VMenu: { rounded: 'lg' },
    },
  })
}
