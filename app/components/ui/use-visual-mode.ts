import { useEffect, useState } from 'react'

import { getVisualMode, subscribe, type VisualMode } from '@/app/lib/desktop'

/**
 * Follows the mode the user picks in the app menu or the menu bar menu.
 *
 * Used by `App` and `SplashCursor`. The Rust core keeps the mode, so a reload
 * of the page asks for it first.
 *
 * @returns The current mode. `default` until the Rust core answers.
 */
export function useVisualMode(): VisualMode {
  const [visualMode, setVisualMode] = useState<VisualMode>('default')

  useEffect(() => {
    let hasNewerMode = false

    const loadMode = async (): Promise<void> => {
      const mode = await getVisualMode()
      // The user may pick another mode before the answer arrives.
      if (!hasNewerMode) setVisualMode(mode)
    }

    return subscribe(
      'visual-mode-changed',
      (mode) => {
        hasNewerMode = true
        setVisualMode(mode)
      },
      () => {
        loadMode().catch((error: unknown) => {
          console.error('Failed to load the visual mode:', error)
        })
      },
    )
  }, [])

  return visualMode
}
