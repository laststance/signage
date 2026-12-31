//! Mental Reset Mode: a 10-minute break on an almost black screen.
//!
//! The page only draws. The start, the clock, Esc and the end are here, so they
//! work even if the page fails.

use std::{
    cell::RefCell,
    error::Error,
    ptr,
    ptr::NonNull,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use block2::RcBlock;
use objc2::{
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSCursor, NSEvent, NSEventMask, NSEventModifierFlags, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
use tauri::{AppHandle, Manager, Webview, WebviewWindow};

use crate::{
    menu, visual_mode,
    visual_mode::VisualMode,
    windows::{self, log_if_failed, on_main_thread_after, MAIN_WINDOW},
};

/// When the window starts to fade out, counted from the start of the mode.
const FADE_START: Duration = Duration::from_millis(608_500);

/// When the mode ends. The page draws the same timeline.
const END: Duration = Duration::from_millis(610_500);

/// How often the clock looks at the time before the fade.
const CLOCK_INTERVAL: Duration = Duration::from_secs(1);

/// How often the opacity changes during the fade, 60 times a second.
const FADE_INTERVAL: Duration = Duration::from_micros(16_667);

/// How long macOS may take to leave native full screen.
const FULL_SCREEN_TIMEOUT: Duration = Duration::from_secs(3);

/// How often the start looks whether native full screen is over.
const FULL_SCREEN_INTERVAL: Duration = Duration::from_millis(50);

/// The key code of Esc on every keyboard layout.
const ESC_KEY_CODE: u16 = 53;

/// The number of one start.
///
/// A step that had to wait compares it, so it never touches a later start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Run(u32);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Off,
    /// The window gets ready to cover the screen.
    Starting,
    /// The start screen covers the screen and waits for a press on the circle.
    Ready,
    /// The page draws the timeline since `started`.
    Running { started: SystemTime },
}

/// Whether Mental Reset Mode is off, starting, ready or running. Has no AppKit calls.
#[derive(Debug, Default)]
pub struct MentalReset {
    phase: Phase,
    /// The current start, or the last one while the mode is off.
    run: Run,
}

impl MentalReset {
    /// Leaves off and returns the number of this start.
    ///
    /// Returns `None` when the mode is already on.
    fn start(&mut self) -> Option<Run> {
        if self.phase != Phase::Off {
            return None;
        }
        self.phase = Phase::Starting;
        self.run = Run(self.run.0.wrapping_add(1));
        Some(self.run)
    }

    /// Returns whether `run` is not over yet. Every step that waited asks.
    fn is_current(&self, run: Run) -> bool {
        self.phase != Phase::Off && self.run == run
    }

    /// Becomes ready. Does nothing when `run` ended during its start.
    fn cover(&mut self, run: Run) {
        if self.is_current(run) {
            self.phase = Phase::Ready;
        }
    }

    /// Becomes running and returns the number of the start.
    ///
    /// Returns `None` when the mode is not ready, for example on a second press.
    fn begin(&mut self, started: SystemTime) -> Option<Run> {
        if self.phase != Phase::Ready {
            return None;
        }
        self.phase = Phase::Running { started };
        Some(self.run)
    }

    /// Returns the number of the start while Signage covers the screen.
    fn covering(&self) -> Option<Run> {
        match self.phase {
            Phase::Ready | Phase::Running { .. } => Some(self.run),
            Phase::Off | Phase::Starting => None,
        }
    }

    /// Ends a start or a run. Returns `false` when the mode was off.
    fn end(&mut self) -> bool {
        std::mem::take(&mut self.phase) != Phase::Off
    }

    /// Returns the start time, or `None` when the mode is not running.
    fn started(&self) -> Option<SystemTime> {
        match self.phase {
            Phase::Running { started } => Some(started),
            Phase::Off | Phase::Starting | Phase::Ready => None,
        }
    }

    /// Same as [`Self::started`], in milliseconds since 1970 for the page.
    fn start_ms(&self) -> Option<u64> {
        let since_1970 = self.started()?.duration_since(SystemTime::UNIX_EPOCH);
        u64::try_from(since_1970.ok()?.as_millis()).ok()
    }
}

/// What the clock does at one point of the timeline.
#[derive(Debug, PartialEq)]
enum Clock {
    Show { opacity: f64, next_look: Duration },
    Over,
}

/// Decides the opacity of the window and when to look at the clock again.
fn clock_at(elapsed: Duration) -> Clock {
    if elapsed >= END {
        return Clock::Over;
    }
    if elapsed < FADE_START {
        return Clock::Show {
            opacity: 1.0,
            // The fade must not start up to a second late.
            next_look: CLOCK_INTERVAL.min(FADE_START - elapsed),
        };
    }
    let progress = (elapsed - FADE_START).as_secs_f64() / (END - FADE_START).as_secs_f64();
    Clock::Show {
        // Starts and ends slowly, like every other change of the page.
        opacity: 1.0 - progress * progress * (3.0 - 2.0 * progress),
        next_look: FADE_INTERVAL,
    }
}

/// Returns whether a pressed key ends the mode: Esc, or Cmd+W without another
/// modifier.
fn ends_mode(key_code: u16, modifiers: NSEventModifierFlags, characters: &str) -> bool {
    let shortcut_modifiers = NSEventModifierFlags::Command
        | NSEventModifierFlags::Shift
        | NSEventModifierFlags::Option
        | NSEventModifierFlags::Control;
    let only_command = modifiers & shortcut_modifiers == NSEventModifierFlags::Command;
    key_code == ESC_KEY_CODE || (only_command && characters.eq_ignore_ascii_case("w"))
}

/// Sees key presses before any view of Signage, while Signage is active.
///
/// The page may have failed, so it cannot be the one that listens for Esc.
struct KeyMonitor(Retained<AnyObject>);

impl KeyMonitor {
    /// Consumes Esc and Cmd+W and ends `run`. All other keys go on as usual.
    fn new(app: &AppHandle, run: Run) -> Option<Self> {
        let app = app.clone();
        let on_key = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit passes a live event.
            let key = unsafe { event.as_ref() };
            let characters = key.characters().unwrap_or_default().to_string();
            if !ends_mode(key.keyCode(), key.modifierFlags(), &characters) {
                return event.as_ptr();
            }
            // `finish` removes this monitor, so it must run after the return.
            on_main_thread_after(&app, Duration::ZERO, move |app| {
                if with_state(app, |state| state.is_current(run)) {
                    finish(app);
                }
            });
            ptr::null_mut()
        });
        // SAFETY: The block returns the event it got, or null.
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &on_key)
        }
        .map(Self)
    }
}

