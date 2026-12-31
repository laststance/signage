/**
 * ShortcutInput Component
 * A keyboard shortcut capture input that records key combinations
 * and converts them to an accelerator string.
 */
import { useState, useCallback, useRef, useEffect } from 'react'

import { Button } from '@/app/components/ui/button'
import { Input } from '@/app/components/ui/input'
import { describeShortcut } from '@/app/lib/desktop'
import { cn } from '@/app/lib/utils'

interface ShortcutInputProps {
  value: string
  onChange: (shortcut: string) => void
  className?: string
}

/**
 * Keeps the text that shows a shortcut, such as `⌘ ⇧ Z`.
 *
 * Asks the Rust core again when `shortcut` changes, so the text follows a moment
 * later. Used by `ShortcutInput` and for **Current** in `SettingsPage`.
 *
 * @returns The text, and a function that replaces it at once.
 */
export function useShortcutLabel(shortcut: string) {
  const [label, setLabel] = useState('')

  useEffect(() => {
    let isCurrent = true
    const updateLabel = async (): Promise<void> => {
      const description = await describeShortcut(shortcut)
      // An unusable shortcut in the settings file shows as it is.
      if (isCurrent) setLabel(description ?? shortcut)
    }
    updateLabel().catch((error: unknown) => {
      console.error('Failed to read the shortcut:', error)
    })
    return (): void => {
      isCurrent = false
    }
  }, [shortcut])

  return [label, setLabel] as const
}

/**
 * Converts a keyboard event to an accelerator string, such as
 * `CommandOrControl+Shift+S`. `src-tauri/src/shortcuts.rs` parses it.
 *
 * @returns `null` when the pressed keys cannot be a shortcut
 */
function eventToAccelerator(e: KeyboardEvent): string | null {
  const modifiers: string[] = []

  // Check for modifier keys only
  if (
    e.key === 'Meta' ||
    e.key === 'Control' ||
    e.key === 'Shift' ||
    e.key === 'Alt'
  ) {
    return null // Don't record modifier-only presses
  }

  // Build modifier string
  if (e.metaKey || e.ctrlKey) {
    modifiers.push('CommandOrControl')
  }
  if (e.shiftKey) {
    modifiers.push('Shift')
  }
  if (e.altKey) {
    modifiers.push('Alt')
  }

  // Handle function keys
  if (/^F\d+$/.test(e.key)) {
    // F1-F12 can be used alone
    return [...modifiers, e.key].join('+')
  }

  // For other keys, require at least one modifier
  if (modifiers.length === 0) {
    return null
  }

  // `code` names the key by its place. `key` changes with Option, with Shift and
  // with the keyboard layout: M on a French keyboard is "Semicolon" here.
  const key =
    e.code === 'Enter' ? 'Return' : e.code.replace(/^(?:Key|Digit|Arrow)/, '')

  return [...modifiers, key].join('+')
}

export default function ShortcutInput({
  value,
  onChange,
  className,
}: ShortcutInputProps) {
  const [isRecording, setIsRecording] = useState(false)
  const [isRefused, setIsRefused] = useState(false)
  const [label, setLabel] = useShortcutLabel(value)
  const inputRef = useRef<HTMLInputElement>(null)

  const prompt = isRefused ? 'This key cannot be used' : 'Press keys...'

  /**
   * Takes a pressed shortcut, or refuses one that Signage cannot register.
   */
  const record = useCallback(
    async (accelerator: string): Promise<void> => {
      const description = await describeShortcut(accelerator)
      // Some keys of ISO and JIS keyboards cannot be a global shortcut.
      if (description === null) {
        setIsRefused(true)
        return
      }
      onChange(accelerator)
      setLabel(description)
      setIsRecording(false)
    },
    [onChange, setLabel],
  )

  const handleKeyDown = useCallback(
    (e: React.KeyboardEvent<HTMLInputElement>) => {
      e.preventDefault()
      e.stopPropagation()

      if (!isRecording) return

      // Handle Escape to cancel
      if (e.key === 'Escape') {
        setIsRecording(false)
        return
      }

      // Handle Backspace to clear
      if (
        e.key === 'Backspace' &&
        !e.metaKey &&
        !e.ctrlKey &&
        !e.shiftKey &&
        !e.altKey
      ) {
        onChange('')
        setLabel('')
        setIsRecording(false)
        return
      }

      const accelerator = eventToAccelerator(e.nativeEvent)
      if (accelerator) {
        record(accelerator).catch((error: unknown) => {
          console.error('Failed to record the shortcut:', error)
        })
      }
    },
    [isRecording, onChange, record, setLabel],
  )

  const handleFocus = useCallback(() => {
    setIsRecording(true)
    setIsRefused(false)
  }, [])

  const handleBlur = useCallback(() => {
    setIsRecording(false)
  }, [])

  const handleClear = useCallback(() => {
    onChange('')
    inputRef.current?.focus()
  }, [onChange])

  return (
    <div className={cn('flex gap-2', className)}>
      <div className="flex-1">
        <Input
          ref={inputRef}
          type="text"
          value={isRecording ? prompt : label}
          readOnly
          onKeyDown={handleKeyDown}
          onFocus={handleFocus}
          onBlur={handleBlur}
          className={cn(
            'font-mono text-center cursor-pointer',
            isRecording && 'ring-2 ring-blue-500 ring-offset-2',
          )}
        />
      </div>
      {value && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={handleClear}
          className="shrink-0"
        >
          Clear
        </Button>
      )}
    </div>
  )
}
