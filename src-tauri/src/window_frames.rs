//! The frames of the open windows, which Mental Reset Mode draws at its end.

use objc2_core_foundation::{
    CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    kCGNullWindowID, kCGWindowAlpha, kCGWindowBounds, kCGWindowLayer, kCGWindowOwnerPID,
    CGRectIntersection, CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo,
    CGWindowListOption,
};
use serde::Serialize;
use tauri::WebviewWindow;

use crate::menu;

/// More frames than this would not leave enough stars for each one.
const MAX_FRAMES: usize = 4;

/// Smaller windows are palettes and other helpers, not work to return to.
const MIN_SIZE: CGSize = CGSize {
    width: 200.0,
    height: 120.0,
};

/// Below this, a window is on screen but the user cannot see it.
const MIN_ALPHA: f64 = 0.1;

/// The layer of normal windows. The menu bar, the Dock and panels have others.
const NORMAL_LAYER: i32 = 0;

/// The type of one entry in the list from macOS.
type WindowInfo = CFDictionary<CFString, CFType>;

/// The frame of a window in page pixels, from the top left corner of the page.
#[derive(Debug, PartialEq, Serialize)]
pub struct Frame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// The part of a window list entry that Signage reads. Never add the title.
#[derive(Debug, Clone, PartialEq)]
struct ListedWindow {
    owner: i32,
    layer: i32,
    alpha: f64,
    /// In points, from the top left corner of the main display.
    bounds: CGRect,
}

impl ListedWindow {
    /// Returns `None` for an entry without an owner, layer or position.
    fn read(info: &WindowInfo) -> Option<Self> {
        // SAFETY: These are constants of CoreGraphics.
        let (owner, layer, alpha, bounds) = unsafe {
            (
                kCGWindowOwnerPID,
                kCGWindowLayer,
                kCGWindowAlpha,
                kCGWindowBounds,
            )
        };
        let number = |key| info.get(key)?.downcast::<CFNumber>().ok();
        let bounds = info.get(bounds)?.downcast::<CFDictionary>().ok()?;
        Some(Self {
            owner: number(owner)?.as_i32()?,
            layer: number(layer)?.as_i32()?,
            // A window without this value counts as visible.
            alpha: number(alpha)
                .and_then(|alpha| alpha.as_f64())
                .unwrap_or(1.0),
            bounds: read_rect(&bounds)?,
        })
    }
}

fn read_rect(representation: &CFDictionary) -> Option<CGRect> {
    let mut rect = CGRect::default();
    // SAFETY: The function checks the entries itself, and `rect` is a valid pointer.
    let is_rect =
        unsafe { CGRectMakeWithDictionaryRepresentation(Some(representation), &mut rect) };
    is_rect.then_some(rect)
}

/// Returns the frames of the front windows on the display of `window`.
///
/// Called by the `get_window_frames` command. Reads no titles, and does not need
/// the Screen Recording permission. The result is never empty: without a usable
/// window it has one frame, the edge of the screen.
///
/// # Errors
///
/// Returns text for the page when macOS names no display.
pub fn current(window: &WebviewWindow) -> Result<Vec<Frame>, String> {
    let display = display_bounds(window)
        .map_err(|error| format!("Failed to find the display: {error}"))?
        .ok_or("Signage has no display")?;
    let own_process = std::process::id().cast_signed();
    let zoom = menu::zoom_factor(window);
    Ok(frames(listed_windows(), own_process, display, zoom))
}

/// Returns the display of `window` in the points of the window list.
///
/// A window that macOS hides can have no display. The main one then stands in.
fn display_bounds(window: &WebviewWindow) -> tauri::Result<Option<CGRect>> {
    let monitor = match window.current_monitor()? {
        Some(monitor) => Some(monitor),
        None => window.primary_monitor()?,
    };
    Ok(monitor.map(|monitor| {
        let scale = monitor.scale_factor();
        let origin = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        CGRect::new(
            CGPoint::new(origin.x, origin.y),
            CGSize::new(size.width, size.height),
        )
    }))
}

/// Asks macOS for the windows on screen, from front to back.
fn listed_windows() -> Vec<ListedWindow> {
    let Some(list) =
        CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, kCGNullWindowID)
    else {
        return Vec::new();
    };
    // SAFETY: Apple documents the list as dictionaries with these keys.
    let list = unsafe { CFRetained::cast_unchecked::<CFArray<WindowInfo>>(list) };
    list.iter()
        .filter_map(|info| ListedWindow::read(&info))
        .collect()
}

