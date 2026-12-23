import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { fireEvent, screen, waitFor } from '@solidjs/testing-library'
import AdminDashboardPage from '@/features/admin/AdminDashboardPage'
import { api } from '@/lib/http'
import { createUiContext, mountWithApp } from './ui-helpers'

vi.mock('@/lib/http', () => ({
  api: { get: vi.fn(), post: vi.fn(), patch: vi.fn(), put: vi.fn(), delete: vi.fn() },
  apiFetch: vi.fn(),
}))

const mockedGet = vi.mocked(api.get)
const mockedPatch = vi.mocked(api.patch)
const mockedPost = vi.mocked(api.post)

const providers = [
  {
    id: 'framextv',
    name: 'frameXTV',
    priority: 10,
    enabled: true,
    supported_types: ['movie', 'tv', 'anime'],
    source_type: 'direct',
    capabilities: { progress: true, seek: true, resume: true, subtitles: true },
    allowed_origins: ['https://framextv.app'],
    rights_source: 'operator',
    supports_admin_mappings: false,
  },
  {
    id: 'youtube',
    name: 'YouTube',
    priority: 20,
    enabled: false,
    supported_types: ['movie', 'tv', 'anime'],
    source_type: 'direct',
    capabilities: { progress: true, seek: true, resume: true, subtitles: false },
    allowed_origins: ['https://www.youtube-nocookie.com'],
    rights_source: 'official',
    supports_admin_mappings: true,
  },
  {
    id: 'personal_library',
    name: 'Personal Library',
    priority: 50,
    enabled: false,
    supported_types: ['movie', 'tv', 'anime'],
    source_type: 'direct',
    capabilities: { progress: true, seek: true, resume: true, subtitles: false },
    allowed_origins: [],
    rights_source: 'owned',
    supports_admin_mappings: true,
  },
]

const baseMapping = {
  id: 'm1',
  provider_id: 'youtube',
  title_ref: 'simkl:53992',
  type: 'movie',
  video_id: 'abcDEF12345',
  url: null,
  season: null,
  episode: null,
  rights_source: 'Official upload',
  rights_url: null,
  label: 'Official trailer',
  is_trailer: true,
  active: true,
  created_at: '2026-12-22T00:00:00Z',
  updated_at: '2026-12-22T00:00:00Z',
}

const flushPromises = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

