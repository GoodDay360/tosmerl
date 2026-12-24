import { createEffect, on, onCleanup, onMount } from 'solid-js'
import type { PlayerEvent } from '@/providers/adapters/types'
import './DirectVideoPlayer.css'

export interface DirectVideoPlayerProps {
  src: string
  poster?: string | null
  title?: string
  resumePosition?: number
  seekNonce?: number
  onPlayerEvent?: (event: PlayerEvent) => void
  onReady?: () => void
}

export default function DirectVideoPlayer(props: DirectVideoPlayerProps) {
  let videoRef: HTMLVideoElement | undefined
  let seekedOnLoad = false

  function duration(): number {
    const value = videoRef?.duration ?? 0
    return Number.isFinite(value) && value > 0 ? value : 0
  }

  function emitEvent(name: PlayerEvent['event'], position?: number): void {
    const dur = duration()
    if (!dur) return
    const pos = position ?? videoRef?.currentTime ?? 0
    props.onPlayerEvent?.({
      event: name,
      position: Math.min(Math.max(pos, 0), dur),
      duration: dur,
    })
  }

  function onTimeUpdate(): void {
    emitEvent('time')
  }
  function onPlay(): void {
    emitEvent('play')
  }
  function onPause(): void {
    emitEvent('pause')
  }
  function onSeeked(): void {
    emitEvent('seeked')
  }
  function onEnded(): void {
    emitEvent('ended', duration())
  }
  function onLoadedMetadata(): void {
    const video = videoRef
    if (!video) return
    if ((props.resumePosition ?? 0) > 0 && !seekedOnLoad) {
      seekedOnLoad = true
      video.currentTime = Math.min(
        props.resumePosition ?? 0,
        Math.max(0, (video.duration || (props.resumePosition ?? 0)) - 0.1),
      )
    }
    props.onReady?.()
  }

  createEffect(
    on(
      () => props.src,
      () => {
        seekedOnLoad = false
      },
      { defer: true },
    ),
  )

  createEffect(
    on(
      () => `${props.resumePosition ?? 0}|${props.seekNonce ?? 0}`,
      () => {
        const value = props.resumePosition ?? 0
        const video = videoRef
        if (!video || value <= 0) return
        const max = Math.max(0, (video.duration || value) - 0.1)
        const target = Math.min(value, max)
        if (video.readyState >= 1) {
          if (Math.abs(video.currentTime - target) > 0.5) video.currentTime = target
          seekedOnLoad = true
        } else if (!seekedOnLoad) {
          seekedOnLoad = true
          video.currentTime = target
        }
      },
      { defer: true },
    ),
  )

  onMount(() => {
    const video = videoRef
    if (!video) return
    video.addEventListener('timeupdate', onTimeUpdate)
    video.addEventListener('play', onPlay)
    video.addEventListener('pause', onPause)
    video.addEventListener('seeked', onSeeked)
    video.addEventListener('ended', onEnded)
    video.addEventListener('loadedmetadata', onLoadedMetadata)
    if (video.readyState >= 1) onLoadedMetadata()
  })

  onCleanup(() => {
    const video = videoRef
    if (!video) return
    video.removeEventListener('timeupdate', onTimeUpdate)
    video.removeEventListener('play', onPlay)
    video.removeEventListener('pause', onPause)
    video.removeEventListener('seeked', onSeeked)
    video.removeEventListener('ended', onEnded)
    video.removeEventListener('loadedmetadata', onLoadedMetadata)
  })

  return (
    <div class="fx-direct-frame overflow-hidden rounded-xl">
      <video
        ref={videoRef}
        src={props.src}
        poster={props.poster ?? undefined}
        title={props.title}
        class="w-full h-full d-block"
        controls
        playsinline
        preload="metadata"
      />
    </div>
  )
}
