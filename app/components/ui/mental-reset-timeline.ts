/**
 * What Mental Reset Mode shows at each second of its 10 minutes.
 *
 * `MentalReset` paints it. Nothing here reads a clock or the page, so the same
 * input always gives the same picture.
 */
import type { WindowFrame } from '@/app/lib/desktop'

interface Point {
  x: number
  y: number
}

/** One star of the sky. `x` and `y` are fractions of the window. */
interface Star extends Point {
  /** The second at which the star starts to fade in. */
  birth: number
  brightness: number
  radius: number
}

/** A star that is part of the triangles. */
interface JoinedStar {
  star: Star
  /** The window frame point it travels to. `null` when it stays and fades. */
  target: Point | null
  /** The second at which it starts to travel. */
  departure: number
}

/** The last animation: which stars the lines join, and where these stars go. */
export interface Ending {
  joinedStars: Map<Star, JoinedStar>
  triangleLines: { from: JoinedStar; to: JoinedStar; start: number }[]
  frameLines: { from: JoinedStar; to: JoinedStar }[]
}

/** What the picture depends on besides the time. Lengths are page pixels. */
interface View {
  width: number
  height: number
  /** The second of the last pointer movement, `-Infinity` without one. */
  movedAt: number
  /** Seconds of any steady clock. The circle breathes with it, also across the press. */
  clock: number
  /** The Reduce Motion setting of macOS. */
  isMotionReduced: boolean
  /** `null` until the window frames are known. The stars then fade without lines. */
  ending: Ending | null
}

/** Shows how much of the 10 minutes has passed. `x` and `y` are its top left corner. */
export interface Gauge extends Point {
  width: number
  height: number
  /** 0 is empty, 1 is full. */
  filled: number
  alpha: number
}

/** Everything to paint. Lengths are page pixels, `alpha` runs from 0 to 1. */
export interface Scene {
  dots: (Point & { radius: number; alpha: number })[]
  /** Each text is centered in the window. */
  texts: {
    text: string
    y: number
    size: number
    weight: number
    alpha: number
  }[]
  lines: { from: Point; to: Point; alpha: number }[]
  /** `null` while it does not show. */
  gauge: Gauge | null
}

const SKY_START = 8
const STAR_FADE_IN = 20
export const LINES_START = 600
const TRAVEL_START = 604
const TRAVEL_LENGTH = 3.4
const MAX_TRAVEL_DELAY = 0.8
const END = 610.5

const GAUGE_WIDTH = 328
const GAUGE_HEIGHT = 22
/** Leaves room for "Press Esc to exit" below the gauge. */
const GAUGE_BOTTOM = 60

const PHRASES = [
  { start: 90, text: 'Your Brain Needs Empty Space' },
  { start: 210, text: 'Nothing Needs You Right Now' },
  { start: 390, text: 'Let Your Eyes Rest' },
]

const STAR_COUNT = 280
const MIN_JOINED_STARS = 78

// Pointer movement fades the stars below the first value, down to nothing at the second.
const FADING_BRIGHTNESS = 0.8
const HIDDEN_BRIGHTNESS = 0.55

/** Limits `x` to 0..1. */
const clamp = (x: number): number => Math.min(1, Math.max(0, x))

/** Goes from 0 at `start` to 1 at `end`, slow at both ends. */
const ramp = (t: number, start: number, end: number): number => {
  const x = clamp((t - start) / (end - start))
  return x * x * (3 - 2 * x)
}

/** Goes from `a` to `b` while `k` goes from 0 to 1. */
const mix = (a: number, b: number, k: number): number => a + (b - a) * k

/** Goes in a straight line from `a` to `b` while `k` goes from 0 to 1. */
const mixPoints = (a: Point, b: Point, k: number): Point => ({
  x: mix(a.x, b.x, k),
  y: mix(a.y, b.y, k),
})

/**
 * Makes a random generator (Lehmer) that repeats its numbers for the same seed.
 *
 * `Math.random` has no seed, and the sky must be the same every time.
 */
const createRandom = (seed: number): (() => number) => {
  let state = seed
  return () => {
    state = (state * 16807) % 2147483647
    return state / 2147483647
  }
}

/** The circle of the start screen becomes this star, so it is there from second 8. */
const FIRST_STAR: Star = {
  x: 0.5,
  y: 0.5,
  birth: SKY_START - STAR_FADE_IN,
  brightness: 1,
  radius: 1.5,
}