/// Picks the windows that the user returns to and converts them for the page.
///
/// * `windows` - From front to back.
/// * `display` - The display that Signage covers.
/// * `zoom` - The page zoom of Signage. One page pixel is this many points.
fn frames(windows: Vec<ListedWindow>, own_process: i32, display: CGRect, zoom: f64) -> Vec<Frame> {
    let to_page = |rect: CGRect| Frame {
        x: (rect.origin.x - display.origin.x) / zoom,
        y: (rect.origin.y - display.origin.y) / zoom,
        width: rect.size.width / zoom,
        height: rect.size.height / zoom,
    };
    let frames: Vec<Frame> = windows
        .into_iter()
        .filter(|window| {
            window.owner != own_process && window.layer == NORMAL_LAYER && window.alpha >= MIN_ALPHA
        })
        // The size of a window on another display is 0 here.
        .map(|window| CGRectIntersection(window.bounds, display))
        .filter(|part| part.size.width >= MIN_SIZE.width && part.size.height >= MIN_SIZE.height)
        .take(MAX_FRAMES)
        .map(to_page)
        .collect();
    if frames.is_empty() {
        return vec![screen_edge(display, zoom)];
    }
    frames
}

/// Returns the edge of the screen, 1 page pixel inside, so its lines are visible.
fn screen_edge(display: CGRect, zoom: f64) -> Frame {
    Frame {
        x: 1.0,
        y: 1.0,
        width: display.size.width / zoom - 2.0,
        height: display.size.height / zoom - 2.0,
    }
}

/// protects=which windows Mental Reset Mode returns to and where it draws them;
/// fails_when=a frame is missing, is not the user's work, or is next to its window;
/// no_claim=what macOS lists without the Screen Recording permission (VM run).
#[cfg(test)]
mod tests {
    use objc2_core_graphics::CGRectCreateDictionaryRepresentation;

    use super::*;

