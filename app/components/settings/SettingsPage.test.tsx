/**
 * protects=what Settings shows and saves; fails_when=a switch or shortcut shows a
 * state that Rust does not have; no_claim=macOS and the Rust side, which mockIPC
 * stands in for.
 */
import { mockIPC } from '@tauri-apps/api/mocks'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, expect, test, vi } from 'vitest'

import SettingsPage from './SettingsPage'

const SAVED_SETTINGS = {
  toggleShortcut: 'F6',
  showInMenuBar: true,
  hideAppIcon: false,
  startAtLogin: false,
  mentalResetAfterIdleMinutes: 15,
}

/** Answers the page's commands in place of the Rust core and records them. */
function mockCommands(answers: Record<string, () => unknown> = {}) {
  const calls: [string, unknown][] = []
  mockIPC((command, args) => {
    if (command === 'get_settings') return SAVED_SETTINGS
    calls.push([command, args])
    return answers[command]?.()
  })
  return calls
}

async function renderLoadedPage() {
  render(<SettingsPage />)
  await screen.findByText('F6')
  return userEvent.setup()
}

beforeEach(() => {
  // Failed commands are logged on purpose.
  vi.spyOn(console, 'error').mockImplementation(() => {})
})

test('Settings opens with the saved values', async () => {
  // Arrange
  mockCommands()

  // Act
  await renderLoadedPage()

  // Assert
  expect(screen.getByRole('switch', { name: 'Show in menu bar' })).toBeChecked()
  expect(
    screen.getByRole('switch', { name: 'Hide App Icon' }),
  ).not.toBeChecked()
  expect(
    screen.getByRole('switch', { name: 'Start at Login' }),
  ).not.toBeChecked()
  expect(
    screen.getByRole('combobox', { name: 'Open Mental Reset Mode when idle' }),
  ).toHaveDisplayValue('15 minutes')
  expect(screen.getByRole('button', { name: 'Save Changes' })).toBeDisabled()
})

test.each([
  ['Show in menu bar', 'set_show_in_menu_bar', { show: false }],
  ['Hide App Icon', 'set_hide_app_icon', { hide: true }],
  ['Start at Login', 'set_start_at_login', { start: true }],
])('the %s switch applies at once', async (name, command, args) => {
  // Arrange
  const calls = mockCommands()
  const user = await renderLoadedPage()

  // Act
  await user.click(screen.getByRole('switch', { name }))

  // Assert
  expect(calls).toEqual([[command, args]])
})

test.each([
  ['Off', 0],
  ['5 minutes', 5],
  ['10 minutes', 10],
  ['30 minutes', 30],
])('the idle time %s applies at once', async (choice, minutes) => {
  // Arrange
  const calls = mockCommands()
  const user = await renderLoadedPage()
  const idleTime = screen.getByRole('combobox', {
    name: 'Open Mental Reset Mode when idle',
  })

  // Act
  await user.selectOptions(idleTime, choice)

  // Assert
  expect(calls).toEqual([['set_mental_reset_after_idle_minutes', { minutes }]])
  expect(idleTime).toHaveDisplayValue(choice)
})

test('an idle time that cannot be saved goes back to the saved one', async () => {
  // Arrange
  mockCommands({
    set_mental_reset_after_idle_minutes: () => {
      throw new Error('Failed to save settings')
    },
  })
  const user = await renderLoadedPage()
  const idleTime = screen.getByRole('combobox', {
    name: 'Open Mental Reset Mode when idle',
  })

  // Act
  await user.selectOptions(idleTime, 'Off')

  // Assert
  expect(
    await screen.findByText(
      'Could not change Open Mental Reset Mode when idle.',
    ),
  ).toBeVisible()
  expect(idleTime).toHaveDisplayValue('15 minutes')
})

test('Start at Login goes back to off when macOS refuses', async () => {
  // Arrange
  mockCommands({
    set_start_at_login: () => {
      throw new Error('Signage is turned off in System Settings')
    },
  })
  const user = await renderLoadedPage()

  // Act
  await user.click(screen.getByRole('switch', { name: 'Start at Login' }))

  // Assert
  expect(
    await screen.findByText(
      'Could not change Start at Login. Check Login Items in System Settings.',
    ),
  ).toBeVisible()
  expect(
    screen.getByRole('switch', { name: 'Start at Login' }),
  ).not.toBeChecked()
})