/** Creates the stars after the first one: bright ones first, faint ones later. */
const createLaterStars = (): Star[] => {
  const random = createRandom(7)
  return Array.from({ length: STAR_COUNT - 1 }, (_, index) => {
    const order = (index + 1) / STAR_COUNT
    return {
      x: random(),
      y: random(),
      birth: SKY_START + 540 * order ** 0.62,
      brightness: mix(0.85, 0.16, Math.sqrt(order)) * mix(0.8, 1, random()),
      radius: mix(1.35, 0.6, order),
    }
  })
}

const SKY: readonly Star[] = [FIRST_STAR, ...createLaterStars()]

/**
 * Tells whether a pointer movement at `t` changes the picture.
 *
 * The start screen and the last animation look the same with and without it.
 */
export const answersPointer = (t: number): boolean =>
  t >= SKY_START && t < LINES_START

/**
 * Spreads 26 points clockwise over a frame, from its top left corner.
 *
 * The first point of each side is its corner, so the lines close the frame.
 */
const framePoints = ({ x, y, width, height }: WindowFrame): Point[] => {
  const right = x + width
  const bottom = y + height
  const sides = [
    { from: { x, y }, to: { x: right, y }, count: 7 },
    { from: { x: right, y }, to: { x: right, y: bottom }, count: 6 },
    { from: { x: right, y: bottom }, to: { x, y: bottom }, count: 7 },
    { from: { x, y: bottom }, to: { x, y }, count: 6 },
  ]
  return sides.flatMap(({ from, to, count }) =>
    Array.from({ length: count }, (_, index) =>
      mixPoints(from, to, index / count),
    ),
  )
}

/** Twice the area of a triangle. The sign tells the direction of its corners. */
const cross = (a: Point, b: Point, c: Point): number =>
  (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)

/** Tells whether `p` lies inside the circle through the corners of a triangle. */
const isInCircle = (p: Point, a: Point, b: Point, c: Point): boolean => {
  const square = (q: Point): number => (q.x - p.x) ** 2 + (q.y - p.y) ** 2
  const determinant =
    square(a) * cross(p, b, c) +
    square(b) * cross(p, c, a) +
    square(c) * cross(p, a, b)
  return determinant * cross(a, b, c) > 0
}

/**
 * Finds the sides of the Delaunay triangles between the points.
 *
 * Three points form a triangle when the circle through them holds no other
 * point. It tries every group of three, which is fast enough for the 104 stars
 * that 4 windows need. Four points on one circle would get two crossing lines,
 * but no four stars of the sky are.
 *
 * @returns Each side once, as the indexes of its two points.
 *
 * @example
 * ```ts
 * delaunaySides([{ x: 0, y: 0 }, { x: 9, y: 0 }, { x: 0, y: 9 }])
 * // [[0, 1], [1, 2], [0, 2]]
 * ```
 */
export function delaunaySides(points: Point[]): [number, number][] {
  const sides = new Map<string, [number, number]>()
  points.forEach((a, i) => {
    for (let j = i + 1; j < points.length; j++) {
      for (let k = j + 1; k < points.length; k++) {
        const b = points[j]
        const c = points[k]
        const hasPointInside = points.some(
          (p, index) =>
            index !== i && index !== j && index !== k && isInCircle(p, a, b, c),
        )
        if (hasPointInside) continue
        // Two triangles share most sides, so the key keeps each side once.
        sides.set(`${i}-${j}`, [i, j])
        sides.set(`${j}-${k}`, [j, k])
        sides.set(`${i}-${k}`, [i, k])
      }
    }
  })
  return [...sides.values()]
}

/**
 * Picks the star for each window frame point and joins the stars to triangles.
 *
 * `MentalReset` calls it once, when the window frames arrive.
 *
 * @param frames - The windows behind Signage in page pixels, front window first.
 *   A side on the edge of the page moves 1 px inside.
 * @param width - Width of the page in pixels.
 * @param height - Height of the page in pixels.
 */
