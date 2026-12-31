//! The global shortcut that shows and hides Signage from any app.

use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::{keyboard_layout::KeyboardLayout, menu, settings::with_store, windows};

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
        match modifier_name(token) {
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

/// Finds the modifier that a part of an accelerator names. Keys give `None`.
fn modifier_name(token: &str) -> Option<&'static str> {
    match token.to_ascii_uppercase().as_str() {
        "COMMANDORCONTROL" | "CMDORCTRL" | "COMMAND" | "CMD" | "SUPER" | "META" => Some("Command"),
        "CONTROL" | "CTRL" => Some("Control"),
        "ALT" | "OPTION" | "ALTGR" => Some("Alt"),
        "SHIFT" => Some("Shift"),
        _ => None,
    }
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

/// Returns the character printed on the main key of a shortcut.
///
/// A saved letter names a key by its place on a US keyboard, so `Y` is the key
/// with "Z" on a German one.
fn printed(shortcut: Shortcut, layout: Option<&KeyboardLayout>) -> Option<char> {
    layout?.printed(shortcut.key, shortcut.mods.contains(Modifiers::SUPER))
}

/// Returns a shortcut the way Settings shows it, such as `⌘ ⇧ Z`.
///
/// Called by the `describe_shortcut` command. Returns `None` for a shortcut that
/// Signage cannot use.
pub fn display(accelerator: &str, layout: Option<&KeyboardLayout>) -> Option<String> {
    let key = printed(parse_allowed(accelerator)?, layout)
        .map(|character| capital(character).to_string());
    let signs = accelerator
        .split('+')
        .map(str::trim)
        .map(|token| match modifier_name(token) {
            Some("Command") => "⌘",
            Some("Control") => "⌃",
            Some("Alt") => "⌥",
            Some(_) => "⇧",
            // F6, Space and similar keys print no character, so their name stays.
            None => key.as_deref().unwrap_or(token),
        });
    Some(signs.collect::<Vec<_>>().join(" "))
}

/// Returns the capital letter, or `character` itself when that is not one letter.
/// "ß" would become "SS".
fn capital(character: char) -> char {
    let mut capitals = character.to_uppercase();
    match (capitals.next(), capitals.next()) {
        (Some(capital), None) => capital,
        _ => character,
    }
}

/// Returns the spelling for a menu item, or `None` when menus cannot show the key.
///
/// Called by `menu.rs` for **Toggle Signage**.
///
/// macOS finds the item by the character of the pressed key, not by its place, so
/// the item gets the printed character.
pub fn menu_accelerator(accelerator: &str, layout: Option<&KeyboardLayout>) -> Option<String> {
    let shortcut = parse(accelerator)?;
    // macOS menus have no sign for these keys. Building a menu with one fails, and
    // a menu that fails would stop the launch.
    let has_menu_sign = !matches!(
        shortcut.key,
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
    let by_place = normalize(accelerator).filter(|_| has_menu_sign)?;
    let Some(printed) = printed(shortcut, layout) else {
        return Some(by_place);
    };

    let modifiers = by_place.rfind('+').map_or("", |plus| &by_place[..=plus]);
    let by_character = format!("{modifiers}{}", printed.to_ascii_uppercase());
    // Tauri can only give a menu item the characters of a US keyboard, so a key
    // such as "ö" leaves the item without one. The ASCII check stops "ı", which
    // Tauri would read as "I".
    (printed.is_ascii() && parse(&by_character).is_some()).then_some(by_character)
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

/// protects=the key a saved shortcut stands for and the letter shown for it;
/// fails_when=a saved shortcut changes, gets lost or stops the launch, or Settings
/// or a menu shows the letter of another key; no_claim=registration in macOS and
/// how it draws menus (VM run).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard_layout::{ANSI, JIS};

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
            assert_eq!(menu_accelerator(accelerator, None), None, "{accelerator}");
        }
    }

    #[test]
    fn menus_show_the_shortcuts_people_use() {
        assert_eq!(
            menu_accelerator("CommandOrControl+Shift+S", None).as_deref(),
            Some("Command+Shift+S")
        );
        assert_eq!(menu_accelerator("F6", None).as_deref(), Some("F6"));
        assert_eq!(
            menu_accelerator("Alt+Return", None).as_deref(),
            Some("Alt+Enter")
        );
    }

    /// Checks what Settings shows for saved shortcuts on one keyboard layout.
    fn assert_shown(layout: &KeyboardLayout, expected: &[(&str, &str)]) {
        for (accelerator, shown) in expected {
            let display = display(accelerator, Some(layout));
            assert_eq!(display.as_deref(), Some(*shown), "{accelerator}");
        }
    }

    /// Checks the key that **Toggle Signage** gets on one keyboard layout.
    fn assert_menu_key(layout: &KeyboardLayout, expected: &[(&str, Option<&str>)]) {
        for (accelerator, menu_key) in expected {
            let menu_accelerator = menu_accelerator(accelerator, Some(layout));
            assert_eq!(menu_accelerator.as_deref(), *menu_key, "{accelerator}");
        }
    }

    #[test]
    fn a_us_keyboard_shows_every_shortcut_as_before() {
        let us = KeyboardLayout::named("US", ANSI);

        assert_shown(
            &us,
            &[
                ("CommandOrControl+Shift+S", "⌘ ⇧ S"),
                ("CommandOrControl+Shift+1", "⌘ ⇧ 1"),
                ("Alt+S", "⌥ S"),
                ("Control+Option+K", "⌃ ⌥ K"),
                ("CommandOrControl+Semicolon", "⌘ ;"),
                ("CommandOrControl+Shift+Space", "⌘ ⇧ Space"),
                ("CommandOrControl+Return", "⌘ Return"),
                ("CommandOrControl+Up", "⌘ Up"),
                ("F6", "F6"),
            ],
        );
        assert_menu_key(
            &us,
            &[
                ("CommandOrControl+Shift+S", Some("Command+Shift+S")),
                ("CommandOrControl+Semicolon", Some("Command+;")),
                ("CommandOrControl+Shift+Space", Some("Command+Shift+Space")),
                ("F6", Some("F6")),
            ],
        );
    }

    #[test]
    fn a_german_keyboard_shows_the_printed_letters() {
        let german = KeyboardLayout::named("German", ANSI);

        assert_shown(
            &german,
            &[
                ("CommandOrControl+Shift+Y", "⌘ ⇧ Z"),
                ("CommandOrControl+Shift+Z", "⌘ ⇧ Y"),
                ("CommandOrControl+Shift+Semicolon", "⌘ ⇧ Ö"),
                ("CommandOrControl+Shift+Minus", "⌘ ⇧ ß"),
                ("CommandOrControl+Shift+BracketRight", "⌘ ⇧ +"),
            ],
        );
        assert_menu_key(
            &german,
            &[
                ("CommandOrControl+Shift+Y", Some("Command+Shift+Z")),
                ("CommandOrControl+Shift+Semicolon", None),
                ("CommandOrControl+Shift+BracketRight", None),
            ],
        );
    }

    #[test]
    fn a_french_keyboard_shows_the_printed_letters_and_digits() {
        let french = KeyboardLayout::named("French", ANSI);

        assert_shown(
            &french,
            &[
                ("CommandOrControl+Shift+Semicolon", "⌘ ⇧ M"),
                ("CommandOrControl+Shift+Q", "⌘ ⇧ A"),
                ("CommandOrControl+Shift+M", "⌘ ⇧ ,"),
                ("CommandOrControl+Shift+1", "⌘ ⇧ 1"),
            ],
        );
        assert_menu_key(
            &french,
            &[
                ("CommandOrControl+Shift+Semicolon", Some("Command+Shift+M")),
                ("CommandOrControl+Shift+1", Some("Command+Shift+1")),
            ],
        );
    }

    #[test]
    fn a_russian_keyboard_shows_the_latin_letter_that_command_gives() {
        let russian = KeyboardLayout::named("Russian", ANSI);

        assert_shown(
            &russian,
            &[("CommandOrControl+Shift+S", "⌘ ⇧ S"), ("Alt+S", "⌥ Ы")],
        );
        assert_menu_key(
            &russian,
            &[
                ("CommandOrControl+Shift+S", Some("Command+Shift+S")),
                ("Alt+S", None),
            ],
        );
    }

    #[test]
    fn a_turkish_dotless_i_does_not_become_the_menu_key_of_the_other_i() {
        let turkish = KeyboardLayout::named("Turkish-QWERTY-PC", ANSI);

        assert_menu_key(
            &turkish,
            &[
                ("CommandOrControl+I", None),
                ("CommandOrControl+Quote", Some("Command+I")),
            ],
        );
    }

    #[test]
    fn a_japanese_keyboard_shows_the_signs_at_their_own_places() {
        let japanese = KeyboardLayout::named("ABC", JIS);

        assert_shown(
            &japanese,
            &[
                ("CommandOrControl+Shift+S", "⌘ ⇧ S"),
                ("CommandOrControl+BracketLeft", "⌘ @"),
            ],
        );
    }

    #[test]
    fn settings_refuses_keys_that_macos_cannot_register() {
        for accelerator in [
            "CommandOrControl+IntlBackslash",
            "CommandOrControl+IntlRo",
            "CommandOrControl+IntlYen",
            "CommandOrControl+NumpadComma",
            "CommandOrControl+Lang2",
            "CommandOrControl+KanaMode",
            "CommandOrControl+Help",
            "CommandOrControl+Unidentified",
        ] {
            assert_eq!(display(accelerator, None), None, "{accelerator}");
        }
    }

    #[test]
    fn an_unreadable_keyboard_layout_shows_the_saved_names() {
        assert_eq!(
            display("CommandOrControl+Shift+Y", None).as_deref(),
            Some("⌘ ⇧ Y")
        );
        assert_eq!(
            menu_accelerator("CommandOrControl+Shift+Y", None).as_deref(),
            Some("Command+Shift+Y")
        );
    }
}
