export interface ProgressCircularProps {
  indeterminate?: boolean
  size?: number | string
  color?: string
  class?: string
  ariaLabel?: string
}

export function ProgressCircular(props: ProgressCircularProps) {
  const px = () => {
    if (typeof props.size === 'number') return props.size
    if (typeof props.size === 'string' && /^\d+$/.test(props.size)) return Number(props.size)
    return 36
  }
  return (
    <span
      class={`fx-progress-circular${props.color ? ` text-${props.color}` : ''}${props.class ? ` ${props.class}` : ''}`}
      role="progressbar"
      aria-label={props.ariaLabel ?? 'Loading'}
    >
      <svg viewBox="0 0 24 24" width={px()} height={px()} fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-opacity="0.25" stroke-width="2.5" />
        <path d="M21 12a9 9 0 0 0-9-9" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
      </svg>
    </span>
  )
}
