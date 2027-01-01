//! The main window, the Settings window and the Dock icon.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
use tauri::{
    window::Color, ActivationPolicy, AppHandle, Emitter, LogicalPosition, Manager, TitleBarStyle,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};

use crate::{mental_reset, menu};

pub const MAIN_WINDOW: &str = "main";
pub const SETTINGS_WINDOW: &str = "settings";

/// Places the window buttons where Signage 1.x had them.
const TRAFFIC_LIGHT_POSITION: LogicalPosition<f64> = LogicalPosition { x: 12.0, y: 20.0 };

/// How long macOS may take to give a window the focus it asked for.
const FOCUS_TIMEOUT: Duration = Duration::from_secs(1);

/// Whether the Dock shows the Signage icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Visible,
    Hidden,
}

/// Decides whether the Dock icon is hidden.
///
/// macOS shows no app menu for an app without a Dock icon. So the icon must
/// stay while a Signage window has focus, even with **Hide App Icon** on.
#[derive(Debug)]
pub struct DockIcon {
    hide_app_icon: bool,
    current: Visibility,
}

impl DockIcon {
    /// Starts with the icon visible, because the main window opens at launch.
    pub fn new(hide_app_icon: bool) -> Self {
        Self {
            hide_app_icon,
            current: Visibility::Visible,
        }
    }

    /// Brings the icon back before a window comes to the front.
    ///
    /// macOS keeps the menu of the other app when the icon only appears after
    /// Signage became active. Same result as [`Self::sync`].
    fn reveal(&mut self) -> Option<Visibility> {
        self.sync(true)
    }

    /// Stores the **Hide App Icon** setting. Same result as [`Self::sync`].
    fn set_hide_app_icon(&mut self, hide: bool, any_window_focused: bool) -> Option<Visibility> {
        self.hide_app_icon = hide;
        self.sync(any_window_focused)
    }

    /// Returns the new state, or `None` when nothing changes.
    ///
    /// Changing the policy can itself move focus, so callers must skip `None`.
    fn sync(&mut self, any_window_focused: bool) -> Option<Visibility> {
        let next = if self.hide_app_icon && !any_window_focused {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        (next != self.current).then(|| {
            self.current = next;
            next
        })
    }
}

/// Creates the main window. `main.rs` calls this once at launch.
///
/// The window appears maximized after the first page load, so the user never
/// sees an empty frame.
pub fn create_main(app: &AppHandle) -> tauri::Result<()> {
    let shown = AtomicBool::new(false);
    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Signage")
        .inner_size(900.0, 670.0)
        .title_bar_style(TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(TRAFFIC_LIGHT_POSITION)
        .background_color(Color(0, 0, 0, 255))
        .visible(false)
        .on_page_load(move |window, payload| {
            // Reload also ends here. A hidden window must then stay hidden.
            if payload.event() == tauri::webview::PageLoadEvent::Finished
                && !shown.swap(true, Ordering::Relaxed)
            {
                bring_to_front(&window);
            }
        })
        .build()?;
    // Not after the page load: Mental Reset Mode can start before that, and it
    // goes back to the size the window has now.
    log_if_failed("maximize Signage", window.maximize());
    Ok(())
}

pub enum SettingsTarget {
    Default,
    Updates,
}

/// **Check for Updates…** shows the result even when the main window is hidden.
pub fn open_settings(app: &AppHandle, target: SettingsTarget) {
    // One Settings window is enough.
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
        if matches!(target, SettingsTarget::Updates) {
            log_if_failed(
                "show updates",
                app.emit_to(SETTINGS_WINDOW, "show-updates", ()),
            );
        }
        bring_to_front(&window);
        return;
    }
    // A new page cannot receive events until its listeners are registered.
    let page = match target {
        SettingsTarget::Default => "settings.html",
        SettingsTarget::Updates => "settings.html#updates",
    };
    let window = WebviewWindowBuilder::new(app, SETTINGS_WINDOW, WebviewUrl::App(page.into()))
        .title("Signage Settings")
        .theme(Some(tauri::Theme::Dark))
        .background_color(Color(24, 24, 24, 255))
        .inner_size(520.0, 660.0)
        .min_inner_size(400.0, 500.0)
        .minimizable(false)
        .maximizable(false)
        .visible(false)
        .on_page_load(|window, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                bring_to_front(&window);
            }
        })
        .build()
        .and_then(|window| block_full_screen(&window).map(drop));
    log_if_failed("open Settings", window);
}

