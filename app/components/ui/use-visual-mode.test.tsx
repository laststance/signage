/**
 * protects=the mode the canvas gets; fails_when=it keeps an old mode or misses a
 * menu click; no_claim=the canvas drawing it and the Rust side, which mockIPC
 * stands in for.
 */
import { emit } from '@tauri-apps/api/event'
import { mockIPC } from '@tauri-apps/api/mocks'
import { act, renderHook, waitFor } from '@testing-library/react'
import { StrictMode } from 'react'
import { beforeEach, expect, test } from 'vitest'

import { useVisualMode } from './use-visual-mode'

beforeEach(() => {
  // `subscribe` only listens inside the app.
  Object.assign(globalThis, { isTauri: true })
  mockIPC(
    (command) => (command === 'get_visual_mode' ? 'blackmirror' : undefined),
    { shouldMockEvents: true },
  )
})

test('a reloaded page keeps the mode the user picked before', async () => {
  const { result } = renderHook(useVisualMode, { wrapper: StrictMode })

  await waitFor(() => expect(result.current).toBe('blackmirror'))
})

test('picking a mode in a menu changes the canvas mode', async () => {
  // Arrange
  const { result } = renderHook(useVisualMode, { wrapper: StrictMode })
  await waitFor(() => expect(result.current).toBe('blackmirror'))

  // Act
  await act(async () => emit('visual-mode-changed', 'default'))

  // Assert
  expect(result.current).toBe('default')
})

test('a mode picked while the page loads wins over the older answer', async () => {
  // Arrange: the Rust core answers only when the test says so.
  let answer: (mode: string) => void = () => {}
  mockIPC(
    async (command) =>
      command === 'get_visual_mode'
        ? new Promise((resolve) => {
            answer = resolve
          })
        : undefined,
    { shouldMockEvents: true },
  )
  const { result } = renderHook(useVisualMode)
  await act(async () => {})

  // Act
  await act(async () => emit('visual-mode-changed', 'blackmirror'))
  await act(async () => answer('default'))

  // Assert
  expect(result.current).toBe('blackmirror')
})
