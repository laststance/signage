/**
 * protects=what Mental Reset Mode shows at each moment; fails_when=words, stars,
 * lines or the gauge come at the wrong time or in the wrong place; no_claim=the
 * canvas that paints it and how bright it looks on a real display.
 */
import { expect, test } from 'vitest'

import {
  answersPointer,
  delaunaySides,
  planEnding,
  sceneAt,
  type Scene,
  startScreenAt,
} from './mental-reset-timeline'

const WINDOW = {
  width: 1440,
  height: 900,
  movedAt: -Infinity,
  clock: 0,
  isMotionReduced: false,
  ending: null,
}

type Line = Scene['lines'][number]

const totalLength = (lines: Line[]): number =>
  lines.reduce(
    (sum, { from, to }) => sum + Math.hypot(to.x - from.x, to.y - from.y),
    0,
  )

/** Counts the different ends of the lines. Each one is a star. */
const countEnds = (lines: Line[]): number =>
  new Set(
    lines
      .flatMap(({ from, to }) => [from, to])
      // The two ends of a line differ by rounding errors.
      .map(({ x, y }) => `${x.toFixed(3)},${y.toFixed(3)}`),
  ).size

test('the start screen says how to start, that it ends in 10 minutes and how to leave', () => {
  // The same after 1 s and after 10 minutes, because it waits for the press.
  for (const waited of [1, 600]) {
    expect(startScreenAt(waited, WINDOW)).toEqual({
      dots: [
        { x: 720, y: 450, radius: 34, alpha: 0.08 },
        { x: 720, y: 450, radius: 17, alpha: 0.22 },
      ],
      texts: [
        {
          text: 'Mental Reset Mode',
          y: 524,
          size: 17,
          weight: 300,
          alpha: 0.78,
        },
        {
          text: 'Click to start • Ends in 10 minutes • Press Esc to exit',
          y: 550,
          size: 13,
          weight: 400,
          alpha: 0.5,
        },
      ],
      lines: [],
      gauge: null,
    })
  }
})

test('the circle does not jump when the user presses it', () => {
  expect(sceneAt(0, WINDOW)).toEqual(startScreenAt(1, WINDOW))
})

test('after the press the words say that the mode is active and how to leave', () => {
  expect(sceneAt(4, WINDOW).texts).toEqual([
    {
      text: 'Mental Reset Mode Active',
      y: 524,
      size: 17,
      weight: 300,
      alpha: 0.78,
    },
    {
      text: 'Ends in 10 minutes • Press Esc to exit',
      y: 550,
      size: 13,
      weight: 400,
      alpha: 0.5,
    },
  ])
})

test('the circle shrinks into the first star after the words are gone', () => {
  // Second 4: the ring and the disc of the circle.
  expect(sceneAt(4, WINDOW).dots).toEqual([
    { x: 720, y: 450, radius: expect.closeTo(34, 0), alpha: 0.08 },
    { x: 720, y: 450, radius: 17, alpha: 0.22 },
  ])

  // Second 8: one star in the middle of the screen, the gauge, and no words.
  expect(sceneAt(8, WINDOW)).toEqual({
    dots: [{ x: 720, y: 450, radius: 1.5, alpha: 1 }],
    texts: [],
    lines: [],
    gauge: {
      x: 556,
      y: 818,
      width: 328,
      height: 22,
      filled: expect.closeTo(0.0133, 4),
      alpha: 1,
    },
  })
})

test('the gauge at the bottom center fills up in 10 minutes', () => {
  // Arrange: 556 px are free on its left and right, and 60 px below it.
  const place = { x: 556, y: 818, width: 328, height: 22, alpha: 1 }

  // Assert
  expect(sceneAt(1, WINDOW).gauge).toEqual({
    ...place,
    filled: expect.closeTo(0, 2),
  })
  expect(sceneAt(300, WINDOW).gauge).toEqual({ ...place, filled: 0.5 })
  expect(sceneAt(600, WINDOW).gauge).toEqual({ ...place, filled: 1 })
})

