import type AosType from 'aos'

type AosModule = typeof AosType

export interface StoredAosElement {
  el: Element
  value: string
}

let AOS: AosModule | null = null
let initialized = false
let active = false
let loading = false
let mediaQuery: MediaQueryList | null = null
let storedElements: StoredAosElement[] = []

export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || !window.matchMedia) return false
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches
}

function applyAosReady(ready: boolean): void {
  if (typeof document === 'undefined') return
  document.documentElement.classList.toggle('aos-ready', ready)
}

export function stripAosElements(root: ParentNode = document): StoredAosElement[] {
  const stripped: StoredAosElement[] = []
  root.querySelectorAll('[data-aos]').forEach((el) => {
    const value = el.getAttribute('data-aos') ?? ''
    const classes = value.split(/\s+/).filter(Boolean)
    el.classList.remove('animate__animated', 'aos-animate', 'aos-init', ...classes)
    if (value) {
      stripped.push({ el, value })
      el.removeAttribute('data-aos')
    }
  })
  root.querySelectorAll('.animate__animated').forEach((el) => el.classList.remove('animate__animated'))
  return stripped
}

export function restoreAosElements(entries: StoredAosElement[]): void {
  for (const { el, value } of entries) {
    if (!el.hasAttribute('data-aos')) el.setAttribute('data-aos', value)
  }
}

export function teardownAos(): void {
  applyAosReady(false)
  if (typeof document !== 'undefined') {
    const newlyStripped = stripAosElements(document)
    if (newlyStripped.length) {
      const existing = new Map(storedElements.map((entry) => [entry.el, entry.value]))
      for (const entry of newlyStripped) existing.set(entry.el, entry.value)
      storedElements = [...existing.entries()].map(([el, value]) => ({ el, value }))
    }
  }
  if (AOS) {
    try {
      AOS.refreshHard()
    } catch {
      /* AOS may be mid-init */
    }
  }
  active = false
}

export function destroyAos(): void {
  teardownAos()
}

export async function initAos(): Promise<void> {
  if (typeof window === 'undefined') return
  if (!mediaQuery && window.matchMedia) {
    mediaQuery = window.matchMedia('(prefers-reduced-motion: reduce)')
    mediaQuery.addEventListener('change', () => {
      if (mediaQuery?.matches) teardownAos()
      else void initAos()
    })
  }
  if (prefersReducedMotion()) {
    teardownAos()
    return
  }
  if (active || loading) return
  loading = true
  try {
    if (!AOS) {
      const module = await import('aos')
      AOS = module.default
      AOS.init({
        useClassNames: true,
        initClassName: false,
        animatedClassName: 'animate__animated',
        once: true,
        duration: 450,
        offset: 80,
        delay: 0,
        easing: 'ease-out-cubic',
        disableMutationObserver: false,
      })
      initialized = true
    } else {
      restoreAosElements(storedElements)
      storedElements = []
      AOS.refreshHard()
    }
    active = true
    applyAosReady(true)
  } catch {
    AOS = null
    initialized = false
    active = false
    applyAosReady(false)
  } finally {
    loading = false
  }
}

export function refreshAos(hard = false): void {
  if (!initialized || !active || !AOS || prefersReducedMotion()) return
  try {
    if (hard) AOS.refreshHard()
    else AOS.refresh()
  } catch {
    /* keep content visible */
  }
}
