//! The global shortcut that shows and hides Signage from any app.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

use crate::{menu, settings::with_store, windows};

pub const DEFAULT_TOGGLE_SHORTCUT: &str = "CommandOrControl+Shift+S";

/// The shortcut macOS currently delivers to Signage, if any.
#[derive(Default)]
pub struct ActiveShortcut(Mutex<Option<Shortcut>>);

/// Rewrites an accelerator from Signage 1.x into the spelling Tauri parses.
///
/// Signage 1.x accepted Electron names, any case, spaces, and any key order.
/// Returns `None` when there is not exactly one main key.
fn normalize(accelerator: &str) -> Option<String> {
    let mut modifiers: Vec<&str> = Vec::new();
    let mut main_key: Option<String> = None;

    for token in accelerator.split('+').map(str::trim) {
        let modifier = match token.to_ascii_uppercase().as_str() {
            "COMMANDORCONTROL" | "CMDORCTRL" | "COMMAND" | "CMD" | "SUPER" | "META" => {
                Some("Command")
            }
            "CONTROL" | "CTRL" => Some("Control"),
            "ALT" | "OPTION" | "ALTGR" => Some("Alt"),
            "SHIFT" => Some("Shift"),
            _ => None,
        };
        match modifier {
            Some(name) if modifiers.contains(&name) => {}
            Some(name) => modifiers.push(name),
            // An empty token or a second main key makes the shortcut invalid.
            None if token.is_empty() || main_key.is_some() => return None,
            None => main_key = Some(rename_key(token)),
        }
    }

    let main_key = main_key?;
    modifiers.sort_unstable();
    Some(
        modifiers
            .into_iter()
            .chain([main_key.as_str()])
            .collect::<Vec<_>>()
            .join("+"),
    )
}

/// Maps the key names that Electron and Tauri spell differently.
fn rename_key(key: &str) -> String {
    match key.to_ascii_uppercase().as_str() {
        "RETURN" => "Enter".to_owned(),
        "PLUS" => "Equal".to_owned(),
        "NUMDEC" => "NumpadDecimal".to_owned(),
        "NUMADD" => "NumpadAdd".to_owned(),
        "NUMSUB" => "NumpadSubtract".to_owned(),
        "NUMMULT" => "NumpadMultiply".to_owned(),
        "NUMDIV" => "NumpadDivide".to_owned(),
        "MEDIANEXTTRACK" => "MediaTrackNext".to_owned(),
        "MEDIAPREVIOUSTRACK" => "MediaTrackPrevious".to_owned(),
        _ => key.to_owned(),
    }
}

fn parse(accelerator: &str) -> Option<Shortcut> {
    normalize(accelerator)?.parse().ok()
}

/// Returns the spelling for a menu item, or `None` when menus cannot show the key.
///
/// Called by `menu.rs` for **Toggle Signage**.
///
/// macOS menus have no sign for these keys. Building a menu with one fails, and
/// a menu that fails would stop the launch.
pub fn menu_accelerator(accelerator: &str) -> Option<String> {
    let key = parse(accelerator)?.key;
    let has_menu_sign = !matches!(
        key,
        Code::CapsLock
            | Code::NumLock
            | Code::AudioVolumeDown
            | Code::AudioVolumeMute
            | Code::AudioVolumeUp
            | Code::MediaPause
            | Code::MediaPlay
            | Code::MediaPlayPause
            | Code::MediaStop
            | Code::MediaTrackNext
            | Code::MediaTrackPrevious
    );
    has_menu_sign.then(|| normalize(accelerator)).flatten()
}

/// Parses a shortcut that is safe to take over in every app.
///
/// A key without a modifier must be a function key. Otherwise the user could not
/// type that key in any app. Used at launch and for a change in Settings.
fn parse_allowed(accelerator: &str) -> Option<Shortcut> {
    parse(accelerator).filter(|shortcut| {
        // Function keys are the only names of the form F1 to F24.
        let is_function_key = shortcut.key.to_string().starts_with(['F'])
            && shortcut.key.to_string()[1..].parse::<u8>().is_ok();
        !shortcut.mods.is_empty() || is_function_key
    })
}

