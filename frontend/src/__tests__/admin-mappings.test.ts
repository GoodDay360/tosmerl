import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { VSelect, VSwitch, VTextField } from 'vuetify/components'
import AdminDashboardPage from '@/features/admin/AdminDashboardPage.vue'
import { api } from '@/lib/http'
import { createUiContext, mountWithVApp } from './ui-helpers'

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

describe('AdminDashboard mapping UI', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
    mockedGet.mockReset()
    mockedPatch.mockReset()
    mockedPost.mockReset()
    vi.stubGlobal('visualViewport', {
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      width: 1024,
      height: 768,
      offsetLeft: 0,
      offsetTop: 0,
      scale: 1,
    })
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
    const wrapper = await mountWithVApp(AdminDashboardPage, context, {}, '/admin')
    await flushPromises()

    const mappingTab = wrapper.findAll('.v-tab').find((tab) => tab.text().includes('Provider mappings'))
    expect(mappingTab).toBeTruthy()
    await mappingTab!.trigger('click')
    await flushPromises()
    await flushPromises()

    const tableText = wrapper.text()
    expect(tableText).toContain('Official trailer')
    expect(tableText).toContain('Trailer')
    expect(tableText).toContain('Active')
    expect(tableText).toContain('Edit mapping')
    expect(tableText).toContain('Deactivate')

    // Toggle active calls PATCH and updates the row.
    const deactivateBtn = wrapper.findAll('button').find((b) => b.text().includes('Deactivate'))
    expect(deactivateBtn).toBeTruthy()
    await deactivateBtn!.trigger('click')
    await flushPromises()
    expect(mockedPatch).toHaveBeenCalledWith('/admin/provider-mappings/m1', { active: false })
    expect(wrapper.text()).toContain('Inactive')

    // Edit dialog exposes trailer/label/active controls.
    const editBtn = wrapper.findAll('button').find((b) => b.text().includes('Edit mapping'))
    await editBtn!.trigger('click')
    await flushPromises()
    await flushPromises()
    const pageText = document.body.textContent ?? ''
    expect(pageText).toContain('Label (optional)')
    expect(pageText).toContain('Rights URL (optional)')
    expect(pageText).toContain('Edit mapping')

    // Save an edit via PATCH with label/trailer/active fields.
    mockedPatch.mockClear()
    mockedPatch.mockResolvedValueOnce({ ...baseMapping, active: false, label: 'Updated label' })
    const editLabelField = wrapper
      .findAllComponents(VTextField)
      .find((field) => field.props('label') === 'Label (optional)')
    expect(editLabelField).toBeTruthy()
    editLabelField!.vm.$emit('update:modelValue', 'Updated label')
    await flushPromises()
    const saveBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Save')
    expect(saveBtn).toBeTruthy()
    saveBtn!.click()
    await flushPromises()
    expect(mockedPatch).toHaveBeenCalledWith(
      '/admin/provider-mappings/m1',
      expect.objectContaining({ label: 'Updated label', is_trailer: true, active: false }),
    )

    // Open create dialog and confirm personal_library is offered in the provider select.
    const addBtn = wrapper.findAll('button').find((b) => b.text().includes('Add mapping'))
    await addBtn!.trigger('click')
    await flushPromises()
    await flushPromises()
    const providerSelect = wrapper
      .findAllComponents(VSelect)
      .find((select) => JSON.stringify(select.props('items')).includes('personal_library'))
    expect(providerSelect).toBeTruthy()
    const items = providerSelect!.props('items') as Array<{ value: string; title: string }>
    expect(items.map((i) => i.value)).toEqual(expect.arrayContaining(['youtube', 'personal_library']))
    providerSelect!.vm.$emit('update:modelValue', 'personal_library')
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
    const fieldByLabel = (label: string) =>
      wrapper.findAllComponents(VTextField).find((field) => field.props('label') === label)
    const fields: Array<[string, string]> = [
      ['Title reference', 'simkl:53992'],
      ['Video ID', 'video-1'],
      ['Source URL (optional)', '/media/test.mp4'],
      ['Rights source', 'Owned copy'],
      ['Rights URL (optional)', 'https://example.com/rights'],
      ['Label (optional)', 'Trailer'],
    ]
    for (const [label, value] of fields) {
      const field = fieldByLabel(label)
      expect(field, label).toBeTruthy()
      field!.vm.$emit('update:modelValue', value)
    }
    await flushPromises()
    const trailerSwitch = wrapper.findAllComponents(VSwitch).find((sw) => sw.props('label') === 'Trailer')
    expect(trailerSwitch).toBeTruthy()
    trailerSwitch!.vm.$emit('update:modelValue', true)
    await flushPromises()
    const createBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.trim() === 'Create')
    expect(createBtn).toBeTruthy()
    createBtn!.click()
    await flushPromises()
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
    )
    wrapper.unmount()
  })
})
