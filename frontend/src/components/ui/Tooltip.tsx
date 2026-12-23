import type { ParentProps } from 'solid-js'
import {
  Root as TooltipRoot,
  Trigger as TooltipTrigger,
  Portal as TooltipPortal,
  Content as TooltipContent,
} from '@kobalte/core/tooltip'

export interface TooltipProps extends ParentProps {
  text: string
  placement?: 'top' | 'bottom' | 'left' | 'right' | 'top-start' | 'top-end' | 'bottom-start' | 'bottom-end'
}

export function Tooltip(props: TooltipProps) {
  return (
    <TooltipRoot placement={props.placement ?? 'top'}>
      <TooltipTrigger as="span" class="fx-tooltip-trigger">
        {props.children}
      </TooltipTrigger>
      <TooltipPortal>
        <TooltipContent class="fx-tooltip">{props.text}</TooltipContent>
      </TooltipPortal>
    </TooltipRoot>
  )
}
