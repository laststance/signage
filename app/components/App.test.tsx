/**
 * protects=Mental Reset Mode on the page, from its start to its end; fails_when=it
 * shows the wrong moment, lets the page behind it react, or stays after its end;
 * no_claim=how it looks, the real top layer and the Rust side, because jsdom has
 * no canvas and no `showModal`, and mockIPC stands in for Rust.
 */
import { emit } from '@tauri-apps/api/event'
import { mockIPC } from '@tauri-apps/api/mocks'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { StrictMode } from 'react'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import { menuItems, WindowContextProvider } from '@/lib/window'

import App from './App'

const MENTAL_RESET = {
  name: 'Mental Reset Mode. Ends in 10 minutes. Press Esc to exit.',
}

const START = { name: 'Start Mental Reset Mode' }

/** What the canvas shows since it was last cleared. */
let texts: string[]
let lineEnds: { x: number; y: number }[]
let roundRects: { x: number; y: number; width: number; height: number }[]
let commands: string[]
let readWindowFrames: () => unknown
/** What Rust answers to a press on the circle. */
let beginMentalReset: () => number | null

beforeEach(() => {
  texts = []
  lineEnds = []
  roundRects = []
  commands = []
  readWindowFrames = () => [{ x: 100, y: 100, width: 700, height: 480 }]
  beginMentalReset = () => Date.now()
  vi.useFakeTimers({ toFake: ['Date', 'requestAnimationFrame'] })
  // `subscribe` only listens inside the app.
  Object.assign(globalThis, { isTauri: true })

  // jsdom draws nothing. Both the 2D canvas and the WebGL fluid get this stand-in.
  const context = new Proxy(
    {
      clearRect: () => {
        texts = []
        lineEnds = []
        roundRects = []
      },
      fillText: (text: string) => texts.push(text),
      lineTo: (x: number, y: number) => lineEnds.push({ x, y }),
      roundRect: (x: number, y: number, width: number, height: number) =>
        roundRects.push({ x, y, width, height }),
    },
    {
      get: (target, name) =>
        Reflect.get(target, name) ??
        (/^[A-Z\d_]+$/.test(String(name)) ? 1 : (): number => 1),
    },
  )
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
    context as unknown as RenderingContext,
  )

  // jsdom has no layout, so every element is 0 px wide without this.
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(1440)
  vi.spyOn(Element.prototype, 'clientHeight', 'get').mockReturnValue(900)

  // jsdom has no modal dialogs. Like a browser, this throws on an open dialog.
  HTMLDialogElement.prototype.showModal = function showModal(): void {
    if (this.open) throw new DOMException('', 'InvalidStateError')
    this.open = true
  }
  HTMLDialogElement.prototype.close = function close(): void {
    this.open = false
  }
})

afterEach(() => {
  vi.useRealTimers()
})

/** Opens the page while Mental Reset Mode is at this second, `null` on the start screen. */
async function openPageAt(second: number | null): Promise<void> {
  const start = second === null ? null : Date.now() - second * 1000
  mockIPC(
    (command) => {
      commands.push(command)
      if (command === 'get_visual_mode') return 'mentalreset'
      if (command === 'get_mental_reset_start') return start
      if (command === 'get_window_frames') return readWindowFrames()
      if (command === 'begin_mental_reset') return beginMentalReset()
      return undefined
    },
    { shouldMockEvents: true },
  )
  render(
    <StrictMode>
      <WindowContextProvider titlebar={{ title: '', menuItems }}>
        <App />
      </WindowContextProvider>
    </StrictMode>,
  )
  await act(async () => {})
  await passSeconds(0.1)
}

/** Lets the clock run and the page draw. */
async function passSeconds(seconds: number): Promise<void> {
  await act(async () => vi.advanceTimersByTimeAsync(seconds * 1000))
}

const pressOption = (): boolean =>
  fireEvent.keyDown(document.body, { key: 'Alt', altKey: true })

test('Mental Reset Mode waits on its start screen until the user presses the circle', async () => {
  // Arrange
  await openPageAt(null)

  // Act: nobody presses for longer than the mode takes.
  await passSeconds(700)

  // Assert
  expect(screen.getByRole('dialog', MENTAL_RESET)).toBeVisible()
  expect(screen.getByRole('button', START)).toBeVisible()
  expect(texts).toEqual([
    'Mental Reset Mode',
    'Click to start • Ends in 10 minutes • Press Esc to exit',
  ])
  expect(commands).not.toContain('begin_mental_reset')
})

test('a press on the circle starts the 10 minutes', async () => {
  // Arrange
  await openPageAt(null)
  await passSeconds(60)

  // Act
  await act(async () => fireEvent.click(screen.getByRole('button', START)))
  await passSeconds(1)

  // Assert
  expect(screen.queryByRole('button', START)).not.toBeInTheDocument()
  expect(texts).toEqual([
    'Mental Reset Mode Active',
    'Ends in 10 minutes • Press Esc to exit',
  ])
  await passSeconds(95)
  expect(texts).toEqual(['Your Brain Needs Empty Space'])
})

