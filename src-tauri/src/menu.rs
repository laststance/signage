//! The app menu, the menu bar menu and what their items do.

use std::{collections::HashMap, sync::Mutex};

use serde::{Deserialize, Serialize};
use tauri::{
    menu::{
        CheckMenuItem, Menu, MenuBuilder, MenuItem, PredefinedMenuItem, Submenu, SubmenuBuilder,
    },
    AppHandle, Manager, WebviewWindow, Wry,
};
use tauri_plugin_opener::OpenerExt;

use crate::{
    keyboard_layout::KeyboardLayout, mental_reset, shortcuts, tray, updater, visual_mode,
    visual_mode::VisualMode, windows,
};

/// Everything a menu item can do.
///
/// Native menus use the serde name as the item ID. The HTML titlebar menu sends
/// the same names through the `run_action` command (`TitlebarAction` in
/// `app/lib/desktop.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    ToggleSignage,
    OpenSettings,
    DefaultMode,
    BlackMirrorMode,
    MentalResetMode,
    Reload,
    ForceReload,
    ToggleDevTools,
    ActualSize,
    ZoomIn,
    ZoomOut,
    ToggleFullscreen,
    Minimize,
    ToggleMaximize,
    Close,
    CheckForUpdates,
    OpenWebsite,
    Quit,
}

impl Action {
    /// Finds the action of a clicked item. Predefined macOS items give `None`.
    fn from_id(id: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::from(id)).ok()
    }

    fn id(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(id)) => id,
            _ => unreachable!("an action is one word"),
        }
    }

    fn for_mode(mode: VisualMode) -> Self {
        match mode {
            VisualMode::Default => Self::DefaultMode,
            VisualMode::BlackMirror => Self::BlackMirrorMode,
            VisualMode::MentalReset => Self::MentalResetMode,
        }
    }
}

type ModeItem = (VisualMode, CheckMenuItem<Wry>);

/// The visual mode items of both menus, which must always look the same.
#[derive(Default)]
pub struct ModeItems(Mutex<Vec<ModeItem>>);

/// Zoom level per window. One level is 20 %, like in Signage 1.x.
#[derive(Default)]
pub struct ZoomLevels(Mutex<HashMap<String, f64>>);

/// Builds both menus and sets the app menu.
///
/// `main.rs` calls this at launch and [`rebuild`] after a shortcut change.
///
/// Returns the menu for the menu bar icon.
pub fn create(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let app_modes = mode_items(app)?;
    let tray_modes = mode_items(app)?;

    app.set_menu(app_menu(app, &app_modes)?)?;
    let mut tray_menu = MenuBuilder::new(app)
        .item(&toggle_item(app)?)
        .item(&settings_item(app)?)
        .item(&check_for_updates_item(app)?)
        .separator();
    for (_, item) in &tray_modes {
        tray_menu = tray_menu.item(item);
    }
    let tray_menu = tray_menu
        .separator()
        .item(&item(app, Action::Quit, "Quit Signage", Some("Command+Q"))?)
        .build()?;

    *app.state::<ModeItems>().0.lock().unwrap() = app_modes.into_iter().chain(tray_modes).collect();
    Ok(tray_menu)
}

/// Shows a new global shortcut next to **Toggle Signage** in both menus.
///
/// Called by `shortcuts::change`. Builds new menus, because macOS cannot clear
/// the key of an existing item.
pub fn rebuild(app: &AppHandle) {
    let result = create(app).and_then(|tray_menu| tray::set_menu(app, tray_menu));
    if let Err(error) = result {
        log::error!("Failed to update the menus: {error}");
    }
}

fn app_menu(app: &AppHandle, modes: &[ModeItem]) -> tauri::Result<Menu<Wry>> {
    let mut signage = SubmenuBuilder::new(app, "Signage")
        .about(Some(tauri::menu::AboutMetadata {
            name: Some("Signage".into()),
            version: Some(app.package_info().version.to_string()),
            icon: app.default_window_icon().cloned(),
            credits: Some("Created by Ryota Murakami\nLaststance · laststance.io".into()),
            ..Default::default()
        }))
        .separator()
        .item(&toggle_item(app)?)
        .separator()
        .item(&settings_item(app)?)
        .separator();
    for (_, item) in modes {
        signage = signage.item(item);
    }
    let signage = signage
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let file = SubmenuBuilder::new(app, "File").close_window().build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .close_window()
        .separator()
        .item(&PredefinedMenuItem::bring_all_to_front(app, None)?)
        .build()?;
    let help = SubmenuBuilder::new(app, "Help")
        .item(&check_for_updates_item(app)?)
        .separator()
        .item(&item(app, Action::OpenWebsite, "Laststance.io", None)?)
        .build()?;

    window.set_as_windows_menu_for_nsapp()?;
    help.set_as_help_menu_for_nsapp()?;
    Menu::with_items(
        app,
        &[&signage, &file, &edit, &view_menu(app)?, &window, &help],
    )
}

