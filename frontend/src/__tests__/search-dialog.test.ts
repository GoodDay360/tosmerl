import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { nextTick } from 'vue'
import SearchDialog from '@/features/search/SearchDialog.vue'
import { api } from '@/lib/http'
import { createUiContext } from './ui-helpers'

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

async function mountDialog() {
  const context = createUiContext('mocha', 'en')
  await context.router.push('/')
  await context.router.isReady()
  const wrapper = mount(SearchDialog, {
    props: { modelValue: true },
    attachTo: document.body,
    global: {
      plugins: [context.pinia, context.i18n, context.vuetify, context.router],
      stubs: { teleport: true },
    },
  })
  await nextTick()
  await flushPromises()
  return wrapper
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
    const wrapper = await mountDialog()
    const input = wrapper.find('input')
    await input.setValue('Matrix')
    await vi.advanceTimersByTimeAsync(400)
    await flushPromises()
    expect(mockedGet).toHaveBeenCalledWith(
      '/search',
      expect.objectContaining({ q: 'Matrix', page: 1 }),
      expect.any(AbortSignal),
    )
    expect(wrapper.text()).toContain('Showing cached data that may be out of date.')
    expect(wrapper.text()).toContain('Matrix Reloaded')
    wrapper.unmount()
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
    const wrapper = await mountDialog()
    const input = wrapper.find('input')
    await input.setValue('first')
    await vi.advanceTimersByTimeAsync(400)
    expect(mockedGet).toHaveBeenCalledTimes(1)

    await input.setValue('second')
    await vi.advanceTimersByTimeAsync(400)
    await flushPromises()
    expect(wrapper.text()).toContain('Second Result')

    resolveFirst?.({ items: [titleCard('First Result')], stale: false })
    await flushPromises()
    expect(wrapper.text()).toContain('Second Result')
    expect(wrapper.text()).not.toContain('First Result')
    wrapper.unmount()
  })
})
