//! Tells the packaged app from a plain binary.

use std::path::Path;

/// Whether this process runs from an `.app` bundle.
///
/// `tauri dev` and `cargo run` start a plain binary. macOS cannot start that at
/// login. The updater would replace the whole directory around it.
pub fn is_running() -> bool {
    std::env::current_exe().is_ok_and(|path| is_inside(&path))
}

fn is_inside(executable: &Path) -> bool {
    let mut parents = executable.ancestors().skip(1);
    let is_executable_directory = parents
        .next()
        .is_some_and(|directory| directory.ends_with("Contents/MacOS"));
    let bundle = parents.nth(1);
    is_executable_directory
        && bundle
            .and_then(Path::extension)
            .is_some_and(|extension| extension == "app")
}

/// protects=files next to a plain binary; fails_when=the updater may run outside an
/// app; no_claim=the updater's own path logic.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packaged_app_can_update_itself() {
        assert!(is_inside(Path::new(
            "/Applications/Signage.app/Contents/MacOS/Signage"
        )));
    }

    #[test]
    fn an_update_never_replaces_the_directory_of_a_plain_binary() {
        for path in [
            "/project/src-tauri/target/debug/signage",
            "/project/Signage.app/tools/signage",
            "/project/Contents/MacOS/signage",
        ] {
            assert!(!is_inside(Path::new(path)), "{path}");
        }
    }
}
