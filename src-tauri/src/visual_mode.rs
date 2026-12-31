//! The visual mode of the main window.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{events, menu};

/// The visual mode of the main window. `app/lib/desktop.ts` has the same names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VisualMode {
    /// The pointer moves the fluid.
    #[default]
    Default,
    /// A black screen.
    BlackMirror,
    /// A 10-minute break that ends by itself. `mental_reset.rs` starts and ends it.
    MentalReset,
}

impl VisualMode {
    pub const ALL: [Self; 3] = [Self::Default, Self::BlackMirror, Self::MentalReset];

    /// Returns the menu item text. Called by `menu.rs`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default Mode",
            Self::BlackMirror => "Black Mirror Mode",
            Self::MentalReset => "Mental Reset Mode",
        }
    }
}

/// Returns the current mode. Called by `get_visual_mode` and when menus are built.
pub fn current(app: &AppHandle) -> VisualMode {
    *app.state::<Mutex<VisualMode>>().lock().unwrap()
}

/// Changes the mode, both menus and the canvas together.
///
/// Called when the user picks a mode in the app menu or the menu bar menu, and
/// when Mental Reset Mode starts and ends.
pub fn set(app: &AppHandle, mode: VisualMode) {
    *app.state::<Mutex<VisualMode>>().lock().unwrap() = mode;
    menu::check_visual_mode(app, mode);
    // The main window gets the event even when it is hidden or has no focus.
    events::send(app, "visual-mode-changed", mode);
}

/// protects=the mode names the canvas knows; fails_when=a mode is renamed on one
/// side; no_claim=the canvas itself (VM run).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_canvas_receives_the_mode_names_it_knows() {
        assert_eq!(
            serde_json::to_string(&VisualMode::ALL).unwrap(),
            r#"["default","blackmirror","mentalreset"]"#
        );
    }
}
