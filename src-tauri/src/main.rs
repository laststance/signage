//! Signage: a WebGL screensaver for macOS.

mod app_bundle;
mod commands;
mod events;
mod idle;
mod keyboard_layout;
mod login_item;
mod mental_reset;
mod menu;
mod settings;
mod shortcuts;
mod tray;
mod updater;
mod visual_mode;
mod window_frames;
mod windows;

use std::sync::Mutex;

use tauri::{App, Manager, RunEvent};
use tauri_plugin_log::{Target, TargetKind};

use settings::SettingsStore;

fn main() {
    app_bundle::remember();
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir { file_name: None }),
                ])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| shortcuts::on_shortcut(app, event.state()))
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::set_show_in_menu_bar,
            commands::set_hide_app_icon,
            commands::set_start_at_login,
            commands::set_mental_reset_after_idle_minutes,
            commands::describe_shortcut,
            commands::change_shortcut,
            commands::reset_shortcut,
            commands::get_visual_mode,
            commands::get_mental_reset_start,
            commands::begin_mental_reset,
            commands::get_window_frames,
            commands::run_action,
            commands::get_update_status,
            commands::check_for_updates,
            commands::install_update,
        ])
        .on_window_event(windows::on_window_event)
        .on_menu_event(|app, event| menu::on_menu_event(app, event.id().as_ref()))
        .setup(|app| Ok(setup(app)?))
        .build(tauri::generate_context!())
        .expect("Signage could not start")
        .run(|app, event| match event {
            // The user clicked the Dock icon or opened Signage a second time.
            RunEvent::Reopen { .. } => windows::on_reopen(app),
            RunEvent::Exit => updater::install_on_exit(app),
            _ => {}
        });
}

/// Restores the saved settings and opens the main window at launch.
fn setup(app: &App) -> tauri::Result<()> {
    let app = app.handle();
    let settings = SettingsStore::open(
        app.path().app_data_dir()?.join("settings.json"),
        &app.path().data_dir()?.join("signage/settings.json"),
    );
    let saved = settings.get().clone();

    app.manage(Mutex::new(settings));
    app.manage(Mutex::new(visual_mode::VisualMode::default()));
    app.manage(Mutex::new(mental_reset::MentalReset::default()));
    app.manage(Mutex::new(windows::DockIcon::new(saved.hide_app_icon)));
    app.manage(updater::SharedState::default());
    app.manage(shortcuts::ActiveShortcut::default());
    app.manage(menu::ZoomLevels::default());
    app.manage(menu::ModeItems::default());

    // Signage still works without its menus, and only a running app can update
    // itself, so a menu error must not stop the launch.
    let menus = menu::create(app)
        .and_then(|tray_menu| tray::create(app, &tray_menu, saved.show_in_menu_bar));
    if let Err(error) = menus {
        log::error!("Failed to create the menus: {error}");
    }
    shortcuts::register_saved(app);
    windows::create_main(app)?;
    idle::start(app);
    updater::start(app);
    Ok(())
}
