import { splitProps, type JSX } from 'solid-js'
import {
  mdiAlertCircle,
  mdiCheckboxBlankOutline,
  mdiCheckboxMarked,
  mdiCheckCircle,
  mdiCheck,
  mdiChevronDown,
  mdiChevronLeft,
  mdiChevronRight,
  mdiClose,
  mdiCloseCircle,
  mdiDelete,
  mdiEye,
  mdiEyeOff,
  mdiLoading,
  mdiMagnify,
  mdiMenu,
  mdiMinusBox,
  mdiPageFirst,
  mdiPageLast,
  mdiPause,
  mdiPlay,
  mdiPlus,
  mdiAlert,
  mdiInformation,
} from '@mdi/js'

const ALIASES: Record<string, string> = {
  $complete: mdiCheck,
  $cancel: mdiCloseCircle,
  $close: mdiClose,
  $delete: mdiDelete,
  $clear: mdiCloseCircle,
  $success: mdiCheckCircle,
  $info: mdiInformation,
  $warning: mdiAlert,
  $error: mdiAlertCircle,
  $prev: mdiChevronLeft,
  $next: mdiChevronRight,
  $checkboxOn: mdiCheckboxMarked,
  $checkboxOff: mdiCheckboxBlankOutline,
  $checkboxIndeterminate: mdiMinusBox,
  $expand: mdiChevronDown,
  $menu: mdiMenu,
  $dropdown: mdiChevronDown,
  $search: mdiMagnify,
  $edit: mdiPlus,
  $plus: mdiPlus,
  $loading: mdiLoading,
  $first: mdiPageFirst,
  $last: mdiPageLast,
  $arrowLeft: mdiChevronLeft,
  $arrowRight: mdiChevronRight,
  $arrowUp: mdiChevronDown,
  $arrowDown: mdiChevronDown,
  $eye: mdiEye,
  $eyeOff: mdiEyeOff,
  $play: mdiPlay,
  $pause: mdiPause,
  $refresh: mdiLoading,
}

export function resolveIcon(icon: string): string {
  return ALIASES[icon] ?? icon
}

export interface IconProps extends Omit<JSX.SvgSVGAttributes<SVGSVGElement>, 'children'> {
  icon: string
  size?: number | string
  color?: string
  class?: string
}

export function Icon(props: IconProps) {
  const [local, rest] = splitProps(props, ['icon', 'size', 'color', 'class', 'aria-label'])
  const px = () => {
    if (typeof local.size === 'number') return `${local.size}px`
    if (typeof local.size === 'string') return /^\d+$/.test(local.size) ? `${local.size}px` : local.size
    return '1em'
  }
  return (
    <svg
      {...rest}
      class={`fx-icon${local.color ? ` text-${local.color}` : ''}${local.class ? ` ${local.class}` : ''}`}
      viewBox="0 0 24 24"
      width={px()}
      height={px()}
      role={local['aria-label'] ? 'img' : undefined}
      aria-label={local['aria-label']}
      aria-hidden={local['aria-label'] ? undefined : 'true'}
    >
      <path d={resolveIcon(local.icon)} fill="currentColor" />
    </svg>
  )
}