test('two failed clicks on a switch leave it at the saved value', async () => {
  // Arrange: both changes wait until the test lets them fail.
  const failures: (() => void)[] = []
  mockIPC(async (command) => {
    if (command === 'get_settings') return SAVED_SETTINGS
    return new Promise((_resolve, reject) => {
      failures.push(() => reject(new Error('Failed to save settings')))
    })
  })
  const user = await renderLoadedPage()
  const hideAppIcon = screen.getByRole('switch', { name: 'Hide App Icon' })

  // Act
  await user.click(hideAppIcon)
  await user.click(hideAppIcon)
  failures.forEach((fail) => fail())

  // Assert
  expect(
    await screen.findByText('Could not change Hide App Icon.'),
  ).toBeVisible()
  await waitFor(() => expect(hideAppIcon).not.toBeChecked())
})

test('Start at Login follows a change made in System Settings', async () => {
  // Arrange
  let startAtLogin = false
  mockIPC((command) =>
    command === 'get_settings'
      ? { ...SAVED_SETTINGS, startAtLogin }
      : undefined,
  )
  const user = await renderLoadedPage()
  await user.click(screen.getByRole('textbox'))
  await user.keyboard('{F7}')

  // Act
  startAtLogin = true
  window.dispatchEvent(new Event('focus'))

  // Assert: the shortcut that is not saved yet stays.
  await waitFor(() =>
    expect(
      screen.getByRole('switch', { name: 'Start at Login' }),
    ).toBeChecked(),
  )
  expect(screen.getByRole('textbox')).toHaveValue('F7')
})

test.each([
  ['Command+Shift+S', '{Meta>}{Shift>}[KeyS]', 'CommandOrControl+Shift+S'],
  ['a function key', '{F7}', 'F7'],
])('recording %s saves it', async (_name, keys, shortcut) => {
  // Arrange
  const calls = mockCommands({ change_shortcut: () => true })
  const user = await renderLoadedPage()

  // Act
  await user.click(screen.getByRole('textbox'))
  await user.keyboard(keys)
  await user.click(screen.getByRole('button', { name: 'Save Changes' }))

  // Assert
  expect(await screen.findByText('Settings saved successfully!')).toBeVisible()
  expect(calls).toEqual([['change_shortcut', { shortcut }]])
})

test.each([
  ['Option+S', 'ß', 'KeyS', { altKey: true }, 'Alt+S'],
  [
    'Command+Shift+1',
    '!',
    'Digit1',
    { metaKey: true, shiftKey: true },
    'CommandOrControl+Shift+1',
  ],
])(
  'recording %s keeps the key that macOS turns into %s',
  async (_name, key, code, modifiers, shortcut) => {
    // Arrange
    const calls = mockCommands({ change_shortcut: () => true })
    const user = await renderLoadedPage()
    const input = screen.getByRole('textbox')
    await user.click(input)

    // Act
    input.dispatchEvent(
      new KeyboardEvent('keydown', { key, code, bubbles: true, ...modifiers }),
    )
    const saveButton = screen.getByRole('button', { name: 'Save Changes' })
    await waitFor(() => expect(saveButton).toBeEnabled())
    await user.click(saveButton)

    // Assert
    expect(calls).toEqual([['change_shortcut', { shortcut }]])
  },
)

test('Escape stops recording and keeps the shortcut', async () => {
  // Arrange
  mockCommands()
  const user = await renderLoadedPage()

  await user.click(screen.getByRole('textbox'))
  expect(screen.getByRole('textbox')).toHaveValue('Press keys...')

  // Act
  await user.keyboard('{Escape}')

  // Assert
  expect(screen.getByRole('textbox')).toHaveValue('F6')
  expect(screen.getByRole('button', { name: 'Save Changes' })).toBeDisabled()
})

test('a shortcut that cannot register shows why and keeps the old one', async () => {
  // Arrange
  mockCommands({ change_shortcut: () => false })
  const user = await renderLoadedPage()

  // Act
  await user.click(screen.getByRole('textbox'))
  await user.keyboard('{F7}')
  await user.click(screen.getByRole('button', { name: 'Save Changes' }))

  // Assert
  expect(
    await screen.findByText(
      'Failed to register shortcut. It may be in use by another application.',
    ),
  ).toBeVisible()
  expect(screen.getByText('F6')).toBeVisible()
})

test('Reset to Default brings back the default shortcut', async () => {
  // Arrange
  let toggleShortcut = 'F6'
  mockIPC((command) => {
    if (command === 'get_settings') return { ...SAVED_SETTINGS, toggleShortcut }
    if (command === 'reset_shortcut')
      toggleShortcut = 'CommandOrControl+Shift+S'
    return true
  })
  const user = await renderLoadedPage()

  // Act
  await user.click(screen.getByRole('button', { name: 'Reset to Default' }))

  // Assert
  expect(await screen.findByText('Settings reset to default!')).toBeVisible()
  expect(screen.getByRole('textbox')).toHaveValue('⌘ ⇧ S')
})
