import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import AdminApiControlsPage from '@/features/admin/AdminApiControlsPage.vue'
import { api } from '@/lib/http'
import { createUiContext, mountWithVApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn(), put: vi.fn(), delete: vi.fn() },
}))

const mockedGet = vi.mocked(api.get)

describe('AdminApiControlsPage', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
    mockedGet.mockReset()
    vi.stubGlobal('visualViewport', {
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      width: 1024,
      height: 768,
      offsetLeft: 0,
      offsetTop: 0,
      scale: 1,
    })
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
    const wrapper = await mountWithVApp(AdminApiControlsPage, context, {}, '/admin/api')
    await flushPromises()
    expect(wrapper.text()).toContain('viewer')
    expect(wrapper.text()).toContain('Load more')

    const loadMore = wrapper.findAll('button').find((b) => b.text().includes('Load more'))
    await loadMore!.trigger('click')
    await flushPromises()
    expect(mockedGet).toHaveBeenCalledWith('/admin/api-controls', expect.objectContaining({ page: 2, limit: 50 }))
    expect(wrapper.text()).toContain('second')

    const viewTokens = wrapper.findAll('button').find((b) => b.text().includes('View tokens'))
    await viewTokens!.trigger('click')
    await flushPromises()
    await flushPromises()
    const dialogText = document.body.textContent ?? ''
    expect(dialogText).toContain('Active token')
    expect(dialogText).toContain('Revoked')
    expect(dialogText).toContain('Expired')
    expect(dialogText).not.toMatch(/\brevoked\b/)
    wrapper.unmount()
  })
})