    const SIGNAGE: i32 = 100;
    const EDITOR: i32 = 200;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
    }

    fn editor_window(bounds: CGRect) -> ListedWindow {
        ListedWindow {
            owner: EDITOR,
            layer: 0,
            alpha: 1.0,
            bounds,
        }
    }

    fn main_display() -> CGRect {
        rect(0.0, 0.0, 1512.0, 982.0)
    }

    const MAIN_DISPLAY_EDGE: Frame = Frame {
        x: 1.0,
        y: 1.0,
        width: 1510.0,
        height: 980.0,
    };

    #[test]
    fn the_frame_of_a_window_is_where_the_window_is() {
        let windows = vec![editor_window(rect(100.0, 50.0, 800.0, 600.0))];

        assert_eq!(
            frames(windows, SIGNAGE, main_display(), 1.0),
            [Frame {
                x: 100.0,
                y: 50.0,
                width: 800.0,
                height: 600.0
            }]
        );
    }

    #[test]
    fn a_zoomed_page_on_a_second_display_draws_the_frame_in_the_same_place() {
        // Arrange: the second display is left of the main one and a bit higher.
        let display = rect(-1920.0, -100.0, 1920.0, 1080.0);
        let windows = vec![editor_window(rect(-1800.0, 20.0, 960.0, 600.0))];

        // Act
        let frames = frames(windows, SIGNAGE, display, 1.2);

        // Assert
        assert_eq!(
            frames,
            [Frame {
                x: 100.0,
                y: 100.0,
                width: 800.0,
                height: 500.0
            }]
        );
    }

    #[test]
    fn only_windows_that_the_user_works_in_get_a_frame() {
        // Arrange
        let normal = editor_window(rect(0.0, 0.0, 800.0, 600.0));
        let ignored = [
            (
                "Signage itself",
                ListedWindow {
                    owner: SIGNAGE,
                    ..normal.clone()
                },
            ),
            (
                "the Dock",
                ListedWindow {
                    layer: 20,
                    ..normal.clone()
                },
            ),
            (
                "a transparent window",
                ListedWindow {
                    alpha: 0.05,
                    ..normal.clone()
                },
            ),
            (
                "a narrow window",
                editor_window(rect(0.0, 0.0, 199.0, 600.0)),
            ),
            ("a low window", editor_window(rect(0.0, 0.0, 800.0, 119.0))),
            (
                "a window on another display",
                editor_window(rect(1600.0, 0.0, 800.0, 600.0)),
            ),
            (
                "a window with only a strip on this display",
                editor_window(rect(1412.0, 0.0, 800.0, 600.0)),
            ),
        ];

        for (name, window) in ignored {
            // Act
            let frames = frames(vec![window], SIGNAGE, main_display(), 1.0);

            // Assert
            assert_eq!(frames, [MAIN_DISPLAY_EDGE], "{name}");
        }
    }

    #[test]
    fn a_small_and_faint_window_at_the_limit_still_gets_a_frame() {
        let window = ListedWindow {
            alpha: 0.1,
            ..editor_window(rect(10.0, 40.0, 200.0, 120.0))
        };

        assert_eq!(
            frames(vec![window], SIGNAGE, main_display(), 1.0),
            [Frame {
                x: 10.0,
                y: 40.0,
                width: 200.0,
                height: 120.0
            }]
        );
    }

    #[test]
    fn a_window_across_the_edge_of_the_display_is_cut_there() {
        let windows = vec![editor_window(rect(-300.0, 700.0, 900.0, 600.0))];

        assert_eq!(
            frames(windows, SIGNAGE, main_display(), 1.0),
            [Frame {
                x: 0.0,
                y: 700.0,
                width: 600.0,
                height: 282.0
            }]
        );
    }

    #[test]
    fn the_four_front_windows_get_frames_from_front_to_back() {
        // Arrange
        let windows = [10.0, 20.0, 30.0, 40.0, 50.0]
            .map(|x| editor_window(rect(x, 0.0, 800.0, 600.0)))
            .to_vec();

        // Act
        let frames = frames(windows, SIGNAGE, main_display(), 1.0);

        // Assert
        let positions: Vec<f64> = frames.iter().map(|frame| frame.x).collect();
        assert_eq!(positions, [10.0, 20.0, 30.0, 40.0]);
    }

    #[test]
    fn without_any_window_the_edge_of_the_screen_is_the_frame() {
        assert_eq!(
            frames(Vec::new(), SIGNAGE, main_display(), 1.0),
            [MAIN_DISPLAY_EDGE]
        );
    }

    #[test]
    fn the_page_receives_the_field_names_it_knows() {
        assert_eq!(
            serde_json::to_string(&MAIN_DISPLAY_EDGE).unwrap(),
            r#"{"x":1.0,"y":1.0,"width":1510.0,"height":980.0}"#
        );
    }

    /// Builds one entry like macOS does, without the keys in `missing`.
    fn entry(missing: &[&CFString]) -> CFRetained<WindowInfo> {
        // SAFETY: These are constants of CoreGraphics.
        let (owner, layer, alpha, bounds) = unsafe {
            (
                kCGWindowOwnerPID,
                kCGWindowLayer,
                kCGWindowAlpha,
                kCGWindowBounds,
            )
        };
        let bounds_value = CGRectCreateDictionaryRepresentation(rect(100.0, 50.0, 800.0, 600.0));
        let (owner_value, layer_value, alpha_value) = (
            CFNumber::new_i32(EDITOR),
            CFNumber::new_i32(0),
            CFNumber::new_f32(0.5),
        );
        let entries: [(&CFString, &CFType); 4] = [
            (owner, &owner_value),
            (layer, &layer_value),
            (alpha, &alpha_value),
            (bounds, &bounds_value),
        ];
        let (keys, values): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .filter(|(key, _)| !missing.contains(key))
            .unzip();
        CFDictionary::from_slices(&keys, &values)
    }

    #[test]
    fn a_window_from_macos_keeps_its_position_and_owner() {
        assert_eq!(
            ListedWindow::read(&entry(&[])),
            Some(ListedWindow {
                owner: EDITOR,
                layer: 0,
                alpha: 0.5,
                bounds: rect(100.0, 50.0, 800.0, 600.0),
            })
        );
    }

    #[test]
    fn a_window_without_an_alpha_value_counts_as_visible() {
        let alpha = unsafe { kCGWindowAlpha };

        let window = ListedWindow::read(&entry(&[alpha])).unwrap();

        assert!((window.alpha - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_window_without_an_owner_or_a_position_is_skipped() {
        let (owner, bounds) = unsafe { (kCGWindowOwnerPID, kCGWindowBounds) };

        assert_eq!(ListedWindow::read(&entry(&[owner])), None, "owner");
        assert_eq!(ListedWindow::read(&entry(&[bounds])), None, "position");
    }
}
