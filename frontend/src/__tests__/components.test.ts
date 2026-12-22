import { describe, expect, it } from 'vitest'
import { mount } from '@vue/test-utils'
import AppLogo from '@/components/layout/AppLogo.vue'
import DirectVideoPlayer from '@/components/player/DirectVideoPlayer.vue'
import { appI18n } from '@/i18n'

describe('AppLogo', () => {
  it('renders the original wordmark and Khmer name', () => {
    const wrapper = mount(AppLogo, {
      props: { showKhmer: true },
      global: { plugins: [appI18n] },
    })
    expect(wrapper.text()).toContain('TosMerl')
    expect(wrapper.text()).toContain('តោះមើល')
    expect(wrapper.find('svg').exists()).toBe(true)
  })
})

describe('DirectVideoPlayer (personal library surface)', () => {
  it('renders a native HTML5 video element for a library URL', () => {
    const wrapper = mount(DirectVideoPlayer, {
      props: { src: '/media/library-test.mp4', poster: '/media/poster.jpg', title: 'Library test' },
    })
    const video = wrapper.find('video')
    expect(video.exists()).toBe(true)
    expect(video.attributes('src')).toBe('/media/library-test.mp4')
    expect(video.attributes('poster')).toBe('/media/poster.jpg')
    expect(video.attributes('controls')).toBeDefined()
  })
})
