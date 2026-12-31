//! Opens the start screen of Mental Reset Mode when nobody uses the Mac.
//!
//! [`IdleWatch`] decides and never asks macOS. The functions at the end ask macOS.
//! None of them needs a permission. Signage reads the time since the last input,
//! never which key it was.

use std::{
    ptr,
    ptr::NonNull,
    time::{Duration, Instant},
};

use objc2_core_audio::{
    kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioHardwarePropertyDefaultInputDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioObjectUnknown, AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectPropertySelector,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGDisplayIsAsleep, CGEventSource, CGEventSourceStateID, CGEventType, CGMainDisplayID,
    CGSessionCopyCurrentDictionary,
};
use objc2_io_kit::{kIOReturnSuccess, IOPMCopyAssertionsStatus};
use tauri::AppHandle;

use crate::{mental_reset, settings::with_store, windows::on_main_thread_after};

/// How often the loop looks.
///
/// The time after a film or a call counts from the last look that saw it, so the
/// start screen can open up to this much early.
const LOOK_INTERVAL: Duration = Duration::from_secs(10);

/// `kCGAnyInputEventType`, which the bindings leave out: keyboard, mouse and tablet.
const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

/// What the loop does after one look.
#[derive(Debug, PartialEq)]
enum Look {
    OpenNow,
    AgainIn(Duration),
}

/// Remembers when Signage last had a reason not to open. Never asks macOS.
#[derive(Debug)]
struct IdleWatch {
    last_busy: Instant,
}

impl IdleWatch {
    /// Decides whether nobody has used the Mac for `limit`.
    ///
    /// The time counts from the last input or the last busy look, whichever came
    /// later. Opening counts as busy, so a start that fails is not repeated at once.
    fn look(
        &mut self,
        limit: Duration,
        since_input: Duration,
        is_busy: bool,
        now: Instant,
    ) -> Look {
        if is_busy {
            self.last_busy = now;
        }
        let idle = since_input.min(now.duration_since(self.last_busy));
        if idle < limit {
            return Look::AgainIn(LOOK_INTERVAL.min(limit - idle));
        }
        self.last_busy = now;
        Look::OpenNow
    }
}

/// Converts the setting. Returns `None` when it is off.
///
/// * `debug_seconds` - Replaces the minutes, but does not turn the setting on.
fn idle_limit(minutes: u64, debug_seconds: Option<u64>) -> Option<Duration> {
    (minutes > 0).then(|| Duration::from_secs(debug_seconds.unwrap_or(minutes * 60)))
}

/// Returns the seconds that replace the minutes in a debug build.
///
/// With `SIGNAGE_IDLE_SECONDS=20`, a check does not take 5 minutes.
fn debug_seconds() -> Option<u64> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("SIGNAGE_IDLE_SECONDS").ok()?.parse().ok()
}

/// Starts the loop. `main.rs` calls this once at launch.
///
/// It also runs while the setting is off, so a change works without a restart.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut watch = IdleWatch {
            last_busy: Instant::now(),
        };
        loop {
            let delay = look_once(&app, &mut watch);
            tokio::time::sleep(delay).await;
        }
    });
}

/// Opens the start screen if it is time. Returns when to look again.
fn look_once(app: &AppHandle, watch: &mut IdleWatch) -> Duration {
    let minutes = with_store(app, |store| store.get().mental_reset_after_idle_minutes);
    // Off, so nothing below may ask macOS.
    let Some(limit) = idle_limit(minutes, debug_seconds()) else {
        return LOOK_INTERVAL;
    };
    match watch.look(limit, since_last_input(), is_busy(app), Instant::now()) {
        Look::AgainIn(delay) => delay,
        Look::OpenNow => {
            log::info!("No input for {limit:?}, so Mental Reset Mode opens");
            on_main_thread_after(app, Duration::ZERO, mental_reset::start);
            LOOK_INTERVAL
        }
    }
}

/// Returns whether Signage must stay away, or could not be seen anyway.
fn is_busy(app: &AppHandle) -> bool {
    mental_reset::is_on(app)
        || is_session_away()
        || CGDisplayIsAsleep(CGMainDisplayID())
        || is_display_kept_on()
        || is_microphone_in_use()
}

/// Returns the time since the last key press, pointer movement or click.
fn since_last_input() -> Duration {
    let seconds = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::HIDSystemState,
        ANY_INPUT,
    );
    // A value that is no time counts as an input right now.
    Duration::try_from_secs_f64(seconds).unwrap_or_default()
}

/// Returns whether the screen is locked or shows the session of another user.
fn is_session_away() -> bool {
    // `None` means that this process has no session with a screen.
    let Some(session) = CGSessionCopyCurrentDictionary() else {
        return true;
    };
    // SAFETY: Apple documents the keys as text. `flag` checks the type of each value.
    let session = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(session) };
    let flag = |key| {
        let value = session.get(&CFString::from_static_str(key))?;
        Some(value.downcast::<CFBoolean>().ok()?.as_bool())
    };
    // Apple does not document the first key. It is there only while the screen is locked.
    flag("CGSSessionScreenIsLocked") == Some(true) || flag("kCGSSessionOnConsoleKey") != Some(true)
}