test('the gauge fades in after the press and is gone before the stars travel', () => {
  // The start screen has no gauge, however long it waits.
  expect(startScreenAt(1, WINDOW).gauge).toBeNull()
  expect(startScreenAt(600, WINDOW).gauge).toBeNull()

  expect(sceneAt(0.3, WINDOW).gauge).toBeNull()
  expect(sceneAt(0.55, WINDOW).gauge?.alpha).toBeCloseTo(0.5)
  expect(sceneAt(0.8, WINDOW).gauge?.alpha).toBe(1)

  // It stays full while it fades out.
  expect(sceneAt(601, WINDOW).gauge).toMatchObject({ filled: 1, alpha: 0.5 })
  expect(sceneAt(602, WINDOW).gauge).toBeNull()
  expect(sceneAt(604, WINDOW).gauge).toBeNull()
})

test('more stars show the more time has passed', () => {
  expect(sceneAt(60, WINDOW).dots).toHaveLength(7)
  expect(sceneAt(300, WINDOW).dots).toHaveLength(103)
  expect(sceneAt(568, WINDOW).dots).toHaveLength(280)
})

test.each([
  [90, 'Your Brain Needs Empty Space'],
  [210, 'Nothing Needs You Right Now'],
  [390, 'Let Your Eyes Rest'],
])('second %i starts the phrase "%s" for 14 s', (start, phrase) => {
  expect(sceneAt(start, WINDOW).texts).toEqual([])
  expect(sceneAt(start + 5, WINDOW).texts).toEqual([
    { text: phrase, y: 530, size: 24, weight: 300, alpha: 0.62 },
  ])
  expect(sceneAt(start + 14, WINDOW).texts).toEqual([])
})

test('no star shines through a phrase', () => {
  // Arrange: the area of the words. The first star is above it.
  const isUnderWords = ({ x, y }: { x: number; y: number }): boolean =>
    x > 520 && x < 920 && y > 499 && y < 547
  expect(sceneAt(380, WINDOW).dots.filter(isUnderWords)).not.toEqual([])

  // Act
  const { dots } = sceneAt(395, WINDOW)

  // Assert
  expect(dots.filter(isUnderWords)).toEqual([])
  expect(dots).toContainEqual({ x: 720, y: 450, radius: 1.5, alpha: 1 })
})

test('pointer movement hides faint stars and shows how to leave', () => {
  // Act
  const moving = sceneAt(590, { ...WINDOW, movedAt: 590 })

  // Assert: only the first of 280 stars is sure to keep its full brightness.
  expect(moving.dots.length).toBeLessThan(70)
  expect(moving.dots).toContainEqual({ x: 720, y: 450, radius: 1.5, alpha: 1 })
  expect(moving.texts).toEqual([
    { text: 'Press Esc to exit', y: 866, size: 13, weight: 400, alpha: 0.42 },
  ])
})

test('all stars are back after the pointer rests for 4 s', () => {
  const rested = sceneAt(590, { ...WINDOW, movedAt: 586 })

  expect(rested.dots).toHaveLength(280)
  expect(rested.texts).toEqual([])
})

test('the pointer changes nothing on the start screen and in the last animation', () => {
  expect(answersPointer(7.9)).toBe(false)
  expect(answersPointer(8)).toBe(true)
  expect(answersPointer(599.9)).toBe(true)
  expect(answersPointer(600)).toBe(false)
})

test('triangles use the short diagonal between four stars', () => {
  // Arrange: a diamond, 200 wide and 100 high.
  const left = { x: 0, y: 50 }
  const top = { x: 100, y: 0 }
  const right = { x: 200, y: 50 }
  const bottom = { x: 100, y: 100 }

  // Act
  const sides = delaunaySides([left, top, right, bottom])

  // Assert: the 4 outer sides, and top to bottom. Not left to right.
  expect(sides.sort()).toEqual([
    [0, 1],
    [0, 3],
    [1, 2],
    [1, 3],
    [2, 3],
  ])
})

test('lines join the stars to triangles from second 600 to 604', () => {
  // Arrange
  const frames = [{ x: 100, y: 100, width: 700, height: 480 }]
  const view = { ...WINDOW, ending: planEnding(frames, 1440, 900) }

  // Assert
  expect(totalLength(sceneAt(600, view).lines)).toBe(0)
  const halfway = totalLength(sceneAt(602, view).lines)
  const complete = totalLength(sceneAt(604, view).lines)
  expect(halfway).toBeGreaterThan(0)
  expect(halfway).toBeLessThan(complete)

  // One window has 26 points, so 52 more stars join in to make 78.
  expect(countEnds(sceneAt(604, view).lines)).toBe(78)
})

