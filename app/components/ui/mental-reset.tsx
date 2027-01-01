import { useEffect, useRef, useState } from 'react'

import {
  beginMentalReset,
  getMentalResetStart,
  getWindowFrames,
  type WindowFrame,
} from '@/app/lib/desktop'
import { cn } from '@/app/lib/utils'

import {
  answersPointer,
  type Ending,
  type Gauge,
  LINES_START,
  planEnding,
  type Scene,
  sceneAt,
  startScreenAt,
} from './mental-reset-timeline'

const GAUGE_PADDING = 6

/**
 * Paints the gauge as three pills: shell, track and the filled part.
 *
 * Called by `paint` while the gauge shows. The colors are opaque, so no star
 * shines through.
 */
const paintGauge = (
  context: CanvasRenderingContext2D,
  { x, y, width, height, filled, alpha }: Gauge,
): void => {
  const trackX = x + GAUGE_PADDING
  const trackY = y + GAUGE_PADDING
  const trackWidth = width - 2 * GAUGE_PADDING
  const trackHeight = height - 2 * GAUGE_PADDING
  // An empty gauge shows a dot, because a shorter pill has no round ends.
  const filledWidth = trackHeight + (trackWidth - trackHeight) * filled

  context.globalAlpha = alpha

  // Half a pixel inside, so the 1 px border does not go over the edge.
  context.beginPath()
  context.roundRect(x + 0.5, y + 0.5, width - 1, height - 1, (height - 1) / 2)
  context.fillStyle = 'rgb(26, 26, 26)'
  context.fill()
  context.lineWidth = 1
  context.strokeStyle = 'rgb(54, 54, 54)'
  context.stroke()

  context.beginPath()
  context.roundRect(trackX, trackY, trackWidth, trackHeight, trackHeight / 2)
  context.fillStyle = 'rgb(14, 14, 14)'
  context.fill()

  context.beginPath()
  context.roundRect(trackX, trackY, filledWidth, trackHeight, trackHeight / 2)
  context.fillStyle = 'rgb(182, 187, 193)'
  context.fill()

  context.globalAlpha = 1
}

/** Paints one moment on the empty canvas. Called by `MentalReset` for every frame. */
const paint = (
  context: CanvasRenderingContext2D,
  { dots, texts, lines, gauge }: Scene,
  width: number,
): void => {
  for (const { x, y, radius, alpha } of dots) {
    context.fillStyle = `rgba(255, 255, 255, ${alpha})`
    context.beginPath()
    context.arc(x, y, radius, 0, 2 * Math.PI)
    context.fill()
  }

  // After the dots, so it covers the stars behind it.
  if (gauge) paintGauge(context, gauge)

  context.textAlign = 'center'
  for (const { text, y, size, weight, alpha } of texts) {
    context.font = `${weight} ${size}px -apple-system, system-ui, sans-serif`
    context.fillStyle = `rgba(214, 218, 226, ${alpha})`
    context.fillText(text, width / 2, y)
  }

  context.lineWidth = 1
  for (const { from, to, alpha } of lines) {
    context.strokeStyle = `rgba(205, 212, 226, ${alpha})`
    context.beginPath()
    context.moveTo(from.x, from.y)
    context.lineTo(to.x, to.y)
    context.stroke()
  }
}

/**
 * The 10-minute break on an almost black screen.
 *
 * `App` shows it while the visual mode is `mentalreset`. It opens with a start
 * screen, and the 10 minutes start with a press on its circle. Rust owns the
 * clock, Esc and the end, so this only draws the second that the clock says.
 */
