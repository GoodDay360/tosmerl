import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createComponent } from 'solid-js'
import { fireEvent, screen } from '@solidjs/testing-library'
import SearchDialog from '@/features/search/SearchDialog'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({ api: { get: vi.fn() } }))

const mockedGet = vi.mocked(api.get)

function titleCard(title: string) {
  return {
    title_ref: 'simkl:1',
    type: 'movie',
    simkl_id: '1',
    title,
    year: 2026,
  }
}

async function flushMicrotasks(): Promise<void> {
  for (let i = 0; i < 8; i++) await Promise.resolve()
}

async function mountDialog() {
  const context = createUiContext('mocha', 'en')
  const view = mountWithApp(() => createComponent(SearchDialog, { open: true, onOpenChange: () => {} }), context, {
    path: '/',
  })
  await flushMicrotasks()
  return view
}

describe('SearchDialog', () => {
  beforeEach(() => {
    vi.stubGlobal('visualViewport', {
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      width: 1024,
      height: 768,
      offsetLeft: 0,
      offsetTop: 0,
      pageLeft: 0,
      pageTop: 0,
      scale: 1,
    })
    vi.useFakeTimers()
    mockedGet.mockReset()
    document.body.innerHTML = ''
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('shows stale-data note for stale search results', async () => {
    mockedGet.mockResolvedValue({ items: [titleCard('Matrix Reloaded')], stale: true })
    const view = await mountDialog()
    const input = screen.getByRole('textbox') as HTMLInputElement
    fireEvent.input(input, { target: { value: 'Matrix' } })
    await Promise.resolve()
    await vi.advanceTimersByTimeAsync(400)
    await flushMicrotasks()
    expect(mockedGet).toHaveBeenCalledWith(
      '/search',
      expect.objectContaining({ q: 'Matrix', page: 1 }),
      expect.any(AbortSignal),
    )
    expect(document.body.textContent).toContain('Showing cached data that may be out of date.')
    expect(document.body.textContent).toContain('Matrix Reloaded')
    view.unmount()
  })

  it('ignores an outdated response that resolves after a newer query (abort race guard)', async () => {
    let resolveFirst: ((value: unknown) => void) | undefined
    mockedGet.mockImplementation((_path: string, query?: Record<string, unknown>) => {
      const q = String(query?.q ?? '')
      if (q === 'first') {
        return new Promise((resolve) => {
          resolveFirst = resolve
        })
      }
      return Promise.resolve({ items: [titleCard('Second Result')], stale: false })
    })
    const view = await mountDialog()
    const input = screen.getByRole('textbox') as HTMLInputElement
    fireEvent.input(input, { target: { value: 'first' } })
    await Promise.resolve()
    await vi.advanceTimersByTimeAsync(400)
    expect(mockedGet).toHaveBeenCalledTimes(1)

    fireEvent.input(input, { target: { value: 'second' } })
    await Promise.resolve()
    await vi.advanceTimersByTimeAsync(400)
    await flushMicrotasks()
    expect(document.body.textContent).toContain('Second Result')

    resolveFirst?.({ items: [titleCard('First Result')], stale: false })
    await flushMicrotasks()
    expect(document.body.textContent).toContain('Second Result')
    expect(document.body.textContent).not.toContain('First Result')
    view.unmount()
  })
})
