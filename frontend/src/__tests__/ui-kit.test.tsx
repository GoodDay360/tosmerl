import { describe, expect, it, vi } from 'vitest'
import { fireEvent, render, screen } from '@solidjs/testing-library'
import { createSignal } from 'solid-js'
import {
  Button,
  Select,
  Switch,
  Checkbox,
  Dialog,
  Tabs,
  Tooltip,
  TextField,
  Menu,
  MenuTrigger,
  MenuContent,
  MenuItem,
} from '@/components/ui'
import { createUiContext, mountWithApp } from './ui-helpers'

describe('ui kit smoke', () => {
  it('renders buttons and handles click', () => {
    const onClick = vi.fn()
    render(() => <Button onClick={onClick}>Click me</Button>)
    fireEvent.click(screen.getByText('Click me'))
    expect(onClick).toHaveBeenCalledOnce()
  })

  it('renders text field and updates value', () => {
    const [value, setValue] = createSignal('')
    render(() => <TextField label="Name" value={value()} onValueChange={setValue} />)
    const input = screen.getByLabelText('Name') as HTMLInputElement
    fireEvent.input(input, { target: { value: 'Matrix' } })
    expect(value()).toBe('Matrix')
    expect(input.closest('.fx-field')?.classList.contains('fx-field--filled')).toBe(true)
  })

  it('renders controlled switch and checkbox', () => {
    const [checked, setChecked] = createSignal(false)
    render(() => <Switch label="Trailer" checked={checked()} onChange={setChecked} />)
    const sw = screen.getByRole('switch')
    fireEvent.click(sw)
    expect(checked()).toBe(true)
  })

  it('renders select options', async () => {
    const [value, setValue] = createSignal('a')
    render(() => (
      <Select
        label="Choice"
        value={value()}
        onChange={(next) => setValue(String(next))}
        items={[
          { value: 'a', title: 'Alpha' },
          { value: 'b', title: 'Beta' },
        ]}
      />
    ))
    expect(screen.getByText('Alpha')).toBeTruthy()
    fireEvent.pointerDown(screen.getByRole('button', { name: /Choice/ }))
    const option = await screen.findByRole('option', { name: 'Beta' })
    fireEvent.click(option)
    expect(value()).toBe('b')
  })

  it('renders menu trigger and item selection', async () => {
    const onSelect = vi.fn()
    const context = createUiContext('mocha', 'en')
    mountWithApp(
      () => (
        <Menu>
          <MenuTrigger icon={'M0 0h24v24H0z'} aria-label="Open menu" />
          <MenuContent>
            <MenuItem title="Do thing" onSelect={onSelect} />
          </MenuContent>
        </Menu>
      ),
      context,
    )
    fireEvent.pointerDown(screen.getByLabelText('Open menu'))
    const item = await screen.findByText('Do thing')
    fireEvent.pointerUp(item)
    expect(onSelect).toHaveBeenCalled()
  })

  it('toggles checkbox', () => {
    const [checked, setChecked] = createSignal(false)
    render(() => <Checkbox label="Scope" checked={checked()} onChange={setChecked} />)
    const box = screen.getByRole('checkbox', { name: 'Scope' })
    fireEvent.click(box)
    expect(checked()).toBe(true)
  })

  it('opens dialog and tabs', () => {
    const [open, setOpen] = createSignal(true)
    render(() => (
      <Dialog open={open()} onOpenChange={setOpen} maxWidth={480}>
        <div>Dialog body</div>
      </Dialog>
    ))
    expect(screen.getByText('Dialog body')).toBeTruthy()
  })

  it('renders tab list', () => {
    const [tab, setTab] = createSignal('a')
    render(() => (
      <Tabs
        value={tab()}
        onChange={setTab}
        items={[
          { value: 'a', label: 'Alpha' },
          { value: 'b', label: 'Beta' },
        ]}
      />
    ))
    fireEvent.click(screen.getByText('Beta'))
    expect(tab()).toBe('b')
  })

  it('renders tooltip trigger', () => {
    render(() => (
      <Tooltip text="Tip">
        <Button>Hover</Button>
      </Tooltip>
    ))
    expect(screen.getByText('Hover')).toBeTruthy()
  })

  it('mounts inside memory router', () => {
    const context = createUiContext('mocha', 'en')
    const { getByText } = mountWithApp(() => <Button to="/movies">Movies</Button>, context, { path: '/title/movie/1' })
    expect(getByText('Movies').closest('a')?.getAttribute('href')).toBe('/movies')
  })
})

import { MemoryRouter, Route, useLocation, useNavigate } from '@solidjs/router'

describe('root layout router context', () => {
  it('allows root layout to use location and navigate hooks', () => {
    let observed = ''
    let nav: unknown
    function Layout(props: { children?: any }) {
      const location = useLocation()
      nav = useNavigate()
      observed = location.pathname
      return <>{props.children}</>
    }
    render(() => (
      <MemoryRouter root={Layout}>
        <Route path="/" component={() => <div>Home</div>} />
      </MemoryRouter>
    ))
    expect(observed).toBe('/')
    expect(typeof nav).toBe('function')
    expect(screen.getByText('Home')).toBeTruthy()
  })
})
