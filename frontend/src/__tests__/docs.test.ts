import { describe, expect, it, vi } from 'vitest'
import DocsPage from '@/features/docs/DocsPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'
import en from '@/i18n/locales/en.json'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn() },
  apiBase: () => 'http://localhost:8080/api',
}))

const mockedGet = vi.mocked(api.get)
const flushPromises = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

describe('DocsPage', () => {
  it('renders required scopes, guide and curl/JavaScript code samples', async () => {
    mockedGet.mockResolvedValueOnce({
      openapi: '3.1.0',
      info: { title: 'TosMerl External User Data API', version: '0.1.0', description: 'API description' },
      servers: [{ url: 'https://api.example.com' }],
      paths: {
        '/api/v1/favorites': {
          get: {
            summary: 'List favorites',
            description: 'Requires favorites read.',
            tags: ['Favorites'],
            'x-required-scopes': ['favorites:read'],
            'x-codeSamples': [
              {
                lang: 'curl',
                label: 'cURL',
                source: 'curl -H "Authorization: Bearer tml_EXAMPLE" https://api.example.com/api/v1/favorites',
              },
              {
                lang: 'javascript',
                label: 'JavaScript',
                source:
                  "await fetch('https://api.example.com/api/v1/favorites', { headers: { Authorization: 'Bearer tml_EXAMPLE' } })",
              },
            ],
          },
          put: {
            summary: 'Add favorite',
            tags: ['Favorites'],
            'x-required-scopes': ['favorites:write'],
            'x-codeSamples': [],
          },
        },
      },
      components: {},
    })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(() => DocsPage(), context, { path: '/docs' })
    await flushPromises()
    await flushPromises()
    const text = view.container.textContent ?? ''
    expect(text).toContain('API guide')
    expect(text).toContain('favorites:read')
    expect(text).toContain('favorites:write')
    expect(text).toContain('Required scopes')
    expect(text).toContain('curl -H "Authorization: Bearer tml_EXAMPLE"')
    expect(text).toContain("await fetch('https://api.example.com/api/v1/favorites'")
    expect(text).toContain(en.docs.curlExample)
    expect(text).toContain(en.docs.jsExample)
  })
})
