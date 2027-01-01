/**
 * SettingsPage Component
 * Main settings interface for the application.
 * Extensible design for future settings additions.
 */
import { useState, useEffect, useCallback, type ChangeEvent } from 'react'

import { Button } from '@/app/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/app/components/ui/card'
import { Label } from '@/app/components/ui/label'
import { Separator } from '@/app/components/ui/separator'
import { Switch } from '@/app/components/ui/switch'
import {
  changeShortcut,
  getSettings,
  resetShortcut,
  setHideAppIcon,
  setMentalResetAfterIdleMinutes,
  setShowInMenuBar,
  setStartAtLogin,
  subscribe,
  type Settings,
} from '@/app/lib/desktop'

import AboutSignage from './AboutSignage'
import ShortcutInput, { useShortcutLabel } from './ShortcutInput'

/** Shown for a moment, until the Rust core answers. */
const INITIAL_SETTINGS: Settings = {
  toggleShortcut: 'CommandOrControl+Shift+S',
  showInMenuBar: true,
  hideAppIcon: false,
  startAtLogin: false,
  mentalResetAfterIdleMinutes: 0,
}

export default function SettingsPage() {
  const [section, setSection] = useState(() =>
    window.location.hash === '#updates' ? 'About Signage' : 'General',
  )
  const [settings, setSettings] = useState(INITIAL_SETTINGS)
  const [originalSettings, setOriginalSettings] = useState(INITIAL_SETTINGS)
  const [isSaving, setIsSaving] = useState(false)
  const [saveMessage, setSaveMessage] = useState<string | null>(null)
  const [currentShortcut] = useShortcutLabel(originalSettings.toggleShortcut)

  useEffect(
    () => subscribe('show-updates', () => setSection('About Signage')),
    [],
  )

  // Load current settings on mount
  useEffect(() => {
    const loadSettings = async (): Promise<void> => {
      try {
        const initialSettings = await getSettings()
        setSettings(initialSettings)
        setOriginalSettings(initialSettings)
      } catch (error) {
        console.error('Failed to load settings:', error)
      }
    }
    loadSettings()
  }, [])

  // The user may change the login item in System Settings and come back
  useEffect(() => {
    const refreshStartAtLogin = (): void => {
      getSettings()
        .then(({ startAtLogin }) => {
          setSettings((prev) => ({ ...prev, startAtLogin }))
          setOriginalSettings((prev) => ({ ...prev, startAtLogin }))
        })
        .catch((error: unknown) => {
          console.error('Failed to refresh Start at Login:', error)
        })
    }
    window.addEventListener('focus', refreshStartAtLogin)
    return (): void => {
      window.removeEventListener('focus', refreshStartAtLogin)
    }
  }, [])

  const handleShortcutChange = useCallback((shortcut: string) => {
    setSettings((prev) => ({ ...prev, toggleShortcut: shortcut }))
    setSaveMessage(null)
  }, [])

  /**
   * Shows a change in the General card at once, then applies it.
   *
   * The control goes back when the change fails, so it never shows a state that
   * macOS or the settings file does not have. Called by the three switches and
   * the idle time.
   *
   * @param apply - Sends the change to the Rust core.
   * @param failureMessage - Shown when `apply` fails.
   */
  const applySetting = useCallback(
    async <Name extends Exclude<keyof Settings, 'toggleShortcut'>>(
      setting: Name,
      value: Settings[Name],
      apply: (value: Settings[Name]) => Promise<void>,
      failureMessage: string,
    ) => {
      setSettings((prev) => ({ ...prev, [setting]: value }))
      setSaveMessage(null)
      try {
        await apply(value)
        // Set both: a refresh with the old state may have arrived meanwhile.
        setSettings((prev) => ({ ...prev, [setting]: value }))
        setOriginalSettings((prev) => ({ ...prev, [setting]: value }))
      } catch (error) {
        console.error(`Failed to update ${setting}:`, error)
        setSaveMessage(failureMessage)
        // Ask Rust for the value, because the user may have clicked twice
        const saved = await getSettings()
        setSettings((prev) => ({ ...prev, [setting]: saved[setting] }))
      }
    },
    [],
  )

  const handleShowInMenuBarChange = async (checked: boolean): Promise<void> =>
    applySetting(
      'showInMenuBar',
      checked,
      setShowInMenuBar,
      'Could not change Show in menu bar.',
    )

  const handleHideAppIconChange = async (checked: boolean): Promise<void> =>
    applySetting(
      'hideAppIcon',
      checked,
      setHideAppIcon,
      'Could not change Hide App Icon.',
    )

  const handleStartAtLoginChange = async (checked: boolean): Promise<void> =>
    applySetting(
      'startAtLogin',
      checked,
      setStartAtLogin,
      'Could not change Start at Login. Check Login Items in System Settings.',
    )

  const handleIdleMinutesChange = async (
    event: ChangeEvent<HTMLSelectElement>,
  ): Promise<void> =>
    applySetting(
      'mentalResetAfterIdleMinutes',
      Number(event.target.value),
      setMentalResetAfterIdleMinutes,
      'Could not change Open Mental Reset Mode when idle.',
    )

  const handleSave = useCallback(async () => {
    setIsSaving(true)
    setSaveMessage(null)

    try {
      const success = await changeShortcut(settings.toggleShortcut)
      if (success) {
        setOriginalSettings((prev) => ({
          ...prev,
          toggleShortcut: settings.toggleShortcut,
        }))
        setSaveMessage('Settings saved successfully!')
        setTimeout(() => setSaveMessage(null), 3000)
      } else {
        setSaveMessage(
          'Failed to register shortcut. It may be in use by another application.',
        )
      }
    } catch (error) {
      console.error('Failed to save settings:', error)
      setSaveMessage('An error occurred while saving.')
    } finally {
      setIsSaving(false)
    }
  }, [settings])

  const handleReset = useCallback(async () => {
    setIsSaving(true)
    setSaveMessage(null)

    try {
      const success = await resetShortcut()
      if (success) {
        const { toggleShortcut } = await getSettings()
        setSettings((prev) => ({ ...prev, toggleShortcut }))
        setOriginalSettings((prev) => ({ ...prev, toggleShortcut }))
        setSaveMessage('Settings reset to default!')
        setTimeout(() => setSaveMessage(null), 3000)
      } else {
        setSaveMessage('Failed to reset settings.')
      }
    } catch (error) {
      console.error('Failed to reset settings:', error)
      setSaveMessage('An error occurred while resetting.')
    } finally {
      setIsSaving(false)
    }
  }, [])

  const handleCancel = useCallback(() => {
    setSettings(originalSettings)
    setSaveMessage(null)
  }, [originalSettings])

  const shortcutHasChanges =
    settings.toggleShortcut !== originalSettings.toggleShortcut

  return (
    <div className="mx-auto max-w-lg px-5 pb-5">
      <nav
        aria-label="Settings"
        className="sticky top-0 z-10 flex justify-center bg-background py-4"
      >
        <div className="flex rounded-lg bg-muted p-1">
          {['General', 'About Signage'].map((name) => (
            <button
              key={name}
              aria-pressed={section === name}
              className="min-w-32 rounded-md px-3 py-1 text-sm font-medium text-muted-foreground hover:text-foreground aria-pressed:bg-white/15 aria-pressed:text-white aria-pressed:shadow-sm"
              onClick={() => setSection(name)}
            >
              {name}
            </button>
          ))}
        </div>
      </nav>
      {section === 'About Signage' ? (
        <AboutSignage />
      ) : (
        <div className="space-y-4">
          {/* General Section */}
          <Card>
            <CardHeader>
              <CardTitle className="text-lg">General</CardTitle>
              <CardDescription>
                Control how Signage appears and behaves on your system.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-4">
              {/* Show in Menu Bar */}
              <div className="flex items-center justify-between">
                <div className="space-y-0.5">
                  <Label htmlFor="show-in-menu-bar">Show in menu bar</Label>
                  <p className="text-xs text-muted-foreground">
                    Display Signage icon in the macOS menu bar
                  </p>
                </div>
                <Switch
                  id="show-in-menu-bar"
                  checked={settings.showInMenuBar}
                  onCheckedChange={handleShowInMenuBarChange}
                />
              </div>

              <Separator />

              {/* Hide App Icon */}
              <div className="flex items-center justify-between">
                <div className="space-y-0.5">
                  <Label htmlFor="hide-app-icon">Hide App Icon</Label>
                  <p className="text-xs text-muted-foreground">
                    Hide Signage from the Dock when not in use
                  </p>
                </div>
                <Switch
                  id="hide-app-icon"
                  checked={settings.hideAppIcon}
                  onCheckedChange={handleHideAppIconChange}
                />
              </div>

              <Separator />

              {/* Start at Login */}
              <div className="flex items-center justify-between">
                <div className="space-y-0.5">
                  <Label htmlFor="start-at-login">Start at Login</Label>
                  <p className="text-xs text-muted-foreground">
                    Launch Signage automatically when you log in
                  </p>
                </div>
                <Switch
                  id="start-at-login"
                  checked={settings.startAtLogin}
                  onCheckedChange={handleStartAtLoginChange}
                />
              </div>

              <Separator />

              {/* Open Mental Reset Mode when idle */}
              <div className="flex items-center justify-between gap-4">
                <div className="space-y-0.5">
                  <Label htmlFor="mental-reset-after-idle">
                    Open Mental Reset Mode when idle
                  </Label>
                  <p className="text-xs text-muted-foreground">
                    Shows the start screen after this time without input. Waits
                    while a video, a call or another app keeps the display on.
                  </p>
                </div>
                <select
                  id="mental-reset-after-idle"
                  value={settings.mentalResetAfterIdleMinutes}
                  onChange={handleIdleMinutesChange}
                  className="h-9 shrink-0 rounded-md border border-input bg-transparent px-3 py-1 text-sm shadow-xs transition-[color,box-shadow] outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                >
                  <option value={0}>Off</option>
                  <option value={5}>5 minutes</option>
                  <option value={10}>10 minutes</option>
                  <option value={15}>15 minutes</option>
                  <option value={30}>30 minutes</option>
                </select>
              </div>
            </CardContent>
          </Card>

          {/* Keyboard Shortcuts Section */}
          <Card>
            <CardHeader>
              <CardTitle className="text-lg">Keyboard Shortcuts</CardTitle>
              <CardDescription>
                Customize global keyboard shortcuts that work even when other
                apps are active.
              </CardDescription>
            </CardHeader>
            <CardContent className="space-y-4">
              <div className="space-y-2">
                <Label htmlFor="toggle-shortcut">Toggle Signage</Label>
                <ShortcutInput
                  value={settings.toggleShortcut}
                  onChange={handleShortcutChange}
                />
                <p className="text-xs text-muted-foreground">
                  Click the input field and press your desired key combination.
                  Use modifier keys (⌘, ⇧, ⌥) with a letter, number, or function
                  key.
                </p>
              </div>

              <div className="flex items-center gap-2 pt-2">
                <div className="text-sm text-muted-foreground">
                  Current: <span className="font-mono">{currentShortcut}</span>
                </div>
              </div>
            </CardContent>
          </Card>

          {/* Save Message */}
          {saveMessage && (
            <div
              className={`text-sm p-3 rounded-md ${
                saveMessage.includes('success') || saveMessage.includes('reset')
                  ? 'bg-green-50 text-green-700 dark:bg-green-900/20 dark:text-green-400'
                  : 'bg-red-50 text-red-700 dark:bg-red-900/20 dark:text-red-400'
              }`}
            >
              {saveMessage}
            </div>
          )}

          {/* Action Buttons */}
          <div className="flex flex-wrap gap-2 justify-between items-center">
            <Button variant="outline" onClick={handleReset} disabled={isSaving}>
              Reset to Default
            </Button>

            <div className="flex gap-2">
              <Button
                variant="ghost"
                onClick={handleCancel}
                disabled={!shortcutHasChanges || isSaving}
              >
                Cancel
              </Button>
              <Button
                onClick={handleSave}
                disabled={!shortcutHasChanges || isSaving}
              >
                {isSaving ? 'Saving...' : 'Save Changes'}
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
