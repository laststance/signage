//! The menu bar icon.

use tauri::{image::Image, menu::Menu, tray::TrayIconBuilder, AppHandle, Wry};

const TRAY_ID: &str = "signage";

/// Pixels per side. macOS draws the image 18 pt high, so this is 2x.
const SIZE: u32 = 36;

/// Creates the menu bar icon. `main.rs` calls this once at launch.
pub fn create(app: &AppHandle, menu: &Menu<Wry>, visible: bool) -> tauri::Result<()> {
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        // Not a template image: the icon is white on purpose, so macOS must not
        // recolor it.
        .icon(Image::new_owned(ring_pixels(), SIZE, SIZE))
        .tooltip("Signage")
        .menu(menu)
        .show_menu_on_left_click(true)
        .build(app)?;
    tray.set_visible(visible)
}

/// Applies the **Show in menu bar** setting. Called by `set_show_in_menu_bar`.
///
/// # Errors
///
/// Returns text for the log, also when the icon could not be created at launch.
pub fn set_visible(app: &AppHandle, visible: bool) -> Result<(), String> {
    app.tray_by_id(TRAY_ID)
        .ok_or("Signage has no menu bar icon")?
        .set_visible(visible)
        .map_err(|error| error.to_string())
}

/// Replaces the menu after the global shortcut changed. Called by `menu::rebuild`.
pub fn set_menu(app: &AppHandle, menu: Menu<Wry>) -> tauri::Result<()> {
    app.tray_by_id(TRAY_ID)
        .map_or(Ok(()), |tray| tray.set_menu(Some(menu)))
}

/// Draws a white ring with a dot in the middle, as RGBA pixels.
fn ring_pixels() -> Vec<u8> {
    const WHITE: [u8; 4] = [255, 255, 255, 230];
    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    let center = f64::from(SIZE) / 2.0;

    (0..SIZE * SIZE)
        .flat_map(|index| {
            let x = f64::from(index % SIZE) + 0.5 - center;
            let y = f64::from(index / SIZE) + 0.5 - center;
            let distance = x.hypot(y);
            let in_ring = (9.0..=13.0).contains(&distance);
            let in_dot = distance <= 3.0;
            if in_ring || in_dot {
                WHITE
            } else {
                CLEAR
            }
        })
        .collect()
}

/// protects=the menu bar icon image; fails_when=it is empty or has another shape;
/// no_claim=how the menu bar draws it (VM run).
#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_at(pixels: &[u8], x: usize, y: usize) -> u8 {
        pixels[(y * 36 + x) * 4 + 3]
    }

    #[test]
    fn the_icon_is_a_ring_with_a_dot() {
        let pixels = ring_pixels();

        assert_eq!(pixels.len(), 36 * 36 * 4);
        assert_eq!(alpha_at(&pixels, 0, 0), 0, "corner");
        assert_eq!(alpha_at(&pixels, 18, 7), 230, "ring");
        assert_eq!(alpha_at(&pixels, 18, 12), 0, "gap");
        assert_eq!(alpha_at(&pixels, 18, 18), 230, "dot");
    }
}
