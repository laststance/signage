//! Facts about the app this process runs from.

use std::{env, fs, os::unix::fs::MetadataExt, path::Path, sync::OnceLock};

/// Device and inode of the executable at launch.
static LAUNCHED_FILE: OnceLock<Option<(u64, u64)>> = OnceLock::new();

/// Remembers the executable. `main.rs` calls this first.
pub fn remember() {
    LAUNCHED_FILE.get_or_init(executable_id);
}

/// Whether the launch path still has the app that this process runs.
///
/// The user can move Signage or put another version there while it runs. The
/// updater asks before it replaces the app.
pub fn is_unchanged() -> bool {
    let launched = LAUNCHED_FILE.get().copied().flatten();
    launched.is_some() && launched == executable_id()
}

fn executable_id() -> Option<(u64, u64)> {
    file_id(&env::current_exe().ok()?)
}

fn file_id(path: &Path) -> Option<(u64, u64)> {
    let file = fs::metadata(path).ok()?;
    Some((file.dev(), file.ino()))
}

/// Whether this process runs from an `.app` bundle.
///
/// `tauri dev` and `cargo run` start a plain binary. macOS cannot start that at
/// login. The updater would replace the whole directory around it.
pub fn is_running() -> bool {
    env::current_exe().is_ok_and(|path| is_inside(&path))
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
    fn a_new_app_at_the_same_path_is_not_the_running_one() {
        // Arrange
        let directory = tempfile::TempDir::new().unwrap();
        let path = directory.path().join("Signage");
        fs::write(&path, "running").unwrap();
        let running = file_id(&path);
        assert!(running.is_some());
        fs::rename(&path, directory.path().join("moved")).unwrap();
        assert_eq!(file_id(&path), None);

        // Act
        fs::write(&path, "another").unwrap();

        // Assert
        assert_ne!(file_id(&path), running);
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
