//! The characters printed on the keys of the user's keyboard.

use std::{ffi::c_void, ptr::NonNull};

use objc2::MainThreadMarker;
use objc2_core_foundation::{CFData, CFRetained, CFString, CFType};
use tauri_plugin_global_shortcut::{Code, Shortcut};

/// What a US keyboard prints on each key, by macOS key code from 0x00 to 0x32.
const US_KEYS: &str = "asdfhgzxcv§bqweryt123465=97-80]ou[ip\rlj'k;\\,/nm.\t `";

/// `kUCKeyActionDisplay`: asks for the character without a key press.
const DISPLAY: u16 = 3;
/// `kUCKeyTranslateNoDeadKeysMask`: a key such as "^" gives its character at once.
const NO_DEAD_KEYS: u32 = 1;
/// `cmdKey` and `shiftKey`, in the form `UCKeyTranslate` takes them.
const COMMAND: u32 = 1;
const SHIFT: u32 = 2;

// From TextInputSources.h, Events.h and UnicodeUtilities.h.
#[link(name = "Carbon", kind = "framework")]
extern "C-unwind" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;

    fn TISCopyCurrentKeyboardLayoutInputSource() -> Option<NonNull<CFType>>;
    fn TISGetInputSourceProperty(source: &CFType, key: &CFString) -> Option<NonNull<CFData>>;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        key_code: u16,
        action: u16,
        modifiers: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: &mut u32,
        capacity: usize,
        length: &mut usize,
        text: *mut u16,
    ) -> i32;
}

/// A keyboard layout of macOS, such as German.
pub struct KeyboardLayout {
    /// A `UCKeyboardLayout`.
    data: CFRetained<CFData>,
    /// The hardware. A JIS keyboard has some signs on other keys than an ANSI one.
    keyboard_type: u32,
}

impl KeyboardLayout {
    /// Reads the layout the user types with now.
    ///
    /// Called for each shortcut that Settings shows and when the menus are built.
    /// A Japanese input method gives the Latin layout it uses. Returns `None`
    /// outside the main thread, where macOS does not allow this.
    pub fn current() -> Option<Self> {
        let layout = MainThreadMarker::new().and_then(|_| {
            // SAFETY: This is the main thread, and "Copy" in the name means that
            // the caller owns the result.
            unsafe {
                let source = CFRetained::from_raw(TISCopyCurrentKeyboardLayoutInputSource()?);
                Self::read(&source, LMGetKbdType().into())
            }
        });
        if layout.is_none() {
            log::warn!("Failed to read the keyboard layout");
        }
        layout
    }

    /// # Safety
    ///
    /// `source` must be a `TISInputSource`, and no other thread may use Text Input
    /// Sources at the same time.
    unsafe fn read(source: &CFType, keyboard_type: u32) -> Option<Self> {
        // SAFETY: This property is a `CFData`, which `source` owns.
        let data = unsafe {
            CFRetained::retain(TISGetInputSourceProperty(
                source,
                kTISPropertyUnicodeKeyLayoutData,
            )?)
        };
        Some(Self {
            data,
            keyboard_type,
        })
    }

    /// Returns the character printed on a key, letters in lower case.
    ///
    /// Called by `shortcuts.rs`. Returns `None` for keys such as F6 and Space.
    ///
    /// * `with_command` - Russian and some other layouts give Latin letters while
    ///   Command is down. Those are the ones macOS shows in menus.
    pub fn printed(&self, key: Code, with_command: bool) -> Option<char> {
        let is_key = |us_key: char| {
            let shortcut = us_key.to_string().parse::<Shortcut>();
            shortcut.is_ok_and(|shortcut| shortcut.key == key)
        };
        let key_code = u16::try_from(US_KEYS.chars().position(is_key)?).ok()?;
        let command = if with_command { COMMAND } else { 0 };
        // French and Czech keyboards have the digits on the Shift level.
        self.translate(key_code, command | SHIFT)
            .filter(char::is_ascii_digit)
            .or_else(|| self.translate(key_code, command))
    }

    /// Returns `None` when the key gives no character or more than one.
    fn translate(&self, key_code: u16, modifiers: u32) -> Option<char> {
        let mut text = [0; 4];
        let mut length = 0;
        // SAFETY: `data` holds a `UCKeyboardLayout`, and `text` has the given size.
        let status = unsafe {
            UCKeyTranslate(
                self.data.byte_ptr().cast(),
                key_code,
                DISPLAY,
                modifiers,
                self.keyboard_type,
                NO_DEAD_KEYS,
                &mut 0,
                text.len(),
                &mut length,
                text.as_mut_ptr(),
            )
        };
        let mut characters = char::decode_utf16(text.into_iter().take(length));
        match (status, characters.next(), characters.next()) {
            (0, Some(Ok(character)), None) => Some(character),
            _ => None,
        }
    }
}

/// Keyboard types of an American and a Japanese keyboard, for [`KeyboardLayout::named`].
#[cfg(test)]
pub const ANSI: u32 = 40;
#[cfg(test)]
pub const JIS: u32 = 42;

#[cfg(test)]
impl KeyboardLayout {
    /// Reads a layout by the last part of its ID, such as `German`.
    ///
    /// Never selects it, so the keyboard of this Mac stays as it is. Used by the
    /// tests here and in `shortcuts.rs`.
    pub fn named(name: &str, keyboard_type: u32) -> Self {
        use objc2_core_foundation::{CFArray, CFDictionary};
        use std::sync::Mutex;

        #[link(name = "Carbon", kind = "framework")]
        extern "C-unwind" {
            static kTISPropertyInputSourceID: &'static CFString;
            fn TISCreateInputSourceList(
                properties: &CFDictionary,
                include_all: u8,
            ) -> Option<NonNull<CFArray<CFType>>>;
        }

        // Tests run on many threads, and only one may use Text Input Sources.
        static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
        let _guard = ONE_AT_A_TIME.lock();

        let id = CFString::from_str(&format!("com.apple.keylayout.{name}"));
        // SAFETY: The guard keeps other threads out, and "Create" in the name means
        // that the caller owns the list.
        unsafe {
            let properties = CFDictionary::from_slices(&[kTISPropertyInputSourceID], &[&*id]);
            let layouts = TISCreateInputSourceList(properties.as_opaque(), 1).unwrap();
            let layout = CFRetained::from_raw(layouts).get(0).unwrap();
            Self::read(&layout, keyboard_type).unwrap()
        }
    }
}

/// protects=which key a character belongs to; fails_when=the key table and macOS
/// disagree about a key; no_claim=which layout macOS reports as the current one (VM run).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_of_a_us_keyboard_prints_its_own_character() {
        let us = KeyboardLayout::named("US", ANSI);

        for character in "abcdefghijklmnopqrstuvwxyz0123456789`-=[]\\;',./".chars() {
            let key = character.to_string().parse::<Shortcut>().unwrap().key;
            assert_eq!(us.printed(key, true), Some(character));
        }
    }

    #[test]
    fn a_key_without_a_character_prints_nothing() {
        let us = KeyboardLayout::named("US", ANSI);

        for key in [Code::F6, Code::Space, Code::Enter, Code::Tab, Code::ArrowUp] {
            assert_eq!(us.printed(key, true), None, "{key}");
        }
    }
}