test('a press after Esc starts nothing', async () => {
  // Arrange: Rust has ended the mode, and its event is still on the way.
  beginMentalReset = () => null
  await openPageAt(null)
  await passSeconds(1)

  // Act
  await act(async () => fireEvent.click(screen.getByRole('button', START)))
  await passSeconds(1)

  // Assert
  expect(texts).not.toContain('Mental Reset Mode Active')
})

test('the words after the press show the end and the way out', async () => {
  await openPageAt(4)

  expect(screen.getByRole('dialog', MENTAL_RESET)).toBeVisible()
  expect(texts).toEqual([
    'Mental Reset Mode Active',
    'Ends in 10 minutes • Press Esc to exit',
  ])
})

test('a reloaded page continues at the same moment', async () => {
  await openPageAt(96)

  expect(texts).toEqual(['Your Brain Needs Empty Space'])
})

test('the gauge at the bottom gets longer as the 10 minutes pass', async () => {
  // Arrange: the filled part lies on top, so it comes last.
  await openPageAt(300)
  expect(roundRects.at(-1)).toEqual({
    x: 562,
    y: 824,
    width: expect.closeTo(163, 0),
    height: 10,
  })

  // Act
  await passSeconds(30)

  // Assert
  expect(roundRects.at(-1)).toEqual({
    x: 562,
    y: 824,
    width: expect.closeTo(178.3, 0),
    height: 10,
  })
})

test('moving the pointer shows how to leave until it rests for 4 s', async () => {
  // Arrange
  await openPageAt(300)
  expect(texts).toEqual([])

  // Act and assert
  fireEvent.mouseMove(document.body)
  await passSeconds(0.1)
  expect(texts).toEqual(['Press Esc to exit'])

  await passSeconds(4)
  expect(texts).toEqual([])
})

test('the windows behind Signage are looked up once, when the lines start', async () => {
  // Arrange
  await openPageAt(599)
  expect(commands).not.toContain('get_window_frames')

  // Act
  await passSeconds(2)

  // Assert
  expect(
    commands.filter((command) => command === 'get_window_frames'),
  ).toHaveLength(1)
  expect(lineEnds).not.toEqual([])
})

test('the lines end as the outline of the window behind Signage', async () => {
  await openPageAt(608.3)

  expect(lineEnds).toHaveLength(26)
  expect(lineEnds).toContainEqual({ x: 800, y: 100 })
  expect(lineEnds).toContainEqual({ x: 800, y: 580 })
  expect(lineEnds).toContainEqual({ x: 100, y: 580 })
  expect(lineEnds).toContainEqual({ x: 100, y: 100 })
})

test('without window positions the lines end at the edge of the screen', async () => {
  // Arrange
  vi.spyOn(console, 'error').mockImplementation(() => {})
  readWindowFrames = () => {
    throw new Error('no display')
  }

  // Act
  await openPageAt(608.3)

  // Assert
  expect(lineEnds).toHaveLength(26)
  expect(lineEnds).toContainEqual({ x: 1439, y: 1 })
  expect(lineEnds).toContainEqual({ x: 1439, y: 899 })
  expect(lineEnds).toContainEqual({ x: 1, y: 899 })
  expect(lineEnds).toContainEqual({ x: 1, y: 1 })
})

test('the Option key opens no titlebar menu during Mental Reset Mode', async () => {
  // Arrange
  await openPageAt(300)

  // Act and assert: no menu during the mode, and none left behind after it.
  pressOption()
  expect(screen.queryByText('View')).not.toBeInTheDocument()

  await act(async () => emit('visual-mode-changed', 'default'))
  expect(screen.queryByText('View')).not.toBeInTheDocument()

  // The key works again after the mode.
  pressOption()
  expect(screen.getByText('View')).toBeVisible()
})

test('Esc on the page does not uncover the page before Rust ends the mode', async () => {
  // Arrange
  await openPageAt(300)
  const dialog = screen.getByRole('dialog', MENTAL_RESET)

  // Act: browsers send `cancel` on Esc and close the dialog unless it is prevented.
  const mayClose = fireEvent(dialog, new Event('cancel', { cancelable: true }))

  // Assert
  expect(mayClose).toBe(false)
})

test('the fluid is back when Mental Reset Mode ends', async () => {
  // Arrange
  await openPageAt(300)
  expect(document.querySelector('#fluid')).not.toBeInTheDocument()

  // Act
  await act(async () => emit('visual-mode-changed', 'default'))

  // Assert
  expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  expect(document.querySelector('#fluid')).toBeVisible()
})
