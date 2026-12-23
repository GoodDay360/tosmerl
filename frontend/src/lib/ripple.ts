let installed = false

function getContainer(target: HTMLElement): HTMLElement {
  const existing = target.querySelector<HTMLElement>(':scope > .fx-ripple__container')
  if (existing) return existing
  const container = document.createElement('span')
  container.className = 'fx-ripple__container'
  container.setAttribute('aria-hidden', 'true')
  target.appendChild(container)
  return container
}

function spawnRipple(event: PointerEvent, target: HTMLElement): void {
  if (event.button !== 0) return
  if (target.hasAttribute('disabled') || target.getAttribute('aria-disabled') === 'true') return
  const rect = target.getBoundingClientRect()
  if (!rect.width || !rect.height) return
  const x = event.clientX - rect.left
  const y = event.clientY - rect.top
  const distance = Math.hypot(Math.max(x, rect.width - x), Math.max(y, rect.height - y))
  const size = Math.max(distance * 2, 8)
  const container = getContainer(target)
  const animation = document.createElement('span')
  animation.className = 'fx-ripple__animation fx-ripple__animation--enter'
  animation.style.width = `${size}px`
  animation.style.height = `${size}px`
  animation.style.left = `${x - size / 2}px`
  animation.style.top = `${y - size / 2}px`
  container.appendChild(animation)
  requestAnimationFrame(() => {
    animation.classList.remove('fx-ripple__animation--enter')
    animation.classList.add('fx-ripple__animation--in')
  })
  window.setTimeout(() => {
    animation.classList.remove('fx-ripple__animation--in')
    animation.classList.add('fx-ripple__animation--out')
  }, 260)
  window.setTimeout(() => animation.remove(), 580)
}

export function installRipple(doc: Document = document): () => void {
  if (installed) return () => {}
  installed = true
  const handler = (event: PointerEvent) => {
    const origin = event.target as Element | null
    const target = origin?.closest?.('.fx-ripple') as HTMLElement | null
    if (!target) return
    spawnRipple(event, target)
  }
  doc.addEventListener('pointerdown', handler, { capture: true, passive: true })
  return () => {
    doc.removeEventListener('pointerdown', handler, { capture: true })
    installed = false
  }
}
