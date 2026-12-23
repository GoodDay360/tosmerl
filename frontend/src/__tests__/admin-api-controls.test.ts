import { beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, screen, waitFor } from '@solidjs/testing-library'
import AdminApiControlsPage from '@/features/admin/AdminApiControlsPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn(), put: vi.fn(), delete: vi.fn() },
}))

const mockedGet = vi.mocked(api.get)

describe('AdminApiControlsPage', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
    mockedGet.mockReset()
  })

  it('loads more users and shows translated token statuses', async () => {
    mockedGet.mockImplementation(async (path: string, query?: Record<string, unknown>) => {
      if (path === '/admin/api-controls') {
        if (query?.page === 2) {
          return {
            items: [
              {
                user_id: 'u2',
                username: 'second',
                api_access_enabled: false,
                active_tokens: 0,
                total_requests: 0,
                last_used_at: null,
              },
            ],
            page: 2,
            limit: 50,
            has_more: false,
          }
        }
        return {
          items: [
            {
              user_id: 'u1',
              username: 'viewer',
              api_access_enabled: true,
              active_tokens: 1,
              total_requests: 5,
              last_used_at: null,
            },
          ],
          page: 1,
          limit: 50,
          has_more: true,
        }
      }
      if (path === '/admin/users/u1/tokens') {
        return {
          items: [
            { id: 't1', name: 'Active token', prefix: 'tml_aaaa', status: 'active', scopes: ['profile:read'] },
            { id: 't2', name: 'Old token', prefix: 'tml_bbbb', status: 'revoked', scopes: ['profile:read'] },
            { id: 't3', name: 'Expired token', prefix: 'tml_cccc', status: 'expired', scopes: ['profile:read'] },
          ],
        }
      }
      return { items: [] }
    })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(AdminApiControlsPage, context, { path: '/admin/api' })
    await waitFor(() => expect(view.container.textContent).toContain('viewer'))
    expect(view.container.textContent).toContain('Load more')

    const loadMore = screen.getAllByRole('button').find((b) => b.textContent?.includes('Load more'))
    expect(loadMore).toBeTruthy()
    fireEvent.click(loadMore!)
    await waitFor(() => expect(view.container.textContent).toContain('second'))
    expect(mockedGet).toHaveBeenCalledWith('/admin/api-controls', expect.objectContaining({ page: 2, limit: 50 }))

    const viewTokens = screen.getAllByRole('button').find((b) => b.textContent?.includes('View tokens'))
    expect(viewTokens).toBeTruthy()
    fireEvent.click(viewTokens!)
    await waitFor(() => expect(document.body.textContent ?? '').toContain('Active token'))
    const dialogText = document.body.textContent ?? ''
    expect(dialogText).toContain('Active token')
    expect(dialogText).toContain('Revoked')
    expect(dialogText).toContain('Expired')
    expect(dialogText).not.toMatch(/\brevoked\b/)
    view.unmount()
  })
})