fn view_menu(app: &AppHandle) -> tauri::Result<Submenu<Wry>> {
    // Signage 1.x blocked Cmd+R, Cmd+Plus and Cmd+Minus outside development, so
    // these items carry a key in development builds only. Cmd+0 always worked.
    let key = |accelerator: &'static str| cfg!(debug_assertions).then_some(accelerator);
    let mut view = SubmenuBuilder::new(app, "View")
        .item(&item(app, Action::Reload, "Reload", key("Command+R"))?)
        .item(&item(
            app,
            Action::ForceReload,
            "Force Reload",
            key("Command+Shift+R"),
        )?);
    // Release builds have no Web Inspector.
    if cfg!(debug_assertions) {
        view = view.item(&item(
            app,
            Action::ToggleDevTools,
            "Toggle Developer Tools",
            Some("Alt+Command+I"),
        )?);
    }
    view.separator()
        .item(&item(
            app,
            Action::ActualSize,
            "Actual Size",
            Some("Command+0"),
        )?)
        .item(&item(app, Action::ZoomIn, "Zoom In", key("Command+="))?)
        .item(&item(app, Action::ZoomOut, "Zoom Out", key("Command+-"))?)
        .separator()
        .fullscreen()
        .build()
}

fn item(
    app: &AppHandle,
    action: Action,
    label: &str,
    accelerator: Option<&str>,
) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, action.id(), label, true, accelerator)
}

fn settings_item(app: &AppHandle) -> tauri::Result<MenuItem<Wry>> {
    item(app, Action::OpenSettings, "Settings…", Some("Command+,"))
}

fn check_for_updates_item(app: &AppHandle) -> tauri::Result<MenuItem<Wry>> {
    item(app, Action::CheckForUpdates, "Check for Updates…", None)
}

fn toggle_item(app: &AppHandle) -> tauri::Result<MenuItem<Wry>> {
    let layout = KeyboardLayout::current();
    let accelerator = shortcuts::menu_accelerator(&shortcuts::saved_shortcut(app), layout.as_ref());
    item(
        app,
        Action::ToggleSignage,
        "Toggle Signage",
        accelerator.as_deref(),
    )
}

fn mode_items(app: &AppHandle) -> tauri::Result<Vec<ModeItem>> {
    let current = visual_mode::current(app);
    VisualMode::ALL
        .into_iter()
        .map(|mode| {
            let id = Action::for_mode(mode).id();
            let is_current = mode == current;
            CheckMenuItem::with_id(app, id, mode.label(), true, is_current, None::<&str>)
                .map(|item| (mode, item))
        })
        .collect()
}

/// Puts the check mark on `mode` in both menus. Called by `visual_mode::set`.
///
/// macOS flips the clicked item by itself, so every item is set each time.
pub fn check_visual_mode(app: &AppHandle, mode: VisualMode) {
    for (item_mode, item) in app.state::<ModeItems>().0.lock().unwrap().iter() {
        if let Err(error) = item.set_checked(*item_mode == mode) {
            log::error!("Failed to check {}: {error}", item_mode.label());
        }
    }
}

/// Runs a clicked native menu item. `main.rs` passes every menu event here.
pub fn on_menu_event(app: &AppHandle, id: &str) {
    if let Some(action) = Action::from_id(id) {
        run(app, action, focused_window(app));
    }
}

fn focused_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|window| window.is_focused().unwrap_or(false))
        .or_else(|| app.get_webview_window(windows::MAIN_WINDOW))
}

