import { describe, expect, it } from 'vitest'
import { plainText } from '@/lib/text'
import { seasonOrder, sortEpisodes } from '@/lib/endpoints'
import type { Episode } from '@/lib/types'

describe('plainText', () => {
  it('strips markup, turns br tags into newlines and decodes common entities', () => {
    expect(plainText('Hello<br><br>Note: &quot;quoted&quot; &amp; more')).toBe('Hello\n\nNote: "quoted" & more')
    expect(plainText('<b>Bold</b> text &lt;tag&gt;')).toBe('Bold text <tag>')
    expect(plainText('')).toBe('')
    expect(plainText(null)).toBe('')
  })
})

describe('episode season ordering', () => {
  const ep = (season: number, episode: number): Episode => ({ season, episode, title: `S${season}E${episode}` })

  it('places season 0 specials after numbered seasons', () => {
    expect(seasonOrder(0)).toBeGreaterThan(seasonOrder(1))
    const sorted = sortEpisodes([ep(0, 2), ep(2, 1), ep(1, 2), ep(0, 1), ep(1, 1)])
    expect(sorted.map((e) => `S${e.season}E${e.episode}`)).toEqual(['S1E1', 'S1E2', 'S2E1', 'S0E1', 'S0E2'])
  })
})
