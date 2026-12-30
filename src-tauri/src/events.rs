//! Events from the Rust core to the page of the main window.

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::windows::MAIN_WINDOW;

/// Sends an event that `subscribe` in `app/lib/desktop.ts` receives.
///
/// Called by `visual_mode.rs` and `updater.rs`. A failure is only logged,
/// because the change itself already happened.
pub fn send(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    if let Err(error) = app.emit_to(MAIN_WINDOW, event, payload) {
        log::error!("Failed to send {event}: {error}");
    }
}
