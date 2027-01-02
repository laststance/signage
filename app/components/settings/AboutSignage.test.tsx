import { emit } from '@tauri-apps/api/event'
import { mockIPC } from '@tauri-apps/api/mocks'
import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, expect, test, vi } from 'vitest'

import type { UpdateStatus } from '@/app/lib/desktop'

import { version } from '../../../package.json'

import AboutSignage from './AboutSignage'

afterEach(() => {
  vi.unstubAllGlobals()
})

async function open(status: UpdateStatus) {
  vi.stubGlobal('isTauri', true)
  const calls: [string, unknown][] = []
  mockIPC(
    (command, args) => {
      if (command === 'get_update_status') return status
      calls.push([command, args])
      return undefined
    },
    { shouldMockEvents: true },
  )
  render(<AboutSignage />)
  await act(async () => {})
  return { calls, user: userEvent.setup() }
}

async function report(status: UpdateStatus): Promise<void> {
  await act(async () => emit('update-status', status))
}

test('About shows the installed version and offers a separate download after checking', async () => {
  const { user, calls } = await open({ state: 'idle' })
  expect(screen.getByText(`Version ${version}`)).toBeVisible()
  expect(screen.getByText(/Ryota Murakami/)).toBeVisible()
  await user.click(screen.getByText('Laststance.io'))
  await user.click(screen.getByRole('button', { name: 'Check for Updates' }))
  await report({ state: 'checking' })
  expect(screen.getByRole('status')).toHaveTextContent('Checking…')
  expect(
    screen.queryByRole('button', { name: 'Check for Updates' }),
  ).not.toBeInTheDocument()
  await report({ state: 'available', version: '3.0.0' })
  expect(screen.getByRole('status')).toHaveTextContent('3.0.0 available')
  await user.click(screen.getByText('Download Update'))
  expect(calls).toEqual([
    ['run_action', { action: 'open-website' }],
    ['check_for_updates', { download: false }],
    ['check_for_updates', { download: true }],
  ])
})

test('the compact update control has a tooltip and supports keyboard checks', async () => {
  const { user, calls } = await open({ state: 'current' })
  expect(screen.getByRole('status')).toHaveTextContent('Up to date')
  const check = screen.getByRole('button', { name: 'Check for Updates' })
  expect(check).toHaveAttribute('title', 'Check for Updates')
  expect(check).not.toHaveTextContent('Check for Updates')
  check.focus()
  await user.keyboard('{Enter}')
  expect(calls).toEqual([['check_for_updates', { download: false }]])
})

test('a download without a known size shows indeterminate progress', async () => {
  await open({ state: 'downloading', percent: null })
  expect(screen.getByRole('progressbar')).not.toHaveAttribute('value')
  expect(screen.getByRole('status')).not.toHaveTextContent('%')
})

test('opening during a background download restores progress and offers restart when ready', async () => {
  const { user, calls } = await open({ state: 'downloading', percent: 42 })
  expect(screen.getByRole('progressbar')).toHaveValue(42)
  expect(screen.getByRole('status')).toHaveTextContent('42%')
  await report({ state: 'ready', version: '3.0.0' })
  expect(screen.getByRole('status')).toHaveTextContent('3.0.0 ready')
  await user.click(screen.getByText('Restart to Install'))
  expect(calls[0][0]).toBe('install_update')
})

test('a failed check can be retried', async () => {
  const { user, calls } = await open({ state: 'error', message: 'Offline' })
  expect(screen.getByRole('status')).toHaveTextContent('Offline')
  await user.click(screen.getByText('Try Again'))
  expect(calls).toEqual([['check_for_updates', { download: false }]])
  await report({ state: 'current' })
  expect(screen.getByRole('status')).toHaveTextContent('Up to date')
})
