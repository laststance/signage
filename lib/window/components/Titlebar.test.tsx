/**
 * protects=the titlebar menu; fails_when=an item does nothing or something else;
 * no_claim=the action itself, which runs in Rust and mockIPC stands in for.
 */
import { mockIPC } from '@tauri-apps/api/mocks'
import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, test } from 'vitest'

import { menuItems, WindowContextProvider } from '@/lib/window'

let calls: [string, unknown][]

beforeEach(() => {
  calls = []
  mockIPC((command, args) => {
    calls.push([command, args])
  })
  render(
    <WindowContextProvider titlebar={{ title: '', menuItems }}>
      <p>Canvas</p>
    </WindowContextProvider>,
  )
})

const pressOption = (): boolean =>
  fireEvent.keyDown(document, { key: 'Alt', altKey: true })

test('the Option key shows and hides the titlebar menu', () => {
  // Arrange
  expect(screen.queryByText('View')).not.toBeInTheDocument()

  // Act and assert
  pressOption()
  expect(screen.getByText('View')).toBeVisible()

  pressOption()
  expect(screen.queryByText('View')).not.toBeInTheDocument()
})

test.each([
  ['File', 'Exit', 'close'],
  ['View', 'Reload', 'reload'],
  ['View', 'Force Reload', 'force-reload'],
  ['View', 'Actual Size', 'actual-size'],
  ['View', 'Zoom In', 'zoom-in'],
  ['View', 'Zoom Out', 'zoom-out'],
  ['View', 'Toggle Fullscreen', 'toggle-fullscreen'],
  ['Window', 'Maximize', 'toggle-maximize'],
  ['Window', 'Minimize', 'minimize'],
  ['Window', 'Close', 'close'],
  ['Credits', 'Laststance.io', 'open-website'],
])('%s > %s works from the titlebar menu', async (menu, item, action) => {
  // Arrange
  pressOption()

  // Act
  await userEvent.click(screen.getByText(menu))
  await userEvent.click(screen.getByText(item))

  // Assert
  expect(calls).toEqual([['run_action', { action }]])
})

test('Window > Dark Mode switches the page theme', async () => {
  // Arrange
  pressOption()

  // Act
  await userEvent.click(screen.getByText('Window'))
  await userEvent.click(screen.getByText('Dark Mode'))

  // Assert
  expect(document.documentElement).toHaveClass('light')
  expect(calls).toEqual([])
})