describe('AdminDashboard mapping UI', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
    if (!document.getElementById('fx-test-no-animation')) {
      const style = document.createElement('style')
      style.id = 'fx-test-no-animation'
      style.textContent = '.fx-dialog-panel { animation-name: none; }'
      document.head.appendChild(style)
    }
    mockedGet.mockReset()
    mockedPatch.mockReset()
    mockedPost.mockReset()
    mockedGet.mockImplementation(async (path: string) => {
      if (path === '/admin/users') {
        return {
          items: [
            {
              id: 'a1',
              username: 'admin',
              role: 'admin',
              disabled_at: null,
              password_set: true,
              must_change_password: false,
              api_access_enabled: false,
              active_tokens: 0,
            },
          ],
          has_more: false,
        }
      }
      if (path === '/admin/providers') return { items: providers }
      if (path === '/admin/provider-mappings') return { items: [baseMapping], has_more: false }
      return { items: [] }
    })
  })
  afterEach(() => vi.unstubAllGlobals())

  it('displays trailer/label/active state, supports edit/toggle and offers personal_library', async () => {
    mockedPatch.mockResolvedValue({ ...baseMapping, active: false })
    const context = createUiContext('mocha', 'en')
    const view = mountWithApp(AdminDashboardPage, context, { path: '/admin' })
    await waitFor(() => expect(view.container.textContent).toContain('admin'))

    const mappingTab = screen.getByRole('tab', { name: 'Provider mappings' })
    expect(mappingTab).toBeTruthy()
    fireEvent.click(mappingTab)
    await waitFor(() => expect(view.container.textContent).toContain('Official trailer'))

    const tableText = view.container.textContent ?? ''
    expect(tableText).toContain('Official trailer')
    expect(tableText).toContain('Trailer')
    expect(tableText).toContain('Active')
    expect(tableText).toContain('Edit mapping')
    expect(tableText).toContain('Deactivate')

    // Toggle active calls PATCH and updates the row.
    const deactivateBtn = screen.getAllByRole('button').find((b) => b.textContent?.includes('Deactivate'))
    expect(deactivateBtn).toBeTruthy()
    fireEvent.click(deactivateBtn!)
    await waitFor(() => expect(view.container.textContent).toContain('Inactive'))
    expect(mockedPatch).toHaveBeenCalledWith('/admin/provider-mappings/m1', { active: false })

    // Edit dialog exposes trailer/label/active controls.
    const editBtn = screen.getAllByRole('button').find((b) => b.textContent?.includes('Edit mapping'))
    expect(editBtn).toBeTruthy()
    fireEvent.click(editBtn!)
    await waitFor(() => expect(document.body.textContent ?? '').toContain('Rights URL (optional)'))
    const pageText = document.body.textContent ?? ''
    expect(pageText).toContain('Label (optional)')
    expect(pageText).toContain('Rights URL (optional)')
    expect(pageText).toContain('Edit mapping')

    // Save an edit via PATCH with label/trailer/active fields.
    mockedPatch.mockClear()
    mockedPatch.mockResolvedValueOnce({ ...baseMapping, active: false, label: 'Updated label' })
    const editLabelField = screen.getByLabelText('Label (optional)') as HTMLInputElement
    expect(editLabelField).toBeTruthy()
    fireEvent.input(editLabelField, { target: { value: 'Updated label' } })
    await flushPromises()
    const saveBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Save')
    expect(saveBtn).toBeTruthy()
    fireEvent.click(saveBtn!)
    await waitFor(() =>
      expect(mockedPatch).toHaveBeenCalledWith(
        '/admin/provider-mappings/m1',
        expect.objectContaining({ label: 'Updated label', is_trailer: true, active: false }),
      ),
    )
    await waitFor(() => expect(screen.queryByLabelText('Label (optional)')).toBeNull())

    // Open create dialog and confirm personal_library is offered in the provider select.
    const addBtn = await screen.findByRole('button', { name: /Add mapping/ })
    expect(addBtn).toBeTruthy()
    fireEvent.click(addBtn!)
    await waitFor(() => expect(document.body.textContent ?? '').toContain('Title reference'))
    const providerTrigger = screen.getByRole('button', { name: /Provider/ })
    expect(providerTrigger).toBeTruthy()
    fireEvent.pointerDown(providerTrigger)
    const youtubeOption = await screen.findByRole('option', { name: 'YouTube' })
    const personalOption = await screen.findByRole('option', { name: 'Personal Library' })
    expect(youtubeOption).toBeTruthy()
    expect(personalOption).toBeTruthy()
    fireEvent.click(personalOption)
    await flushPromises()

    // Fill the create dialog and submit a trailer mapping for personal_library.
    mockedPost.mockResolvedValue({
      ...baseMapping,
      id: 'm2',
      provider_id: 'personal_library',
      video_id: 'video-1',
      url: '/media/test.mp4',
      label: 'Trailer',
      rights_source: 'Owned copy',
      rights_url: 'https://example.com/rights',
      is_trailer: true,
    })
    const fields: Array<[string, string]> = [
      ['Title reference', 'simkl:53992'],
      ['Video ID', 'video-1'],
      ['Source URL (optional)', '/media/test.mp4'],
      ['Rights source', 'Owned copy'],
      ['Rights URL (optional)', 'https://example.com/rights'],
      ['Label (optional)', 'Trailer'],
    ]
    for (const [label, value] of fields) {
      const field = screen.getByLabelText(label) as HTMLInputElement
      expect(field, label).toBeTruthy()
      fireEvent.input(field, { target: { value } })
    }
    await flushPromises()
    const trailerSwitch = screen.getByRole('switch', { name: 'Trailer' })
    expect(trailerSwitch).toBeTruthy()
    fireEvent.click(trailerSwitch)
    await flushPromises()
    const createBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Create')
    expect(createBtn).toBeTruthy()
    fireEvent.click(createBtn!)
    await waitFor(() =>
      expect(mockedPost).toHaveBeenCalledWith(
        '/admin/provider-mappings',
        expect.objectContaining({
          provider_id: 'personal_library',
          title_ref: 'simkl:53992',
          type: 'movie',
          video_id: 'video-1',
          url: '/media/test.mp4',
          rights_source: 'Owned copy',
          rights_url: 'https://example.com/rights',
          label: 'Trailer',
          is_trailer: true,
        }),
      ),
    )
    view.unmount()
  })
})
