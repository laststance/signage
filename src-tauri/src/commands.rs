//! What the pages may call. `app/lib/desktop.ts` has one function per command.

use tauri::{AppHandle, WebviewWindow};

use crate::{
    keyboard_layout::KeyboardLayout,
    login_item, mental_reset, menu,
    settings::{with_store, Settings},
    shortcuts, tray, updater, visual_mode,
    visual_mode::VisualMode,
    window_frames,
    window_frames::Frame,
    windows,
};

type CommandResult = Result<(), String>;

fn save(app: &AppHandle, change: impl Fn(&mut Settings)) -> CommandResult {
    with_store(app, |store| store.update(change))
        .map_err(|error| format!("Failed to save settings: {error}"))
}

/// Fills the Settings window. It asks when it opens and when it gets focus.
#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    let mut settings = with_store(&app, |store| store.get().clone());
    // The user can change this in System Settings, so macOS knows better.
    if let Some(enabled) = login_item::is_enabled() {
        settings.start_at_login = enabled;
    }
    settings
}

/// Handles the **Show in menu bar** switch.
#[tauri::command]
pub fn set_show_in_menu_bar(app: AppHandle, show: bool) -> CommandResult {
    tray::set_visible(&app, show)?;
    save(&app, |settings| settings.show_in_menu_bar = show).inspect_err(|_| {
        // Not saved, so the icon goes back to the saved setting, like the switch.
        let saved = with_store(&app, |store| store.get().show_in_menu_bar);
        if let Err(error) = tray::set_visible(&app, saved) {
            log::error!("Failed to restore the menu bar icon: {error}");
        }
    })
}

/// Handles the **Hide App Icon** switch.
#[tauri::command]
pub fn set_hide_app_icon(app: AppHandle, hide: bool) -> CommandResult {
    save(&app, |settings| settings.hide_app_icon = hide)?;
    windows::set_hide_app_icon(&app, hide);
    Ok(())
}

/// Handles the **Start at Login** switch. Fails when macOS refuses.
#[tauri::command]
pub fn set_start_at_login(app: AppHandle, start: bool) -> CommandResult {
    login_item::set_enabled(start)?;
    let saved = save(&app, |settings| settings.start_at_login = start);
    // In the packaged app, macOS has the real state. The file is only for a
    // return to 1.x, so a failed save must not look like a failed change.
    if login_item::is_enabled().is_some() {
        return saved.or_else(|error| {
            log::warn!("{error}");
            Ok(())
        });
    }
    saved
}

/// Handles **Open Mental Reset Mode when idle**. 0 minutes is off.
///
/// The loop in `idle.rs` reads the setting each time it looks, so nothing restarts.
#[tauri::command]
pub fn set_mental_reset_after_idle_minutes(app: AppHandle, minutes: u64) -> CommandResult {
    save(&app, |settings| {
        settings.mental_reset_after_idle_minutes = minutes;
    })
}

/// Tells Settings how to show a shortcut on the current keyboard layout.
///
/// Settings asks for each shortcut it shows and for each one the user presses.
/// Returns `None` (`null` in the page) when Signage cannot use the shortcut.
#[tauri::command]
pub fn describe_shortcut(shortcut: String) -> Option<String> {
    shortcuts::display(&shortcut, KeyboardLayout::current().as_ref())
}

/// Handles **Save Changes** in Settings.
///
/// Returns `false` when the shortcut is not usable. The old one then stays.
#[tauri::command]
pub fn change_shortcut(app: AppHandle, shortcut: String) -> bool {
    shortcuts::change(&app, &shortcut)
}

/// Handles **Reset to Default** in Settings. Returns the same as [`change_shortcut`].
#[tauri::command]
pub fn reset_shortcut(app: AppHandle) -> bool {
    shortcuts::change(&app, shortcuts::DEFAULT_TOGGLE_SHORTCUT)
}

/// Tells the canvas its visual mode after a page load.
#[tauri::command]
pub fn get_visual_mode(app: AppHandle) -> VisualMode {
    visual_mode::current(&app)
}

/// Tells the canvas when Mental Reset Mode started, in milliseconds since 1970.
///
/// The canvas asks each time it mounts, also after a reload. Returns `None`
/// (`null` in the page) while the start screen waits for a press.
#[tauri::command]
pub fn get_mental_reset_start(app: AppHandle) -> Option<u64> {
    mental_reset::start_ms(&app)
}

/// Handles a press on the circle of the start screen. Returns the same as
/// [`get_mental_reset_start`].
#[tauri::command]
pub fn begin_mental_reset(app: AppHandle) -> Option<u64> {
    mental_reset::begin(&app)
}

/// Tells the canvas where the windows behind Signage are, from front to back.
///
/// The canvas asks near the end of Mental Reset Mode. The list is never empty.
#[tauri::command]
pub fn get_window_frames(window: WebviewWindow) -> Result<Vec<Frame>, String> {
    window_frames::current(&window)
}

/// Runs an item of the HTML titlebar menu on the window that shows it.
#[tauri::command]
pub fn run_action(app: AppHandle, window: WebviewWindow, action: menu::Action) {
    menu::run(&app, action, Some(window));
}

#[tauri::command]
pub fn get_update_status(app: AppHandle) -> updater::Status {
    updater::status(&app)
}

/// Settings can check first and offer the download separately.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle, download: bool) {
    updater::check(&app, download).await;
}

/// Handles **Restart** in the update banner.
#[tauri::command]
pub async fn install_update(app: AppHandle) {
    updater::install_and_restart(app).await;
}
