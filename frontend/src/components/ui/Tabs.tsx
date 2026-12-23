import { For } from 'solid-js'
import { Root as TabsRoot, List as TabsList, Trigger as TabsTrigger } from '@kobalte/core/tabs'

export interface TabItem {
  value: string
  label: string
  disabled?: boolean
}

export interface TabsProps {
  value: string
  onChange: (value: string) => void
  items: readonly TabItem[]
  color?: string
  class?: string
  ariaLabel?: string
}

export function Tabs(props: TabsProps) {
  return (
    <TabsRoot value={props.value} onChange={props.onChange}>
      <TabsList class={`fx-tabs${props.class ? ` ${props.class}` : ''}`} aria-label={props.ariaLabel}>
        <For each={props.items}>
          {(item) => (
            <TabsTrigger value={item.value} class="fx-tab" disabled={item.disabled}>
              {item.label}
            </TabsTrigger>
          )}
        </For>
      </TabsList>
    </TabsRoot>
  )
}
