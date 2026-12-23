import { describe, expect, it } from 'vitest'
import { render, screen } from '@solidjs/testing-library'
import AppLogo from '@/components/layout/AppLogo'
import DirectVideoPlayer from '@/components/player/DirectVideoPlayer'
import { setLocale } from '@/i18n'

describe('AppLogo', () => {
  it('renders the original wordmark and Khmer name', () => {
    setLocale('en')
    const { container } = render(() => <AppLogo showKhmer />)
    expect(screen.getByText('TosMerl')).toBeTruthy()
    expect(container.textContent).toContain('តោះមើល')
    expect(container.querySelector('svg')).toBeTruthy()
  })
})

describe('DirectVideoPlayer (personal library surface)', () => {
  it('renders a native HTML5 video element for a library URL', () => {
    const { container } = render(() => (
      <DirectVideoPlayer src="/media/library-test.mp4" poster="/media/poster.jpg" title="Library test" />
    ))
    const video = container.querySelector('video')
    expect(video).toBeTruthy()
    expect(video?.getAttribute('src')).toBe('/media/library-test.mp4')
    expect(video?.getAttribute('poster')).toBe('/media/poster.jpg')
    expect(video?.hasAttribute('controls')).toBe(true)
  })
})