/// Handles the global shortcut. `main.rs` passes this to the plugin.
pub fn on_shortcut(app: &AppHandle, state: ShortcutState) {
    // The plugin reports press and release. Acting on both would toggle twice.
    if state == ShortcutState::Pressed {
        windows::toggle_main(app);
    }
}

/// Registers the saved shortcut at launch.
///
/// A failure keeps the saved value, so it works again once the key is free.
pub fn register_saved(app: &AppHandle) {
    let saved = saved_shortcut(app);
    let Some(shortcut) = parse_allowed(&saved) else {
        log::warn!("Cannot use the saved shortcut {saved}");
        return;
    };
    match app.global_shortcut().register(shortcut) {
        Ok(()) => *app.state::<ActiveShortcut>().0.lock().unwrap() = Some(shortcut),
        Err(error) => log::warn!("Failed to register {saved}: {error}"),
    }
}

/// Replaces the global shortcut and saves it.
///
/// Called by the `change_shortcut` and `reset_shortcut` commands.
///
/// Returns `false` when the new shortcut is not usable. The old one then stays
/// registered and saved.
pub fn change(app: &AppHandle, accelerator: &str) -> bool {
    let Some(new) = parse_allowed(accelerator) else {
        log::warn!("Invalid shortcut: {accelerator}");
        return false;
    };

    let active = app.state::<ActiveShortcut>();
    let mut active = active.0.lock().unwrap();
    let old = *active;

    // Register first, so a failure never leaves the user without a shortcut.
    if old != Some(new) {
        if let Err(error) = app.global_shortcut().register(new) {
            log::warn!("Failed to register {accelerator}: {error}");
            return false;
        }
    }

    let saved = with_store(app, |store| {
        store.update(|settings| accelerator.clone_into(&mut settings.toggle_shortcut))
    });
    if let Err(error) = saved {
        log::error!("Failed to save the shortcut: {error}");
        // Not saved, so give the new shortcut back.
        if old != Some(new) {
            unregister(app, new);
        }
        return false;
    }

    // The new shortcut works, so drop the old one.
    if let Some(old) = old.filter(|old| *old != new) {
        unregister(app, old);
    }
    *active = Some(new);
    menu::rebuild(app);
    true
}

/// Returns the shortcut from the settings. Called at launch and by `menu.rs`.
pub fn saved_shortcut(app: &AppHandle) -> String {
    with_store(app, |store| store.get().toggle_shortcut.clone())
}

fn unregister(app: &AppHandle, shortcut: Shortcut) {
    if let Err(error) = app.global_shortcut().unregister(shortcut) {
        log::warn!("Failed to unregister {shortcut}: {error}");
    }
}

