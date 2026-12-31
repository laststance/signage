/**
 * protects=one drawing loop, and its end when another mode replaces the fluid;
 * fails_when=the pointer starts a second loop, or the fluid keeps drawing or still
 * answers the pointer after its end; no_claim=how the fluid looks, because jsdom
 * has no WebGL and a stand-in only counts the draw calls.
 */
import { fireEvent, render } from '@testing-library/react'
import { StrictMode } from 'react'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import { SplashCursor } from './splash-cursor'

const drawElements = vi.fn()
const bindFramebuffer = vi.fn()

/** Runs the next screen frame and counts the pictures. A `null` target is the screen. */
const countPicturesInNextFrame = (): number => {
  bindFramebuffer.mockClear()
  vi.advanceTimersToNextFrame()
  return bindFramebuffer.mock.calls.filter(([, target]) => target === null)
    .length
}

beforeEach(() => {
  vi.useFakeTimers()
  drawElements.mockClear()
  // Constants (`FRAMEBUFFER_COMPLETE`) and answers are all 1, so every check passes.
  const webgl = new Proxy(
    { drawElements, bindFramebuffer },
    {
      get: (target, name) =>
        Reflect.get(target, name) ??
        (/^[A-Z\d_]+$/.test(String(name)) ? 1 : (): number => 1),
    },
  )
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
    webgl as unknown as RenderingContext,
  )
})

afterEach(() => {
  vi.useRealTimers()
})

test('the fluid draws one picture per frame after the first mouse move', () => {
  // Arrange
  render(<SplashCursor />, { wrapper: StrictMode })
  expect(countPicturesInNextFrame()).toBe(1)

  // Act
  fireEvent.mouseMove(document.body, { clientX: 10, clientY: 10 })

  // Assert
  expect(countPicturesInNextFrame()).toBe(1)
  expect(countPicturesInNextFrame()).toBe(1)
})

test('the fluid draws one picture per frame after the first touch', () => {
  // Arrange
  render(<SplashCursor />, { wrapper: StrictMode })
  expect(countPicturesInNextFrame()).toBe(1)

  // Act
  fireEvent.touchStart(document.body, {
    targetTouches: [{ identifier: 1, clientX: 10, clientY: 10 }],
  })

  // Assert
  expect(countPicturesInNextFrame()).toBe(1)
  expect(countPicturesInNextFrame()).toBe(1)
})

test('the fluid stops drawing when another mode replaces it', () => {
  // Arrange
  const { unmount } = render(<SplashCursor />, { wrapper: StrictMode })
  fireEvent.mouseMove(document.body, { clientX: 10, clientY: 10 })
  drawElements.mockClear()
  vi.advanceTimersToNextFrame()
  expect(drawElements).toHaveBeenCalled()

  // Act
  unmount()
  drawElements.mockClear()
  vi.advanceTimersByTime(1000)

  // Assert
  expect(drawElements).not.toHaveBeenCalled()
})

test('the pointer moves no fluid after another mode replaced it', () => {
  // Arrange: a click draws at once, also between two frames.
  const { unmount } = render(<SplashCursor />, { wrapper: StrictMode })
  drawElements.mockClear()
  fireEvent.mouseDown(document.body, { clientX: 10, clientY: 10 })
  expect(drawElements).toHaveBeenCalled()

  // Act
  unmount()
  drawElements.mockClear()
  fireEvent.mouseDown(document.body, { clientX: 20, clientY: 20 })
  fireEvent.mouseMove(document.body, { clientX: 30, clientY: 30 })

  // Assert
  expect(drawElements).not.toHaveBeenCalled()
})
