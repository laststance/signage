//! **Start at Login**, through the same macOS service Signage 1.x used.
//!
//! macOS keeps the login item when an update replaces the app, so nothing here
//! runs at launch. An item the user removes in System Settings stays removed.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

use crate::app_bundle;

/// Whether macOS starts Signage at login.
///
/// The user can change this in System Settings, so the Settings window shows
/// this and not the saved setting. `None` outside the packaged app.
pub fn is_enabled() -> Option<bool> {
    app_bundle::is_running().then(|| status() == SMAppServiceStatus::Enabled)
}

/// Turns **Start at Login** on or off. Called by the `set_start_at_login` command.
///
/// # Errors
///
/// Returns text for the log when macOS refuses, for example because the user
/// turned Signage off in System Settings. That page then opens.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    if !app_bundle::is_running() {
        log::info!("Start at Login needs the packaged app");
        return Ok(());
    }

    // SAFETY: These calls have no preconditions on macOS 13, our minimum version.
    let result = unsafe {
        let service = SMAppService::mainAppService();
        if enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };

    // Both calls also fail when nothing had to change, so the status decides.
    match status() {
        SMAppServiceStatus::Enabled if enabled => Ok(()),
        SMAppServiceStatus::RequiresApproval if enabled => {
            // SAFETY: See above.
            unsafe { SMAppService::openSystemSettingsLoginItems() };
            Err("Signage is turned off in System Settings > Login Items".to_owned())
        }
        SMAppServiceStatus::Enabled => Err(describe(result)),
        _ if enabled => Err(describe(result)),
        _ => Ok(()),
    }
}

fn status() -> SMAppServiceStatus {
    // SAFETY: See `set_enabled`.
    unsafe { SMAppService::mainAppService().status() }
}

fn describe(result: Result<(), objc2::rc::Retained<objc2_foundation::NSError>>) -> String {
    match result {
        Ok(()) => "macOS did not change the login item".to_owned(),
        Err(error) => error.localizedDescription().to_string(),
    }
}