impl Drop for KeyMonitor {
    fn drop(&mut self) {
        // SAFETY: `new` got this object from AppKit, and nothing else removes it.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}

/// Keeps the display on until it is dropped.
struct DisplayOn(Retained<ProtocolObject<dyn NSObjectProtocol>>);

impl DisplayOn {
    fn new() -> Self {
        Self(
            NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::IdleDisplaySleepDisabled,
                &NSString::from_str("Mental Reset Mode"),
            ),
        )
    }
}

impl Drop for DisplayOn {
    fn drop(&mut self) {
        // SAFETY: `new` got this object from `beginActivityWithOptions`.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}

/// What `stop` has to give back to macOS. A step that is not done yet is `None`.
#[derive(Default)]
struct Held {
    old_full_screen_behavior: Option<NSWindowCollectionBehavior>,
    display_on: Option<DisplayOn>,
    key_monitor: Option<KeyMonitor>,
}

thread_local! {
    /// Only the main thread fills it, because AppKit objects must stay there.
    static HELD: RefCell<Held> = RefCell::default();
}

/// Opens the start screen. Called by **Mental Reset Mode** in both native menus, and
/// by `idle.rs` when nobody uses the Mac.
///
/// The 10 minutes start later, in [`begin`]. Brings Signage to the front when it
/// already covers the screen, and does nothing when it already starts.
pub fn start(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    let Some(run) = with_state(app, MentalReset::start) else {
        // The click has flipped the check mark.
        menu::check_visual_mode(app, visual_mode::current(app));
        if let Some(run) = with_state(app, |state| state.covering()) {
            windows::behind_dock_icon(app, move |app| {
                // The 10 minutes can end while this waits. Signage stays hidden then.
                if with_state(app, |state| state.is_current(run)) {
                    windows::show_and_focus(&main);
                }
            });
        }
        return;
    };

    let key_monitor = KeyMonitor::new(app, run);
    if key_monitor.is_none() {
        log::error!("Failed to watch for Esc");
    }
    HELD.with_borrow_mut(|held| held.key_monitor = key_monitor);

    windows::close_settings(app);
    // Not `set_fullscreen(false)`: with it, tao reports the end of full screen at
    // once, and only `is_fullscreen` can tell when the animation is over.
    if main.is_fullscreen().unwrap_or(false) {
        let left = windows::ns_window(&main).map(|window| window.toggleFullScreen(None));
        log_if_failed("leave full screen", left);
    }
    show_after_full_screen(app, run, Instant::now() + FULL_SCREEN_TIMEOUT);
}

/// Waits until native full screen is over, then shows Signage and covers the screen.
///
/// Called by [`start`], and by itself until `deadline`.
fn show_after_full_screen(app: &AppHandle, run: Run, deadline: Instant) {
    if !with_state(app, |state| state.is_current(run)) {
        return;
    }
    let Some(main) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    if !is_full_screen(&main) {
        windows::behind_dock_icon(app, move |app| cover_screen(app, run));
        return;
    }
    if Instant::now() < deadline {
        on_main_thread_after(app, FULL_SCREEN_INTERVAL, move |app| {
            show_after_full_screen(app, run, deadline);
        });
        return;
    }
    log::error!("Mental Reset Mode ended, because macOS did not leave full screen");
    stop(app);
    // Signage could have been hidden when the user chose the mode.
    windows::bring_to_front(&main);
}

/// Returns whether the window is in native full screen or still leaves it.
///
/// `tao` restores the old style mask when the animation is over. During simple
/// full screen, that would bring the titlebar back, so its state counts too.
fn is_full_screen(window: &WebviewWindow) -> bool {
    let has_full_screen_style = || {
        windows::ns_window(window)
            .is_ok_and(|window| window.styleMask().contains(NSWindowStyleMask::FullScreen))
    };
    window.is_fullscreen().unwrap_or(false) || has_full_screen_style()
}

/// Shows Signage and does the last steps of the start.
///
/// Called by [`show_after_full_screen`]. All steps run in one task, so no key press
/// and no menu item can come between them.
fn cover_screen(app: &AppHandle, run: Run) {
    if !with_state(app, |state| state.is_current(run)) {
        return;
    }
    let Some(main) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    windows::show_and_focus(&main);
    if let Err(error) = prepare_window(&main) {
        log::error!("Failed to start Mental Reset Mode: {error}");
        stop(app);
        return;
    }
    with_state(app, |state| state.cover(run));
    visual_mode::set(app, VisualMode::MentalReset);
}

/// Starts the 10 minutes. Called by the `begin_mental_reset` command when the user
/// presses the circle on the start screen.
///
/// Returns the same as [`start_ms`]. A second press changes nothing.
pub fn begin(app: &AppHandle) -> Option<u64> {
    let started = SystemTime::now() - skipped_time();
    if let Some(run) = with_state(app, |state| state.begin(started)) {
        // Not on the start screen: nobody may be there to press the circle.
        HELD.with_borrow_mut(|held| held.display_on = Some(DisplayOn::new()));
        // The page hides the cursor, but WebKit applies that only after a movement.
        // The cursor would stay where the circle was.
        NSCursor::setHiddenUntilMouseMoves(true);
        look_at_clock(app, run);
    }
    start_ms(app)
}

/// Puts the window over the menu bar and the Dock.
fn prepare_window(main: &WebviewWindow) -> Result<(), Box<dyn Error>> {
    // On no display, `set_simple_fullscreen` would stop the app with a panic.
    if main.current_monitor()?.is_none() {
        return Err("Signage is on no display".into());
    }
    main.set_simple_fullscreen(true)?;
    focus_page(main)?;
    let old_behavior = windows::block_full_screen(main)?;
    HELD.with_borrow_mut(|held| held.old_full_screen_behavior = Some(old_behavior));
    Ok(())
}

/// Gives the keyboard to the page.
///
/// `tao` gives it to its own view each time the style of the window changes, so
/// this runs after simple full screen starts and after it ends.
fn focus_page(main: &WebviewWindow) -> tauri::Result<()> {
    AsRef::<Webview>::as_ref(main).set_focus()
}

/// Returns how much of the timeline a debug build skips.
///
/// `SIGNAGE_MENTAL_RESET_START=590` starts the clock at that second, so a check of
/// the end does not take 10 minutes.
fn skipped_time() -> Duration {
    if !cfg!(debug_assertions) {
        return Duration::ZERO;
    }
    std::env::var("SIGNAGE_MENTAL_RESET_START")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .map_or(Duration::ZERO, Duration::from_secs)
}

/// Fades the window and ends the mode on time.
///
/// Called by [`begin`], and by itself until `run` is over.
fn look_at_clock(app: &AppHandle, run: Run) {
    let started = with_state(app, |state| {
        state.started().filter(|_| state.is_current(run))
    });
    let Some(started) = started else {
        return;
    };
    // An error means that the user set the time back to before the start.
    match clock_at(started.elapsed().unwrap_or_default()) {
        Clock::Over => {
            finish(app);
        }
        Clock::Show { opacity, next_look } => {
            set_opacity(app, opacity);
            on_main_thread_after(app, next_look, move |app| look_at_clock(app, run));
        }
    }
}

/// Ends the mode and hides Signage, so the app from before gets the focus back.
///
/// Called at the end of the 10 minutes, by Esc and Cmd+W, and when the user hides
/// or closes the main window.
///
/// Returns `false` when the mode was off. Nothing is hidden then.
pub fn finish(app: &AppHandle) -> bool {
    if !is_on(app) {
        return false;
    }
    // The user must not see the window jump back to its old size.
    set_opacity(app, 0.0);
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        log_if_failed("hide Signage", main.hide());
    }
    stop(app);
    log_if_failed("hide the app", app.hide());
    true
}

/// Ends the mode and leaves Signage visible in Default Mode.
///
/// Called by the items for the other modes and by **Settings…**, and by [`finish`]
/// behind the hidden window. Does nothing when the mode is off.
pub fn stop(app: &AppHandle) {
    if !with_state(app, MentalReset::end) {
        return;
    }
    // Dropping this ends the activity and removes the key monitor.
    let held = HELD.take();
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        // The first three change nothing when the start did not get that far.
        set_opacity(app, 1.0);
        log_if_failed(
            "leave simple full screen",
            main.set_simple_fullscreen(false),
        );
        log_if_failed("focus the page", focus_page(&main));
        if let Some(behavior) = held.old_full_screen_behavior {
            let allowed =
                windows::ns_window(&main).map(|window| window.setCollectionBehavior(behavior));
            log_if_failed("allow full screen again", allowed);
        }
    }
    visual_mode::set(app, VisualMode::Default);
}

/// Returns whether the mode starts, shows its start screen or runs.
///
/// Called by [`finish`] and by the loop in `idle.rs`.
pub fn is_on(app: &AppHandle) -> bool {
    with_state(app, |state| state.phase != Phase::Off)
}

/// Returns when the mode started, in milliseconds since 1970.
///
/// Called by the `get_mental_reset_start` command. `None` when it is not running.
pub fn start_ms(app: &AppHandle) -> Option<u64> {
    with_state(app, |state| state.start_ms())
}

fn set_opacity(app: &AppHandle, opacity: f64) {
    if let Some(main) = app.get_webview_window(MAIN_WINDOW) {
        let changed = windows::ns_window(&main).map(|window| window.setAlphaValue(opacity));
        log_if_failed("change the opacity", changed);
    }
}

fn with_state<R>(app: &AppHandle, use_state: impl FnOnce(&mut MentalReset) -> R) -> R {
    use_state(&mut app.state::<Mutex<MentalReset>>().lock().unwrap())
}

/// protects=when the mode starts, fades and ends, and which keys end it;
/// fails_when=Esc cannot cancel a start, an old start changes a new one, or the
/// mode ends early or late;
/// no_claim=full screen, focus, opacity and the display, which need a real screen.
#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_millis(milliseconds)
    }

    #[test]
    fn choosing_the_mode_again_does_not_start_it_twice() {
        // Arrange
        let mut mode = MentalReset::default();
        let run = mode.start().unwrap();

        // Act and assert: while it starts, on the start screen, and while it runs.
        assert_eq!(mode.start(), None);
        mode.cover(run);
        assert_eq!(mode.start(), None);
        mode.begin(at(1_798_700_000_000));
        assert_eq!(mode.start(), None);
        assert_eq!(mode.start_ms(), Some(1_798_700_000_000));
    }

    #[test]
    fn the_page_gets_the_start_time_only_while_the_mode_runs() {
        let mut mode = MentalReset::default();
        assert_eq!(mode.start_ms(), None, "off");

        let run = mode.start().unwrap();
        assert_eq!(mode.start_ms(), None, "starting");

        mode.cover(run);
        assert_eq!(mode.start_ms(), None, "start screen");

        mode.begin(at(1_798_700_000_123));
        assert_eq!(mode.start_ms(), Some(1_798_700_000_123), "running");

        assert!(mode.end());
        assert_eq!(mode.start_ms(), None, "off again");
    }

    #[test]
    fn esc_during_the_start_cancels_the_steps_that_still_wait() {
        // Arrange
        let mut mode = MentalReset::default();
        let run = mode.start().unwrap();
        assert!(mode.is_current(run));

        // Act
        let was_on = mode.end();
        mode.cover(run);

        // Assert
        assert!(was_on);
        assert!(!mode.is_current(run));
        assert_eq!(mode.covering(), None);
    }

    #[test]
    fn a_step_of_a_cancelled_start_does_not_touch_the_next_start() {
        // Arrange
        let mut mode = MentalReset::default();
        let cancelled = mode.start().unwrap();
        mode.end();
        let next = mode.start().unwrap();

        // Act
        mode.cover(cancelled);

        // Assert
        assert!(!mode.is_current(cancelled));
        assert!(mode.is_current(next));
        assert_eq!(mode.covering(), None);
    }

    #[test]
    fn a_second_press_on_the_circle_does_not_restart_the_10_minutes() {
        // Arrange
        let mut mode = MentalReset::default();
        let run = mode.start().unwrap();
        mode.cover(run);
        assert_eq!(mode.begin(at(1_798_700_000_000)), Some(run));

        // Act
        let second = mode.begin(at(1_798_700_005_000));

        // Assert
        assert_eq!(second, None);
        assert_eq!(mode.start_ms(), Some(1_798_700_000_000));
    }

    #[test]
    fn a_press_after_esc_does_not_start_the_10_minutes() {
        // Arrange
        let mut mode = MentalReset::default();
        let run = mode.start().unwrap();
        mode.cover(run);
        mode.end();

        // Act and assert
        assert_eq!(mode.begin(at(1_798_700_000_000)), None);
        assert_eq!(mode.start_ms(), None);
    }

    #[test]
    fn hiding_signage_in_another_mode_ends_nothing() {
        let mut mode = MentalReset::default();

        assert!(!mode.end());
    }

    #[test]
    fn signage_stays_opaque_until_the_fade_starts() {
        for (elapsed_ms, next_look_ms) in [(0, 1_000), (300_000, 1_000), (608_100, 400)] {
            assert_eq!(
                clock_at(Duration::from_millis(elapsed_ms)),
                Clock::Show {
                    opacity: 1.0,
                    next_look: Duration::from_millis(next_look_ms),
                },
                "{elapsed_ms} ms"
            );
        }
    }

    #[test]
    fn signage_fades_out_in_the_last_two_seconds() {
        let opacity_at = |milliseconds| match clock_at(Duration::from_millis(milliseconds)) {
            Clock::Show { opacity, next_look } => {
                assert_eq!(next_look, Duration::from_micros(16_667));
                opacity
            }
            Clock::Over => panic!("the mode ended at {milliseconds} ms"),
        };

        assert!((opacity_at(608_500) - 1.0).abs() < 1e-9);
        assert!((opacity_at(609_000) - 0.843_75).abs() < 1e-9);
        assert!((opacity_at(609_500) - 0.5).abs() < 1e-9);
        assert!(opacity_at(610_499) < 0.001);
    }

    #[test]
    fn the_mode_is_over_at_the_end_and_after_a_long_sleep() {
        assert_eq!(clock_at(Duration::from_millis(610_500)), Clock::Over);
        assert_eq!(clock_at(Duration::from_secs(8 * 60 * 60)), Clock::Over);
    }

    #[test]
    fn esc_and_command_w_end_the_mode() {
        let none = NSEventModifierFlags::empty();
        let command = NSEventModifierFlags::Command;
        let caps_lock = NSEventModifierFlags::CapsLock;

        assert!(ends_mode(53, none, "\u{1b}"), "Esc");
        assert!(ends_mode(13, command, "w"), "Cmd+W");
        assert!(ends_mode(13, command | caps_lock, "W"), "Cmd+W, Caps Lock");
    }

    #[test]
    fn other_keys_reach_signage_and_its_menus() {
        let none = NSEventModifierFlags::empty();
        let command = NSEventModifierFlags::Command;
        let shift = NSEventModifierFlags::Shift;

        assert!(!ends_mode(13, none, "w"), "W");
        assert!(!ends_mode(12, command, "q"), "Cmd+Q");
        assert!(!ends_mode(13, command | shift, "W"), "Cmd+Shift+W");
    }
}
