import { splitProps, type JSX } from 'solid-js'

export interface ImgProps {
  src: string
  alt?: string
  class?: string
  style?: JSX.CSSProperties | string
  width?: number | string
  height?: number | string
  cover?: boolean
  rounded?: string
  loading?: 'eager' | 'lazy'
  decoding?: 'async' | 'sync' | 'auto'
  draggable?: boolean
}

export function Img(props: ImgProps) {
  const [local] = splitProps(props, [
    'src',
    'alt',
    'class',
    'style',
    'width',
    'height',
    'cover',
    'rounded',
    'loading',
    'decoding',
    'draggable',
  ])
  const style = (): JSX.CSSProperties | string => {
    if (typeof local.style === 'string' && !local.width && !local.height) return local.style
    const base = typeof local.style === 'object' && local.style ? { ...local.style } : {}
    if (local.width !== undefined) {
      base.width = typeof local.width === 'number' ? `${local.width}px` : local.width
    }
    if (local.height !== undefined) {
      base.height = typeof local.height === 'number' ? `${local.height}px` : local.height
    }
    return base
  }
  return (
    <div
      class={[
        'fx-img',
        local.rounded ? `rounded-${local.rounded}` : '',
        local.cover ? 'fx-img--cover' : '',
        local.class ?? '',
      ]
        .filter(Boolean)
        .join(' ')}
      style={style()}
    >
      <img
        src={local.src}
        alt={local.alt ?? ''}
        loading={local.loading ?? 'lazy'}
        decoding={local.decoding ?? 'async'}
        draggable={local.draggable ?? false}
      />
    </div>
  )
}
