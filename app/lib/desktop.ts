/**
 * All calls from the pages to the Rust core.
 *
 * Each function calls one command in `src-tauri/src/commands.rs`.
 */
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

/** What the Settings window edits. `src-tauri/src/settings.rs` owns the defaults. */
export interface Settings {
  toggleShortcut: string
  showInMenuBar: boolean
  hideAppIcon: boolean
  startAtLogin: boolean
  /** 0, 5, 10, 15 or 30. 0 is off. */
  mentalResetAfterIdleMinutes: number
}

/**
 * The visual mode of the main window.
 *
 * - `default`: the pointer moves the fluid
 * - `blackmirror`: a black screen
 * - `mentalreset`: a 10-minute break that ends by itself
 */
export type VisualMode = 'default' | 'blackmirror' | 'mentalreset'

/** Position and size of a window behind Signage, in page pixels. */
export interface WindowFrame {
  x: number
  y: number
  width: number
  height: number
}

export interface UpdateInfo {
  version: string
  releaseDate?: string | null
  releaseNotes?: string | null
}

export interface UpdateProgress {
  percent: number
  bytesPerSecond: number
  transferred: number
  total: number
}

export type UpdateStatus =
  | { state: 'idle' | 'checking' | 'current' }
  | { state: 'available' | 'ready'; version: string }
  | { state: 'downloading'; percent: number | null }
  | { state: 'error'; message: string }

/** Events that Rust sends, with their payloads. */
interface DesktopEvents {
  'visual-mode-changed': VisualMode
  'show-updates': null
  'update-status': UpdateStatus
  'update-checking': null
  'update-available': UpdateInfo
  'update-not-available': null
  'update-progress': UpdateProgress
  'update-downloaded': UpdateInfo
  'update-error': string
}

/** The part of `Action` in `src-tauri/src/menu.rs` that the titlebar menu uses. */
export type TitlebarAction =
  | 'reload'
  | 'force-reload'
  | 'toggle-dev-tools'
  | 'actual-size'
  | 'zoom-in'
  | 'zoom-out'
  | 'toggle-fullscreen'
  | 'minimize'
  | 'toggle-maximize'
  | 'close'
  | 'open-website'

/** Fills the Settings window when it opens and when it gets focus. */
export const getSettings = async (): Promise<Settings> => invoke('get_settings')

/**
 * Applies the **Show in menu bar** switch.
 *
 * @throws When the settings file cannot be saved.
 */
export const setShowInMenuBar = async (show: boolean): Promise<void> =>
  invoke('set_show_in_menu_bar', { show })

/**
 * Applies the **Hide App Icon** switch.
 *
 * @throws When the settings file cannot be saved.
 */
export const setHideAppIcon = async (hide: boolean): Promise<void> =>
  invoke('set_hide_app_icon', { hide })

/**
 * Applies the **Start at Login** switch.
 *
 * @throws When macOS refuses, for example after a change in System Settings.
 */
export const setStartAtLogin = async (start: boolean): Promise<void> =>
  invoke('set_start_at_login', { start })

/**
 * Applies the **Open Mental Reset Mode when idle** choice.
 *
 * @param minutes - One of the choices in Settings. 0 is off.
 * @throws When the settings file cannot be saved.
 */
export const setMentalResetAfterIdleMinutes = async (
  minutes: number,
): Promise<void> => invoke('set_mental_reset_after_idle_minutes', { minutes })

/**
 * Asks how a shortcut looks on the current keyboard layout, such as `⌘ ⇧ Z`.
 *
 * A saved letter names a key by its place on a US keyboard, and only macOS knows
 * what is printed there. Called by `ShortcutInput` and `useShortcutLabel`.
 *
 * @returns `null` when Signage cannot use the shortcut.
 */
export const describeShortcut = async (
  shortcut: string,
): Promise<string | null> => invoke('describe_shortcut', { shortcut })

/**
 * Saves a new global shortcut. Called by **Save Changes** in Settings.
 *
 * @returns `false` when the shortcut is not usable. The old one then stays.
 */
export const changeShortcut = async (shortcut: string): Promise<boolean> =>
  invoke('change_shortcut', { shortcut })

/**
 * Brings back the default shortcut. Called by **Reset to Default** in Settings.
 *
 * @returns The same as {@link changeShortcut}.
 */
export const resetShortcut = async (): Promise<boolean> =>
  invoke('reset_shortcut')

/** Asks for the mode after a page load. Called by `useVisualMode`. */
export const getVisualMode = async (): Promise<VisualMode> =>
  invoke('get_visual_mode')

/**
 * Asks when Mental Reset Mode started. Called by `MentalReset` when it opens.
 *
 * @returns Milliseconds since 1970, or `null` while the start screen waits.
 */
export const getMentalResetStart = async (): Promise<number | null> =>
  invoke('get_mental_reset_start')

/**
 * Starts the 10 minutes. Called by the circle on the start screen of `MentalReset`.
 *
 * @returns The same as {@link getMentalResetStart}. `null` when Esc was faster.
 */
export const beginMentalReset = async (): Promise<number | null> =>
  invoke('begin_mental_reset')

/**
 * Asks where the windows behind Signage are. Called by `MentalReset` for its
 * last animation.
 *
 * @returns The front window first. Without a usable window, the edge of the screen.
 */
export const getWindowFrames = async (): Promise<WindowFrame[]> =>
  invoke('get_window_frames')

/** Runs an item of the titlebar menu on this window. Called by `Titlebar`. */
export const runAction = async (action: TitlebarAction): Promise<void> =>
  invoke('run_action', { action })

export const getUpdateStatus = async (): Promise<UpdateStatus> =>
  invoke('get_update_status')

/** The banner retries the download. Settings can ask for a preview first. */
export const checkForUpdates = async (download = true): Promise<void> =>
  invoke('check_for_updates', { download })

/** Installs the update and restarts. Called by **Restart** in the update banner. */
export const installUpdate = async (): Promise<void> => invoke('install_update')

/**
 * Listens to an event from Rust, for use inside `useEffect`.
 *
 * `listen` answers later. This stops the listener even when the component is
 * gone before that, which happens on every mount under React StrictMode.
 * Outside the app, for example in a browser, it does nothing.
 *
 * @param event - Name of the event.
 * @param callback - Runs with the payload of each event.
 * @param onListening - Runs once no event can be missed anymore. Ask for the
 *   current state here.
 * @returns Stops listening.
 *
 * @example
 * ```ts
 * useEffect(() => subscribe('update-error', setErrorMessage), [])
 * ```
 */
export function subscribe<Name extends keyof DesktopEvents>(
  event: Name,
  callback: (payload: DesktopEvents[Name]) => void,
  onListening?: () => void,
): () => void {
  if (!isTauri()) return (): void => {}

  let isActive = true
  const stopListening = listen<DesktopEvents[Name]>(event, ({ payload }) => {
    if (isActive) callback(payload)
  })
  stopListening
    .catch((error: unknown) => {
      console.error(`Failed to listen to ${event}:`, error)
    })
    .finally(() => {
      // Without events, the current state is still worth showing.
      if (isActive) onListening?.()
    })

  return (): void => {
    isActive = false
    // The failure is already in the console.
    stopListening.then((stop) => stop()).catch(() => {})
  }
}
