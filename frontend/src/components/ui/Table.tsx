import { splitProps, type JSX, type ParentProps } from 'solid-js'

export function Table(props: ParentProps<{ class?: string }> & JSX.HTMLAttributes<HTMLTableElement>) {
  const [local, rest] = splitProps(props, ['class', 'children'])
  return (
    <div class="fx-table-wrap">
      <table
        {...(rest as JSX.HTMLAttributes<HTMLTableElement>)}
        class={`fx-table${local.class ? ` ${local.class}` : ''}`}
      >
        {local.children}
      </table>
    </div>
  )
}