/// Closes Settings when it is open.
///
/// Called by [`toggle_main`] and when Mental Reset Mode starts, so one Signage
/// window is left.
pub fn close_settings(app: &AppHandle) {
    if let Some(settings) = app.get_webview_window(SETTINGS_WINDOW) {
        log_if_failed("close Settings", settings.close());
    }
}

/// Turns off full screen for one window. macOS then disables its menu item too.
///
/// Tauri has no setting for this. `maximizable(false)` only disables the button.
/// Called for Settings, and for the main window during Mental Reset Mode.
///
/// Returns the old behavior, for a window that gets full screen back later.
pub fn block_full_screen(window: &WebviewWindow) -> tauri::Result<NSWindowCollectionBehavior> {
    let ns_window = ns_window(window)?;
    let old_behavior = ns_window.collectionBehavior();
    ns_window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenNone);
    Ok(old_behavior)
}

/// Returns the AppKit window, for calls that Tauri does not have.
///
/// Call this on the main thread only. Menu events, window events and commands
/// without `async` run there.
pub fn ns_window(window: &WebviewWindow) -> tauri::Result<Retained<NSWindow>> {
    let ns_window = window.ns_window()?.cast::<NSWindow>();
    // SAFETY: Tauri returns the live NSWindow of this window.
    unsafe { Retained::retain(ns_window) }.ok_or(tauri::Error::WindowNotFound)
}

/// Hides Signage when it has focus and brings it to the front otherwise.
///
/// Called by the global shortcut and by **Toggle Signage** in both native menus.
/// It also closes Settings. Hiding ends Mental Reset Mode.
pub fn toggle_main(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    // Read this first, because closing Settings can move the focus.
    let is_focused = main.is_focused().unwrap_or(false);
    close_settings(app);
    if !is_focused {
        bring_to_front(&main);
    } else if !mental_reset::finish(app) {
        log_if_failed("hide Signage", main.hide());
    }
}

/// Brings Signage back when the user clicks the Dock icon or opens it again.
///
/// Called by `main.rs`. Settings may still be open then, so this looks at the
/// main window and not at the app.
pub fn on_reopen(app: &AppHandle) {
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        if !main.is_visible().unwrap_or(false) {
            bring_to_front(&main);
        }
    }
}

/// Shows a hidden, minimized or covered window and gives it focus.
pub fn bring_to_front(window: &WebviewWindow) {
    let shown = window.clone();
    behind_dock_icon(window.app_handle(), move |_| show_and_focus(&shown));
}

/// Brings the Dock icon back and then runs `show` on the main thread.
///
/// Called by [`bring_to_front`], and when Mental Reset Mode starts. That start
/// can end while it waits here, so it decides in `show` if a window still shows.
///
/// * `show` - Calls [`show_and_focus`].
pub fn behind_dock_icon(app: &AppHandle, show: impl FnOnce(&AppHandle) + Send + 'static) {
    let change = dock_icon(app, DockIcon::reveal);
    apply_dock_icon(app, change);

    // Tauri queues the Dock icon change, so the window has to queue behind it.
    on_main_thread_after(app, Duration::ZERO, show);
    // macOS can refuse the focus, for example at login. Then no window loses it
    // later, and nothing else would hide the Dock icon again.
    on_main_thread_after(app, FOCUS_TIMEOUT, sync_dock_icon);
}

/// Shows a window at once. Only for the task that [`behind_dock_icon`] runs.
pub fn show_and_focus(window: &WebviewWindow) {
    // The user may have hidden the whole app with Cmd+H.
    log_if_failed("show Signage", window.app_handle().show());
    // Showing a minimized window does not restore it.
    if window.is_minimized().unwrap_or(false) {
        log_if_failed("restore a window", window.unminimize());
    }
    log_if_failed("show a window", window.show());
    log_if_failed("focus a window", window.set_focus());
}

/// Runs `task` on the main thread after `delay`, behind the waiting events.
pub fn on_main_thread_after(
    app: &AppHandle,
    delay: Duration,
    task: impl FnOnce(&AppHandle) + Send + 'static,
) {
    let app = app.clone();
    // From the main thread itself, `run_on_main_thread` would run it at once.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        let handle = app.clone();
        log_if_failed(
            "reach the main thread",
            app.run_on_main_thread(move || task(&handle)),
        );
    });
}

/// Handles window events. `main.rs` passes every window event here.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let app = window.app_handle();
    match event {
        // Closing would destroy the window, and the shortcut could not bring it back.
        WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW => {
            api.prevent_close();
            if !mental_reset::finish(app) {
                log_if_failed("hide Signage", window.hide());
            }
        }
        WindowEvent::Focused(true) => sync_dock_icon(app),
        // The other Signage window may get focus next, so look after that.
        WindowEvent::Focused(false) => {
            on_main_thread_after(app, Duration::ZERO, sync_dock_icon);
        }
        WindowEvent::Destroyed => {
            menu::forget_zoom(app, window.label());
            on_main_thread_after(app, Duration::ZERO, sync_dock_icon);
        }
        _ => {}
    }
}