/// Runs one [`Action`] from a native menu or the HTML titlebar menu.
///
/// Called by [`on_menu_event`] and by the `run_action` command.
///
/// * `window` - The window that Reload, zoom and similar actions change.
pub fn run(app: &AppHandle, action: Action, window: Option<WebviewWindow>) {
    let on_window = |change: &dyn Fn(&WebviewWindow) -> tauri::Result<()>| {
        if let Some(Err(error)) = window.as_ref().map(change) {
            log::error!("{action:?} failed: {error}");
        }
    };

    match action {
        Action::ToggleSignage => windows::toggle_main(app),
        // Mental Reset Mode covers the screen, so it ends before another window
        // or mode shows.
        Action::OpenSettings => {
            mental_reset::stop(app);
            windows::open_settings(app, windows::SettingsTarget::Default);
        }
        Action::DefaultMode => {
            mental_reset::stop(app);
            visual_mode::set(app, VisualMode::Default);
        }
        Action::BlackMirrorMode => {
            mental_reset::stop(app);
            visual_mode::set(app, VisualMode::BlackMirror);
        }
        Action::MentalResetMode => mental_reset::start(app),
        Action::CheckForUpdates => {
            mental_reset::stop(app);
            windows::open_settings(app, windows::SettingsTarget::Updates);
            updater::check_in_background(app);
        }
        Action::OpenWebsite => {
            if let Err(error) = app.opener().open_url("https://laststance.io", None::<&str>) {
                log::error!("Failed to open the website: {error}");
            }
        }
        Action::Quit => app.exit(0),
        // The pages come from the app itself, so there is no cache to skip.
        Action::Reload | Action::ForceReload => on_window(&WebviewWindow::reload),
        Action::ToggleDevTools => on_window(&toggle_dev_tools),
        Action::ActualSize => on_window(&|window| zoom(window, |_| 0.0)),
        Action::ZoomIn => on_window(&|window| zoom(window, |level| level + 0.5)),
        Action::ZoomOut => on_window(&|window| zoom(window, |level| level - 0.5)),
        Action::ToggleFullscreen => {
            on_window(&|window| window.set_fullscreen(!window.is_fullscreen()?));
        }
        Action::Minimize => on_window(&WebviewWindow::minimize),
        Action::ToggleMaximize => on_window(&|window| {
            if window.is_maximized()? {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }),
        Action::Close => on_window(&WebviewWindow::close),
    }
}

/// Opens or closes the Web Inspector. Release builds have none.
#[cfg_attr(
    not(debug_assertions),
    allow(unused_variables, clippy::unnecessary_wraps)
)]
fn toggle_dev_tools(window: &WebviewWindow) -> tauri::Result<()> {
    #[cfg(debug_assertions)]
    if window.is_devtools_open() {
        window.close_devtools();
    } else {
        window.open_devtools();
    }
    Ok(())
}

fn zoom(window: &WebviewWindow, change: impl FnOnce(f64) -> f64) -> tauri::Result<()> {
    let levels = window.state::<ZoomLevels>();
    let mut levels = levels.0.lock().unwrap();
    let level = levels.entry(window.label().to_owned()).or_default();
    // Chromium stopped at 25 % and 500 %, which are about these two levels.
    *level = change(*level).clamp(-7.5, 8.5);
    window.set_zoom(factor(*level))
}

/// Returns how many points one page pixel of `window` has.
///
/// Called by `window_frames.rs`, because macOS counts in points.
pub fn zoom_factor(window: &WebviewWindow) -> f64 {
    let levels = window.state::<ZoomLevels>();
    let levels = levels.0.lock().unwrap();
    factor(levels.get(window.label()).copied().unwrap_or_default())
}

fn factor(level: f64) -> f64 {
    1.2_f64.powf(level)
}

/// Forgets the zoom of a closed window, since the next one starts at 100 %.
///
/// Called by `windows::on_window_event`.
pub fn forget_zoom(app: &AppHandle, label: &str) {
    app.state::<ZoomLevels>().0.lock().unwrap().remove(label);
}

/// protects=which action a menu item runs; fails_when=a click does nothing or
/// something else; no_claim=how macOS draws and clicks menus (VM run).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clicked_item_runs_the_action_it_was_built_with() {
        for (action, id) in [
            (Action::ToggleSignage, "toggle-signage"),
            (Action::OpenSettings, "open-settings"),
            (Action::BlackMirrorMode, "black-mirror-mode"),
            (Action::MentalResetMode, "mental-reset-mode"),
            (Action::ForceReload, "force-reload"),
            (Action::ToggleDevTools, "toggle-dev-tools"),
            (Action::CheckForUpdates, "check-for-updates"),
        ] {
            assert_eq!(action.id(), id);
            assert_eq!(Action::from_id(id), Some(action), "{id}");
        }
    }

    #[test]
    fn macos_items_are_left_to_macos() {
        assert_eq!(Action::from_id("42"), None);
    }

    #[test]
    fn each_visual_mode_item_sets_its_own_mode() {
        assert_eq!(
            VisualMode::ALL.map(Action::for_mode),
            [
                Action::DefaultMode,
                Action::BlackMirrorMode,
                Action::MentalResetMode
            ]
        );
    }
}
