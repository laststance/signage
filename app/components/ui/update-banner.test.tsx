/**
 * protects=what the user sees and can do for each update event; fails_when=the
 * wrong text shows or a button calls the wrong command; no_claim=the download
 * itself and the Rust side, which mockIPC stands in for.
 */
import { emit } from '@tauri-apps/api/event'
import { mockIPC } from '@tauri-apps/api/mocks'
import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { StrictMode } from 'react'
import { beforeEach, expect, test } from 'vitest'

import { UpdateBanner } from './update-banner'

const UPDATE = { version: '2.1.0', releaseDate: null, releaseNotes: null }

let commands: string[]

/** Sends an event the way `src-tauri/src/updater.rs` does. */
async function send(event: string, payload: unknown = null): Promise<void> {
  await act(async () => emit(event, payload))
}

beforeEach(async () => {
  commands = []
  // `subscribe` only listens inside the app.
  Object.assign(globalThis, { isTauri: true })
  mockIPC(
    (command) => {
      commands.push(command)
    },
    { shouldMockEvents: true },
  )
  // StrictMode mounts twice, so a listener that leaks would show up here.
  render(
    <StrictMode>
      <UpdateBanner />
    </StrictMode>,
  )
  await act(async () => {})
})

test('no banner shows while Signage is up to date', async () => {
  // Act
  await send('update-checking')
  await send('update-not-available')

  // Assert
  expect(screen.queryByRole('status')).not.toBeInTheDocument()
})

test('the banner follows a download until the update is ready', async () => {
  await send('update-available', UPDATE)
  expect(screen.getByRole('status')).toHaveTextContent(
    'Update v2.1.0 available',
  )

  await send('update-progress', {
    percent: 41.6,
    bytesPerSecond: 1,
    transferred: 1,
    total: 1,
  })
  expect(screen.getByRole('status')).toHaveTextContent(
    'Downloading update...42%',
  )

  await send('update-downloaded', UPDATE)
  expect(screen.getByRole('status')).toHaveTextContent('Update v2.1.0 ready')
})

test('Restart installs the downloaded update', async () => {
  // Arrange
  await send('update-downloaded', UPDATE)

  // Act
  await userEvent.click(screen.getByRole('button', { name: 'Restart' }))

  // Assert
  expect(commands).toEqual(['install_update'])
})

test('a failed update shows the reason and Retry checks again', async () => {
  // Arrange
  await send('update-error', 'Network connection failed')
  expect(screen.getByRole('status')).toHaveTextContent(
    'Update failed: Network connection failed',
  )

  // Act
  await userEvent.click(screen.getByRole('button', { name: 'Retry' }))

  // Assert
  expect(commands).toEqual(['check_for_updates'])
})

test('a new check clears the previous error before any download starts', async () => {
  await send('update-error', 'Offline')
  expect(screen.getByRole('status')).toHaveTextContent('Offline')

  await send('update-checking')
  await waitFor(() =>
    expect(screen.queryByRole('status')).not.toBeInTheDocument(),
  )
})

test('a failed download replaces its progress with the reason', async () => {
  // Arrange
  await send('update-progress', {
    percent: 50,
    bytesPerSecond: 1,
    transferred: 1,
    total: 2,
  })

  // Act
  await send('update-error', 'The signature verification failed')

  // Assert
  expect(screen.getByRole('status')).toHaveTextContent(
    'Update failed: The signature verification failed',
  )
  expect(screen.getByRole('status')).not.toHaveTextContent('50%')
})

test('a dismissed banner comes back when the update is ready', async () => {
  // Arrange
  await send('update-available', UPDATE)
  await userEvent.click(
    screen.getByRole('button', { name: 'Dismiss update notification' }),
  )
  await waitFor(() =>
    expect(screen.queryByRole('status')).not.toBeInTheDocument(),
  )

  // Act
  await send('update-downloaded', UPDATE)

  // Assert
  expect(screen.getByRole('status')).toHaveTextContent('Update v2.1.0 ready')
})