export function planEnding(
  frames: WindowFrame[],
  width: number,
  height: number,
): Ending {
  const random = createRandom(11)
  const freeStars = new Set(SKY)

  const join = (star: Star, target: Point | null): JoinedStar => {
    freeStars.delete(star)
    return {
      star,
      target,
      departure: TRAVEL_START + random() * MAX_TRAVEL_DELAY,
    }
  }
  const nearestFreeStar = (point: Point): Star => {
    const distance = (star: Star): number =>
      Math.hypot(star.x * width - point.x, star.y * height - point.y)
    return [...freeStars].reduce((nearest, star) =>
      distance(star) < distance(nearest) ? star : nearest,
    )
  }

  // Half of a line on the edge of the page would be outside of it.
  const moveInside = ({ x, y }: Point): Point => ({
    x: Math.min(width - 1, Math.max(1, x)),
    y: Math.min(height - 1, Math.max(1, y)),
  })

  const travelersByFrame = frames.map((frame) =>
    framePoints(frame)
      .map(moveInside)
      .map((point) => join(nearestFreeStar(point), point)),
  )
  const travelers = travelersByFrame.flat()
  // One or two windows need few stars, and few stars make few triangles.
  const others = [...freeStars]
    .sort((a, b) => b.brightness - a.brightness)
    .slice(0, Math.max(0, MIN_JOINED_STARS - travelers.length))
    .map((star) => join(star, null))
  const joined = [...travelers, ...others]

  return {
    joinedStars: new Map(
      joined.map((joinedStar) => [joinedStar.star, joinedStar]),
    ),
    triangleLines: delaunaySides(
      joined.map(({ star }) => ({ x: star.x * width, y: star.y * height })),
    ).map(([from, to]) => ({
      from: joined[from],
      to: joined[to],
      start: LINES_START + random() * 2,
    })),
    frameLines: travelersByFrame.flatMap((frame) =>
      frame.map((from, index) => ({
        from,
        to: frame[(index + 1) % frame.length],
      })),
    ),
  }
}

/** Where a star stands before it travels. */
const homeOf = (star: Star, { width, height }: View): Point => ({
  x: star.x * width,
  y: star.y * height,
})

/** Where a joined star is on its way to the window frame. */
const positionAt = (t: number, joined: JoinedStar, view: View): Point => {
  const { star, target, departure } = joined
  const home = homeOf(star, view)
  if (!target) return home
  return mixPoints(home, target, ramp(t, departure, departure + TRAVEL_LENGTH))
}

/** How much of a phrase shows: 4 s in, 6 s on, 4 s out. */
const phraseAlpha = (t: number, start: number): number =>
  ramp(t, start, start + 4) * (1 - ramp(t, start + 10, start + 14))

/** How much of the triangle lines shows. The window frames replace them. */
const triangleAlpha = (t: number): number => 1 - ramp(t, 605, 607.6)

/** How much the pointer movement shows: 1 while it moves, 0 after 4 s of rest. */
const motionAt = (t: number, { movedAt }: View): number =>
  1 - ramp(t - movedAt, 1, 4)

/**
 * The circle of the start screen, which turns into the first star.
 *
 * @param shown - 0 is invisible, 1 is the full circle.
 * @param turned - 0 is the circle, 1 is the star.
 */
const circle = (shown: number, turned: number, view: View): Scene['dots'] => {
  const center = homeOf(FIRST_STAR, view)
  const breath = 1 + 0.05 * Math.sin(view.clock * 1.6)
  const haloAlpha = 0.08 * shown * (1 - turned)

  // The circle keeps its size and fades out, and the star fades in.
  if (view.isMotionReduced) {
    return [
      { ...center, radius: 34 * breath, alpha: haloAlpha },
      { ...center, radius: 17, alpha: 0.22 * shown * (1 - turned) },
      { ...center, radius: FIRST_STAR.radius, alpha: turned },
    ]
  }
  return [
    { ...center, radius: mix(34 * breath, 2, turned), alpha: haloAlpha },
    {
      ...center,
      radius: mix(17, FIRST_STAR.radius, turned),
      alpha: mix(0.22, FIRST_STAR.brightness, turned) * shown,
    },
  ]
}

/** All stars with their current place and brightness. */
const skyAt = (t: number, view: View, ending: Ending | null): Scene['dots'] => {
  const motion = motionAt(t, view)
  const phrase = Math.max(...PHRASES.map(({ start }) => phraseAlpha(t, start)))

  return SKY.map((star) => {
    const joined = ending?.joinedStars.get(star)
    const { x, y } = joined ? positionAt(t, joined, view) : homeOf(star, view)
    const born = ramp(t, star.birth, star.birth + STAR_FADE_IN)
    const faintness = clamp(
      (FADING_BRIGHTNESS - star.brightness) /
        (FADING_BRIGHTNESS - HIDDEN_BRIGHTNESS),
    )
    const isUnderPhrase =
      Math.abs(x - view.width / 2) < 200 &&
      Math.abs(y - view.height / 2 - 73) < 24
    // Stars that only fill up the triangles go with the triangles.
    const left =
      joined?.target === null
        ? triangleAlpha(t)
        : 1 - ramp(t, TRAVEL_START, 608)

    return {
      x,
      y,
      radius: star.radius,
      alpha:
        star.brightness *
        born *
        (1 - motion * faintness) *
        (isUnderPhrase ? 1 - phrase : 1) *
        left,
    }
  })
}

