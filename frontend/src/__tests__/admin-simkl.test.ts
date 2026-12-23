import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, screen, waitFor } from '@solidjs/testing-library'
import AdminSimklPage from '@/features/admin/AdminSimklPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'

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
    const view = mountWithApp(AdminSimklPage, context, { path: '/admin/simkl' })
    await waitFor(() => expect(view.container.textContent).toContain('Refresh one title'))
    const idInput = screen.getByLabelText('Title ID') as HTMLInputElement
    expect(idInput).toBeTruthy()
    fireEvent.input(idInput, { target: { value: 'abc' } })
    const refreshBtn = screen
      .getAllByRole('button')
      .find(
        (b) => b.textContent?.trim() === 'Refresh' && b.closest('.fx-card')?.textContent?.includes('Refresh one title'),
      )
    expect(refreshBtn).toBeTruthy()
    fireEvent.click(refreshBtn!)
    await waitFor(() => expect(view.container.textContent).toContain('Enter a numeric title ID.'))
    expect(mockedPost).not.toHaveBeenCalledWith('/admin/simkl/refresh', expect.anything())
    view.unmount()
  })
})
