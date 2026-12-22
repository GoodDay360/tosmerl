declare module 'aos' {
  interface AosOptions {
    disable?: boolean | 'phone' | 'tablet' | 'mobile' | (() => boolean)
    startEvent?: string
    initClassName?: string | false
    animatedClassName?: string
    useClassNames?: boolean
    disableMutationObserver?: boolean
    debounceDelay?: number
    throttleDelay?: number
    offset?: number
    delay?: number
    duration?: number
    easing?: string
    once?: boolean
    mirror?: boolean
    anchorPlacement?: string
  }
  const AOS: {
    init(options?: AosOptions): void
    refresh(hard?: boolean): void
    refreshHard(): void
    destroy(): void
  }
  export default AOS
}