export function MentalReset() {
  const dialogRef = useRef<HTMLDialogElement | null>(null)
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  /** When the 10 minutes started. `null` on the start screen. */
  const startRef = useRef<number | null>(null)
  const [isStartScreen, setIsStartScreen] = useState(false)

  // A modal dialog covers the titlebar and the update banner, and nothing behind
  // it can get the focus.
  useEffect(() => {
    const dialog = dialogRef.current
    dialog?.showModal()

    // The titlebar listens on `document`, where the Option key opens its menu.
    const blockKey = (event: KeyboardEvent): void => event.stopPropagation()
    window.addEventListener('keydown', blockKey, { capture: true })

    return (): void => {
      window.removeEventListener('keydown', blockKey, { capture: true })
      dialog?.close()
    }
  }, [])

  useEffect(() => {
    const canvas = canvasRef.current
    const context = canvas?.getContext('2d')
    if (!canvas || !context) return

    const controller = new AbortController()
    const { signal } = controller
    const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)')
    let startScreenSince: number | null = null
    let movedAt = -Infinity
    let ending: Ending | null = null
    let hasAskedForFrames = false

    const loadStart = async (): Promise<void> => {
      const start = await getMentalResetStart()
      if (signal.aborted) return
      startRef.current = start
      if (start !== null) return
      startScreenSince = Date.now()
      setIsStartScreen(true)
    }

    const loadEnding = async (): Promise<void> => {
      const { clientWidth: width, clientHeight: height } = canvas
      let frames: WindowFrame[]
      try {
        frames = await getWindowFrames()
      } catch (error) {
        // macOS may report no display. The lines then become the edge of the page.
        console.error('Failed to load the window frames:', error)
        frames = [{ x: 0, y: 0, width, height }]
      }
      ending = planEnding(frames, width, height)
    }

    const handleMouseMove = (): void => {
      if (startRef.current === null) return
      const t = (Date.now() - startRef.current) / 1000
      if (answersPointer(t)) movedAt = t
    }

    const draw = (): void => {
      if (signal.aborted) return
      requestAnimationFrame(draw)
      const start = startRef.current
      // The screen stays black until Rust answers.
      if (start === null && startScreenSince === null) return

      const now = Date.now()
      const t = start === null ? null : (now - start) / 1000
      if (t !== null && t >= LINES_START && !hasAskedForFrames) {
        hasAskedForFrames = true
        loadEnding().catch(console.error)
      }

      const { clientWidth: width, clientHeight: height } = canvas
      const scale = window.devicePixelRatio
      // A new size also clears the canvas, so set it only after a real change.
      if (
        canvas.width !== Math.round(width * scale) ||
        canvas.height !== Math.round(height * scale)
      ) {
        canvas.width = Math.round(width * scale)
        canvas.height = Math.round(height * scale)
      }
      context.setTransform(scale, 0, 0, scale, 0, 0)
      context.clearRect(0, 0, width, height)
      const view = {
        width,
        height,
        movedAt,
        clock: now / 1000,
        isMotionReduced: reduceMotion.matches,
        ending,
      }
      const scene =
        t === null
          ? startScreenAt((now - (startScreenSince ?? now)) / 1000, view)
          : sceneAt(t, view)
      paint(context, scene, width)
    }

    loadStart().catch((error: unknown) => {
      console.error('Failed to load the start of Mental Reset Mode:', error)
    })
    window.addEventListener('mousemove', handleMouseMove, { signal })
    draw()

    return (): void => {
      controller.abort()
    }
  }, [])

  /** Starts the 10 minutes. Called by a press on the circle. */
  const begin = async (): Promise<void> => {
    const start = await beginMentalReset()
    // Esc was faster, and Rust already hides the window.
    if (start === null) return
    startRef.current = start
    setIsStartScreen(false)
  }

  return (
    <dialog
      ref={dialogRef}
      aria-label="Mental Reset Mode. Ends in 10 minutes. Press Esc to exit."
      // Esc would close the dialog and show the page behind it. Rust ends the mode.
      onCancel={(event) => event.preventDefault()}
      // A modal dialog has a maximum size, a border, padding and a focus ring by default.
      className={cn(
        'm-0 h-full max-h-none w-full max-w-none border-0 p-0 outline-none',
        'overflow-hidden bg-black',
        // The user needs the cursor to press the circle.
        isStartScreen ? 'cursor-default' : 'cursor-none',
      )}
    >
      <canvas ref={canvasRef} className="block size-full" />
      {/* The canvas draws the circle. This lies over it and takes the press. */}
      {isStartScreen && (
        <button
          type="button"
          aria-label="Start Mental Reset Mode"
          onClick={() => {
            begin().catch((error: unknown) => {
              console.error('Failed to start the 10 minutes:', error)
            })
          }}
          className="absolute top-1/2 left-1/2 size-18 -translate-x-1/2 -translate-y-1/2
            cursor-pointer rounded-full outline-none transition-colors
            hover:bg-white/10 focus-visible:bg-white/10 active:bg-white/20"
        />
      )}
    </dialog>
  )
}