test('the lines become the exact outline of every window behind Signage', () => {
  // Arrange: two windows that overlap.
  const frames = [
    { x: 100, y: 100, width: 700, height: 480 },
    { x: 400, y: 300, width: 900, height: 500 },
  ]
  const view = { ...WINDOW, ending: planEnding(frames, 1440, 900) }

  // Act
  const { lines } = sceneAt(608.4, view)

  // Assert: 2 x (700 + 480) and 2 x (900 + 500), with a point in every corner.
  const [front, back] = [lines.slice(0, 26), lines.slice(26)]
  expect(totalLength(front)).toBeCloseTo(2360)
  expect(totalLength(back)).toBeCloseTo(2800)
  const frontPoints = front.map(({ from }) => from)
  expect(frontPoints).toContainEqual({ x: 100, y: 100 })
  expect(frontPoints).toContainEqual({ x: 800, y: 100 })
  expect(frontPoints).toContainEqual({ x: 800, y: 580 })
  expect(frontPoints).toContainEqual({ x: 100, y: 580 })
  const backPoints = back.map(({ from }) => from)
  expect(backPoints).toContainEqual({ x: 400, y: 300 })
  expect(backPoints).toContainEqual({ x: 1300, y: 300 })
  expect(backPoints).toContainEqual({ x: 1300, y: 800 })
  expect(backPoints).toContainEqual({ x: 400, y: 800 })
})

test('only the window outlines are left when Signage fades out', () => {
  // Arrange
  const frames = [{ x: 1, y: 1, width: 1438, height: 898 }]
  const view = { ...WINDOW, ending: planEnding(frames, 1440, 900) }

  // Act
  const { dots, texts, lines } = sceneAt(608.5, view)

  // Assert: the edge of the screen comes from Rust, already 1 px inside.
  expect(dots).toEqual([])
  expect(texts).toEqual([])
  expect(lines).toHaveLength(26)
  expect(lines[0].from).toEqual({ x: 1, y: 1 })
  expect(lines[13].from).toEqual({ x: 1439, y: 899 })
})

test('Reduce Motion fades the circle and the stars without any movement', () => {
  // Arrange
  const frames = [{ x: 100, y: 100, width: 700, height: 480 }]
  const view = {
    ...WINDOW,
    isMotionReduced: true,
    ending: planEnding(frames, 1440, 900),
  }

  // Assert: the disc keeps its size while the first star takes its place.
  expect(sceneAt(7, view).dots.slice(1)).toEqual([
    { x: 720, y: 450, radius: 17, alpha: 0.11 },
    { x: 720, y: 450, radius: 1.5, alpha: 0.5 },
  ])

  // The stars stay where they are, get fainter from 604 on, and are gone at 608.
  const places = sceneAt(604, view).dots.map(({ x, y }) => [x, y])
  expect(sceneAt(605, view).dots.map(({ x, y }) => [x, y])).toEqual(places)
  expect(sceneAt(606, view).dots).toContainEqual({
    x: 720,
    y: 450,
    radius: 1.5,
    alpha: 0.5,
  })
  expect(sceneAt(606, view).lines).toEqual([])
  expect(sceneAt(608, view).dots).toEqual([])
})

test('a window that touches the edge of the screen keeps its outline in view', () => {
  // Arrange: macOS cut this window at three edges of the display.
  const frames = [{ x: 0, y: 400, width: 1440, height: 500 }]
  const view = { ...WINDOW, ending: planEnding(frames, 1440, 900) }

  // Act
  const points = sceneAt(608.4, view).lines.map(({ from }) => from)

  // Assert
  expect(points).toContainEqual({ x: 1, y: 400 })
  expect(points).toContainEqual({ x: 1439, y: 400 })
  expect(points).toContainEqual({ x: 1439, y: 899 })
  expect(points).toContainEqual({ x: 1, y: 899 })
})

test('the stars still fade when the window frames never arrive', () => {
  expect(sceneAt(604, WINDOW).dots).toHaveLength(280)
  expect(sceneAt(608, WINDOW)).toEqual({
    dots: [],
    texts: [],
    lines: [],
    gauge: null,
  })
})

test('a Mac that wakes up after the end shows a black screen, without outlines or gauge', () => {
  // Arrange
  const frames = [{ x: 100, y: 100, width: 700, height: 480 }]
  const view = { ...WINDOW, ending: planEnding(frames, 1440, 900) }

  // Act and assert
  expect(sceneAt(5000, view)).toEqual({
    dots: [],
    texts: [],
    lines: [],
    gauge: null,
  })
})