/// Returns whether any process keeps the display on, as video players and calls do.
fn is_display_kept_on() -> bool {
    let mut levels = ptr::null();
    // SAFETY: The pointer is valid during the call.
    let result = unsafe { IOPMCopyAssertionsStatus(&mut levels) };
    let Some(levels) = NonNull::new(levels.cast_mut()).filter(|_| result == kIOReturnSuccess)
    else {
        // Better no start screen than one over a film.
        return true;
    };
    // SAFETY: A "Copy" function gives the dictionary to the caller. Apple documents
    // the keys as text and the values as numbers.
    let levels: CFRetained<CFDictionary<CFString, CFNumber>> =
        unsafe { CFRetained::from_raw(levels.cast()) };
    // The second one is the old name, which some apps still use.
    ["PreventUserIdleDisplaySleep", "NoDisplaySleepAssertion"]
        .into_iter()
        .filter_map(|name| levels.get(&CFString::from_static_str(name))?.as_i32())
        .any(|level| level > 0)
}

/// Returns whether any process listens to the default microphone, as in a call.
///
/// This reads the state of the device and no sound, so macOS asks the user nothing.
fn is_microphone_in_use() -> bool {
    let system = kAudioObjectSystemObject.cast_unsigned();
    audio_property(system, kAudioHardwarePropertyDefaultInputDevice)
        // A Mac mini has no microphone.
        .filter(|&device| device != kAudioObjectUnknown)
        .and_then(|device| audio_property(device, kAudioDevicePropertyDeviceIsRunningSomewhere))
        .is_some_and(|running| running != 0)
}

/// Reads a CoreAudio property that is one `u32`. Returns `None` on an error.
///
/// CoreAudio keeps the values fresh through the main run loop, which Tauri runs.
fn audio_property(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Option<u32> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let mut value = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: All pointers are valid during the call, and `size` is the size of `value`.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// protects=when Signage opens by itself;
/// fails_when=the start screen covers a film or a call, opens right after one, opens
/// twice in a row, or opens with the setting off;
/// no_claim=what macOS reports and the window, which need a real screen.
#[cfg(test)]
mod tests {
    use super::*;

    const FIVE_MINUTES: Duration = Duration::from_secs(300);

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn five_minutes_without_input_open_the_start_screen() {
        // Arrange
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };

        // Act
        let look = watch.look(FIVE_MINUTES, seconds(300), false, launch + seconds(1_000));

        // Assert
        assert_eq!(look, Look::OpenNow);
    }

    #[test]
    fn an_input_starts_the_time_again() {
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };
        let mut look_after_input =
            |since_input| watch.look(FIVE_MINUTES, since_input, false, launch + seconds(1_000));

        assert_eq!(look_after_input(seconds(0)), Look::AgainIn(seconds(10)));
        assert_eq!(look_after_input(seconds(200)), Look::AgainIn(seconds(10)));
        // The last look comes on time, not up to 10 seconds late.
        assert_eq!(look_after_input(seconds(297)), Look::AgainIn(seconds(3)));
    }

    #[test]
    fn a_two_hour_film_or_call_without_input_is_never_covered() {
        // Arrange
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };

        for second in (0..=7_200).step_by(10) {
            // Act
            let look = watch.look(
                FIVE_MINUTES,
                seconds(second),
                true,
                launch + seconds(second),
            );

            // Assert
            assert_eq!(look, Look::AgainIn(seconds(10)), "{second} s");
        }
    }

    #[test]
    fn after_a_film_the_whole_time_has_to_pass_again() {
        // Arrange: a film without input ends after 7,200 seconds.
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };
        watch.look(FIVE_MINUTES, seconds(7_200), true, launch + seconds(7_200));
        let mut look_at = |second| {
            watch.look(
                FIVE_MINUTES,
                seconds(second),
                false,
                launch + seconds(second),
            )
        };

        // Act and assert
        assert_eq!(look_at(7_210), Look::AgainIn(seconds(10)));
        assert_eq!(look_at(7_499), Look::AgainIn(seconds(1)));
        assert_eq!(look_at(7_500), Look::OpenNow);
    }

    #[test]
    fn an_input_after_the_film_counts_and_not_the_end_of_the_film() {
        // Arrange
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };
        watch.look(FIVE_MINUTES, seconds(0), true, launch);

        // Act
        let look = watch.look(FIVE_MINUTES, seconds(100), false, launch + seconds(1_000));

        // Assert
        assert_eq!(look, Look::AgainIn(seconds(10)));
    }

    #[test]
    fn the_start_screen_does_not_open_twice_in_a_row() {
        // Arrange
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };
        let first = watch.look(FIVE_MINUTES, seconds(300), false, launch + seconds(300));
        assert_eq!(first, Look::OpenNow);

        // Act: the start failed or ended at once, so nothing is busy.
        let second = watch.look(FIVE_MINUTES, seconds(310), false, launch + seconds(310));

        // Assert
        assert_eq!(second, Look::AgainIn(seconds(10)));
    }

    #[test]
    fn a_launch_after_a_long_time_without_input_does_not_open_the_start_screen() {
        // Arrange
        let launch = Instant::now();
        let mut watch = IdleWatch { last_busy: launch };

        // Act
        let look = watch.look(FIVE_MINUTES, seconds(3_600), false, launch);

        // Assert
        assert_eq!(look, Look::AgainIn(seconds(10)));
    }

    #[test]
    fn the_setting_gives_minutes_and_a_debug_check_cannot_turn_it_on() {
        assert_eq!(idle_limit(0, None), None);
        assert_eq!(idle_limit(0, Some(20)), None);
        assert_eq!(idle_limit(5, None), Some(seconds(300)));
        assert_eq!(idle_limit(30, None), Some(seconds(1_800)));
        assert_eq!(idle_limit(30, Some(20)), Some(seconds(20)));
    }
}