/** A title and a smaller line below the circle. */
const wordsBelowCircle = (
  title: string,
  line: string,
  shown: number,
  { height }: View,
): Scene['texts'] => [
  {
    text: title,
    y: height / 2 + 74,
    size: 17,
    weight: 300,
    alpha: 0.78 * shown,
  },
  {
    text: line,
    y: height / 2 + 100,
    size: 13,
    weight: 400,
    alpha: 0.5 * shown,
  },
]

/** What the start screen says before the press. */
const invitation = (shown: number, view: View): Scene['texts'] =>
  wordsBelowCircle(
    'Mental Reset Mode',
    'Click to start • Ends in 10 minutes • Press Esc to exit',
    shown,
    view,
  )

/** All texts, also the ones that do not show at `t`. */
const textsAt = (t: number, view: View): Scene['texts'] => {
  const middle = view.height / 2

  return [
    // One after the other: both have the same place.
    ...invitation(1 - ramp(t, 0, 0.3), view),
    ...wordsBelowCircle(
      'Mental Reset Mode Active',
      'Ends in 10 minutes • Press Esc to exit',
      ramp(t, 0.3, 0.8) * (1 - ramp(t, 5.4, 7)),
      view,
    ),
    ...PHRASES.map(({ start, text }) => ({
      text,
      y: middle + 80,
      size: 24,
      weight: 300,
      alpha: 0.62 * phraseAlpha(t, start),
    })),
    {
      text: 'Press Esc to exit',
      y: view.height - 34,
      size: 13,
      weight: 400,
      alpha: 0.42 * motionAt(t, view),
    },
  ]
}

/** The triangles, which grow from star to star, and the window frames after them. */
const linesAt = (t: number, view: View, ending: Ending): Scene['lines'] => {
  const triangles = ending.triangleLines.map(({ from, to, start }) => {
    const a = positionAt(t, from, view)
    const b = positionAt(t, to, view)
    return {
      from: a,
      to: mixPoints(a, b, ramp(t, start, start + 1.6)),
      alpha: 0.34 * triangleAlpha(t),
    }
  })
  const frames = ending.frameLines.map(({ from, to }) => ({
    from: positionAt(t, from, view),
    to: positionAt(t, to, view),
    alpha: 0.8 * (1 - triangleAlpha(t)),
  }))
  return [...triangles, ...frames]
}

const isVisible = ({ alpha }: { alpha: number }): boolean => alpha > 0.01

/**
 * The gauge at the bottom center, full at the end of the 10 minutes.
 *
 * `sceneAt` calls it. The gauge comes with the words after the press and is gone
 * before the stars travel.
 */
const gaugeAt = (t: number, { width, height }: View): Gauge | null => {
  const gauge = {
    x: (width - GAUGE_WIDTH) / 2,
    y: height - GAUGE_BOTTOM - GAUGE_HEIGHT,
    width: GAUGE_WIDTH,
    height: GAUGE_HEIGHT,
    filled: clamp(t / LINES_START),
    alpha: ramp(t, 0.3, 0.8) * (1 - ramp(t, LINES_START, LINES_START + 2)),
  }
  return isVisible(gauge) ? gauge : null
}

/**
 * Tells what the start screen shows until the user presses the circle.
 *
 * `MentalReset` calls it for every frame before the 10 minutes start.
 *
 * @param waited - Seconds since the start screen opened. It fades in first.
 */
export function startScreenAt(waited: number, view: View): Scene {
  return {
    dots: circle(ramp(waited, 0, 0.6), 0, view).filter(isVisible),
    texts: invitation(ramp(waited, 0.2, 0.8), view).filter(isVisible),
    lines: [],
    gauge: null,
  }
}

/**
 * Tells what to paint at one moment. `MentalReset` calls it for every frame.
 *
 * @param t - Seconds since the press on the circle.
 * @returns Only what is visible.
 *
 * @example
 * ```ts
 * sceneAt(94, view).texts[0].text // 'Your Brain Needs Empty Space'
 * ```
 */
export function sceneAt(t: number, view: View): Scene {
  // Rust hides the window at this moment. After a long sleep it does so up to
  // 1 s late, and the window frames must not flash in that second.
  if (t >= END) return { dots: [], texts: [], lines: [], gauge: null }

  const ending = view.isMotionReduced ? null : view.ending
  const dots =
    t < SKY_START
      ? circle(1, ramp(t, 6, SKY_START), view)
      : skyAt(t, view, ending)

  return {
    dots: dots.filter(isVisible),
    texts: textsAt(t, view).filter(isVisible),
    lines: ending ? linesAt(t, view, ending).filter(isVisible) : [],
    gauge: gaugeAt(t, view),
  }
}
