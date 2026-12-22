import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import AdminSimklPage from '@/features/admin/AdminSimklPage.vue'
import { api } from '@/lib/http'
import { createUiContext, mountWithVApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn(), post: vi.fn() },
}))

const mockedGet = vi.mocked(api.get)
const mockedPost = vi.mocked(api.post)

describe('AdminSimklPage', () => {
  beforeEach(() => {
    mockedGet.mockReset()
    mockedPost.mockReset()
    mockedGet.mockResolvedValue({
      configured: true,
      cache: { hit_rate: 0.5, hits: 10, misses: 10, memory_entries: 2, db_rows: 2 },
      calls_today: 4,
      recent_429: { count: 0, events: [] },
      paused_until: null,
      last_success_at: '2026-12-22T00:00:00Z',
      capabilities: {},
    })
  })

  it('shows validation feedback instead of calling refresh for a non-numeric Simkl ID', async () => {
    const context = createUiContext('mocha', 'en')
    const wrapper = await mountWithVApp(AdminSimklPage, context, {}, '/admin/simkl')
    await flushPromises()
    expect(wrapper.text()).toContain('Refresh one title')
    const idInput = wrapper
      .findAll('input[type="text"]')
      .find((input) => input.element.closest('.v-input')?.textContent?.includes('Title ID'))
    expect(idInput).toBeTruthy()
    await idInput!.setValue('abc')
    const refreshBtn = wrapper
      .findAll('button')
      .find(
        (b) =>
          b.text().trim() === 'Refresh' && b.element.closest('.v-card')?.textContent?.includes('Refresh one title'),
      )
    expect(refreshBtn).toBeTruthy()
    await refreshBtn!.trigger('click')
    await flushPromises()
    expect(mockedPost).not.toHaveBeenCalledWith('/admin/simkl/refresh', expect.anything())
    expect(wrapper.text()).toContain('Enter a numeric title ID.')
  })
})
