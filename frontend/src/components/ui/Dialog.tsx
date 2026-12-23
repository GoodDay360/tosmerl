import { Portal, Content, Root as DialogRoot } from '@kobalte/core/dialog'
import type { JSX, ParentProps } from 'solid-js'

export interface DialogProps extends ParentProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  maxWidth?: number
  class?: string
  persistent?: boolean
  scrollable?: boolean
  transition?: boolean
  children?: JSX.Element
}

export function Dialog(props: DialogProps) {
  return (
    <DialogRoot
      open={props.open}
      onOpenChange={(open) => {
        if (!open && props.persistent) return
        props.onOpenChange(open)
      }}
    >
      <Portal>
        <div class={`fx-dialog-overlay ${props.class ?? ''}`}>
          <Content
            class="fx-dialog-panel"
            style={{ 'max-width': `${props.maxWidth ?? 640}px` }}
            onPointerDownOutside={(event) => {
              if (props.persistent) event.preventDefault()
            }}
            onEscapeKeyDown={(event) => {
              if (props.persistent) event.preventDefault()
            }}
          >
            {props.children}
          </Content>
        </div>
      </Portal>
    </DialogRoot>
  )
}