/// protects=the key a saved shortcut stands for; fails_when=a shortcut from 1.x
/// changes, gets lost or stops the launch; no_claim=registration in macOS (VM run).
#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::Modifiers;

    fn shortcut(modifiers: Modifiers, code: Code) -> Option<Shortcut> {
        Some(Shortcut::new(Some(modifiers), code))
    }

    #[test]
    fn the_default_shortcut_is_command_shift_s() {
        assert_eq!(
            parse("CommandOrControl+Shift+S"),
            shortcut(Modifiers::SUPER | Modifiers::SHIFT, Code::KeyS)
        );
    }

    #[test]
    fn a_function_key_works_without_a_modifier() {
        assert_eq!(parse("F6"), shortcut(Modifiers::empty(), Code::F6));
        assert!(parse_allowed("F6").is_some());
        assert!(parse_allowed("F12").is_some());
    }

    #[test]
    fn every_1x_preset_still_registers() {
        for preset in [
            "CommandOrControl+Shift+S",
            "CommandOrControl+Shift+Space",
            "CommandOrControl+Alt+S",
            "CommandOrControl+Alt+Space",
            "F12",
        ] {
            assert!(parse_allowed(preset).is_some(), "{preset}");
        }
    }

    #[test]
    fn electron_modifier_names_keep_their_meaning() {
        let command_k = shortcut(Modifiers::SUPER, Code::KeyK);
        for accelerator in ["Command+K", "Cmd+K", "Super+K", "Meta+K", "CmdOrCtrl+K"] {
            assert_eq!(parse(accelerator), command_k, "{accelerator}");
        }
        assert_eq!(parse("Ctrl+K"), shortcut(Modifiers::CONTROL, Code::KeyK));
        assert_eq!(parse("Control+K"), shortcut(Modifiers::CONTROL, Code::KeyK));
        assert_eq!(parse("Option+K"), shortcut(Modifiers::ALT, Code::KeyK));
    }

    #[test]
    fn electron_key_names_reach_the_same_key() {
        for (accelerator, code) in [
            ("Command+Return", Code::Enter),
            ("Command+Enter", Code::Enter),
            ("Command+Esc", Code::Escape),
            ("Command+Up", Code::ArrowUp),
            ("Command+numadd", Code::NumpadAdd),
            ("Command+numsub", Code::NumpadSubtract),
            ("Command+numdec", Code::NumpadDecimal),
            ("Command+numlock", Code::NumLock),
            ("Command+VolumeUp", Code::AudioVolumeUp),
            ("Command+MediaNextTrack", Code::MediaTrackNext),
            ("Command+MediaPreviousTrack", Code::MediaTrackPrevious),
            ("Command+PageDown", Code::PageDown),
            ("Command+PageUp", Code::PageUp),
            ("Command+Tab", Code::Tab),
            ("Command+Backspace", Code::Backspace),
            ("Command+Delete", Code::Delete),
            ("Command+Insert", Code::Insert),
            ("Command+Down", Code::ArrowDown),
            ("Command+Left", Code::ArrowLeft),
            ("Command+Right", Code::ArrowRight),
            ("Command+Home", Code::Home),
            ("Command+End", Code::End),
            ("Command+Escape", Code::Escape),
            ("Command+PrintScreen", Code::PrintScreen),
        ] {
            assert_eq!(
                parse(accelerator),
                shortcut(Modifiers::SUPER, code),
                "{accelerator}"
            );
        }
    }

    #[test]
    fn order_case_and_spaces_do_not_matter() {
        let expected = shortcut(Modifiers::SUPER | Modifiers::SHIFT, Code::KeyS);
        assert_eq!(parse("S+Shift+CommandOrControl"), expected);
        assert_eq!(parse("commandorcontrol + shift + s"), expected);
        assert_eq!(parse("Shift+Command+Command+S"), expected);
    }

    #[test]
    fn a_shortcut_without_one_main_key_is_rejected() {
        for accelerator in ["", " ", "Shift", "Command+", "Command+A+B", "Command+ß"] {
            assert_eq!(parse(accelerator), None, "{accelerator:?}");
        }
    }

    #[test]
    fn a_plain_letter_cannot_take_over_typing() {
        assert_eq!(parse_allowed("S"), None);
        assert_eq!(parse_allowed("Space"), None);
        assert_eq!(parse_allowed("F25"), None);
    }

    #[test]
    fn menus_leave_out_keys_that_would_stop_the_launch() {
        for accelerator in [
            "Command+VolumeUp",
            "Command+VolumeDown",
            "Command+VolumeMute",
            "Command+MediaPlayPause",
            "Command+MediaStop",
            "Command+MediaNextTrack",
            "Command+MediaPreviousTrack",
            "Command+numlock",
            "Command+CapsLock",
        ] {
            assert!(parse_allowed(accelerator).is_some(), "{accelerator}");
            assert_eq!(menu_accelerator(accelerator), None, "{accelerator}");
        }
    }

    #[test]
    fn menus_show_the_shortcuts_people_use() {
        assert_eq!(
            menu_accelerator("CommandOrControl+Shift+S").as_deref(),
            Some("Command+Shift+S")
        );
        assert_eq!(menu_accelerator("F6").as_deref(), Some("F6"));
        assert_eq!(menu_accelerator("Alt+Return").as_deref(), Some("Alt+Enter"));
    }
}