/// Applies the **Hide App Icon** setting. Called by the `set_hide_app_icon` command.
pub fn set_hide_app_icon(app: &AppHandle, hide: bool) {
    let focused = any_window_focused(app);
    let change = dock_icon(app, |icon| icon.set_hide_app_icon(hide, focused));
    apply_dock_icon(app, change);
}

fn sync_dock_icon(app: &AppHandle) {
    let focused = any_window_focused(app);
    let change = dock_icon(app, |icon| icon.sync(focused));
    apply_dock_icon(app, change);
}

fn dock_icon<R>(app: &AppHandle, use_icon: impl FnOnce(&mut DockIcon) -> R) -> R {
    use_icon(&mut app.state::<Mutex<DockIcon>>().lock().unwrap())
}

fn apply_dock_icon(app: &AppHandle, change: Option<Visibility>) {
    let policy = match change {
        Some(Visibility::Hidden) => ActivationPolicy::Accessory,
        Some(Visibility::Visible) => ActivationPolicy::Regular,
        None => return,
    };
    log_if_failed("change the Dock icon", app.set_activation_policy(policy));
}

fn any_window_focused(app: &AppHandle) -> bool {
    app.webview_windows()
        .values()
        .any(|window| window.is_focused().unwrap_or(false))
}

/// Logs a failed window call. None of them may stop the app.
pub fn log_if_failed(what: &str, result: tauri::Result<()>) {
    if let Err(error) = result {
        log::error!("Failed to {what}: {error}");
    }
}

/// protects=when the Dock icon shows; fails_when=the app menu goes away in a
/// focused window or the icon stays in the background;
/// no_claim=AppKit focus and activation, which the VM run covers.
#[cfg(test)]
mod tests {
    use super::{Visibility::*, *};

    #[test]
    fn focusing_signage_restores_its_app_menu_with_hide_app_icon_on() {
        // Arrange
        let mut dock = DockIcon::new(true);
        assert_eq!(dock.sync(false), Some(Hidden));

        // Act
        let change = dock.sync(true);

        // Assert
        assert_eq!(change, Some(Visible));
    }

    #[test]
    fn the_dock_icon_is_back_before_signage_comes_to_the_front() {
        // Arrange
        let mut dock = DockIcon::new(true);
        dock.sync(false);

        // Act
        let change = dock.reveal();

        // Assert
        assert_eq!(change, Some(Visible));
        assert_eq!(dock.sync(true), None);
    }

    #[test]
    fn the_dock_icon_goes_away_when_signage_never_gets_focus() {
        // Arrange: a launch at login shows the window without focus.
        let mut dock = DockIcon::new(true);
        dock.reveal();

        // Act
        let change = dock.sync(false);

        // Assert
        assert_eq!(change, Some(Hidden));
    }

    #[test]
    fn turning_on_hide_app_icon_keeps_the_settings_menu() {
        let mut dock = DockIcon::new(false);

        assert_eq!(dock.set_hide_app_icon(true, true), None);
    }

    #[test]
    fn switching_from_signage_to_settings_does_not_hide_the_app_menu() {
        // Arrange
        let mut dock = DockIcon::new(true);
        dock.sync(true);

        // Act: this check runs after Settings got focus.
        let change = dock.sync(true);

        // Assert
        assert_eq!(change, None);
    }

    #[test]
    fn leaving_signage_hides_the_dock_icon_again() {
        // Arrange
        let mut dock = DockIcon::new(true);
        dock.sync(false);
        dock.sync(true);

        // Act
        let change = dock.sync(false);

        // Assert
        assert_eq!(change, Some(Hidden));
    }

    #[test]
    fn turning_off_hide_app_icon_keeps_the_dock_icon_in_the_background() {
        // Arrange
        let mut dock = DockIcon::new(true);
        dock.sync(false);

        // Act
        let change = dock.set_hide_app_icon(false, false);

        // Assert
        assert_eq!(change, Some(Visible));
        assert_eq!(dock.sync(false), None);
    }

    #[test]
    fn turning_off_hide_app_icon_in_settings_keeps_the_dock_icon() {
        // Arrange
        let mut dock = DockIcon::new(true);

        // Act
        let change = dock.set_hide_app_icon(false, true);

        // Assert
        assert_eq!(change, None);
        assert_eq!(dock.sync(false), None);
    }
}
