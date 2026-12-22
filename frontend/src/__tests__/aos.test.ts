import { beforeEach, describe, expect, it, vi } from 'vitest'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const aosMock = vi.hoisted(() => ({
  init: vi.fn(),
  refresh: vi.fn(),
  refreshHard: vi.fn(),
}))
vi.mock('aos', () => ({ default: aosMock }))

import { initAos, prefersReducedMotion, restoreAosElements, stripAosElements, teardownAos } from '@/plugins/aos'

const stylesDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', 'styles')
const motionCss = fs.readFileSync(path.join(stylesDir, 'motion.css'), 'utf8')
const componentsCss = fs.readFileSync(path.join(stylesDir, 'components.css'), 'utf8')

let reduced = false

describe('AOS lifecycle and reduced motion teardown', () => {
  beforeEach(() => {
    reduced = false
    aosMock.init.mockClear()
    aosMock.refresh.mockClear()
    aosMock.refreshHard.mockClear()
    document.documentElement.className = ''
    document.body.innerHTML =
      '<section id="reveal" data-aos="animate__fadeInUp" data-aos-delay="50" class="animate__animated animate__fadeInUp">content</section>'
    const media = {
      get matches() {
        return reduced
      },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }
    vi.stubGlobal(
      'matchMedia',
      vi.fn(() => media),
    )
  })

  it('initializes once, tears down stale classes/data attributes and restores on re-enable', async () => {
    await initAos()
    expect(aosMock.init).toHaveBeenCalledTimes(1)
    expect(aosMock.init.mock.calls[0][0]).toMatchObject({
      useClassNames: true,
      initClassName: false,
      animatedClassName: 'animate__animated',
      once: true,
      disableMutationObserver: false,
    })
    expect(document.documentElement.classList.contains('aos-ready')).toBe(true)
    const el = document.getElementById('reveal')!
    expect(el.getAttribute('data-aos')).toBe('animate__fadeInUp')

    teardownAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(el.hasAttribute('data-aos')).toBe(false)
    expect(el.classList.contains('animate__animated')).toBe(false)
    expect(el.classList.contains('animate__fadeInUp')).toBe(false)
    expect(aosMock.refreshHard).toHaveBeenCalled()

    await initAos()
    expect(el.getAttribute('data-aos')).toBe('animate__fadeInUp')
    expect(document.documentElement.classList.contains('aos-ready')).toBe(true)
  })

  it('disables AOS under prefers-reduced-motion and removes animation classes', async () => {
    reduced = true
    expect(prefersReducedMotion()).toBe(true)
    await initAos()
    expect(document.documentElement.classList.contains('aos-ready')).toBe(false)
    expect(aosMock.init).not.toHaveBeenCalled()
    const el = document.getElementById('reveal')!
    expect(el.hasAttribute('data-aos')).toBe(false)
    expect(el.classList.contains('animate__animated')).toBe(false)
  })

  it('strip/restore helpers keep data-aos values intact for re-enable', () => {
    const el = document.getElementById('reveal')!
    const stripped = stripAosElements(document)
    expect(stripped).toHaveLength(1)
    expect(el.hasAttribute('data-aos')).toBe(false)
    restoreAosElements(stripped)
    expect(el.getAttribute('data-aos')).toBe('animate__fadeInUp')
  })

  it('CSS disables motion for reduced-motion users and only hides AOS elements after ready', () => {
    expect(motionCss).toContain('prefers-reduced-motion: reduce')
    expect(motionCss).toContain('animation-duration: 0.001ms !important')
    expect(motionCss).toContain('transition: none !important')
    expect(motionCss).toContain('animation: none !important')
    expect(motionCss).toContain('opacity: 1 !important')
    expect(componentsCss).toContain('html.aos-ready [data-aos]')
    expect(componentsCss).toContain('[data-aos-delay=')
    expect(componentsCss).toContain('50ms')
  })
})
