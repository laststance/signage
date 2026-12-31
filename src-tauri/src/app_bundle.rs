//! Facts about the app this process runs from.

use std::{
    env,
    ffi::{c_char, c_int, CString},
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    sync::OnceLock,
};

/// Device and inode of the executable at launch.
static LAUNCHED_FILE: OnceLock<Option<(u64, u64)>> = OnceLock::new();

/// `_DELETE_OK` in `sys/unistd.h`: move the item out of its directory.
const DELETE: c_int = 1 << 12;
/// `_APPEND_OK` in `sys/unistd.h`: put another directory into this one.
const ADD_SUBDIRECTORY: c_int = 1 << 13;

extern "C" {
    /// `access(2)`. Only asks the kernel, never changes a file.
    fn access(path: *const c_char, mode: c_int) -> c_int;
}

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

/// Whether macOS would ask for an administrator password to replace this app.
///
/// The updater asks before it installs during a quit, because a quit must not
/// show a password dialog.
pub fn needs_administrator() -> bool {
    env::current_exe().is_ok_and(|executable| {
        // Signage.app/Contents/MacOS/Signage
        let bundle = executable.ancestors().nth(3);
        bundle.is_some_and(is_locked)
    })
}

/// Whether the user may not swap `bundle` with an app from another directory.
///
/// `tauri-plugin-updater` does that swap with a rename. It asks for the password
/// when the rename fails with `PermissionDenied`. These are the rights the kernel
/// wants for the rename. The bundle needs `ADD_SUBDIRECTORY` too, because its
/// `..` changes. So an app that another admin owns is locked, even in a directory
/// the user may write to.
fn is_locked(bundle: &Path) -> bool {
    is_denied(bundle, DELETE | ADD_SUBDIRECTORY)
        || bundle
            .parent()
            .is_some_and(|directory| is_denied(directory, ADD_SUBDIRECTORY))
}

/// Whether the user lacks one of `rights` on `path`.
///
/// Other errors, such as a read-only disk, are `false`: the install then fails
/// without a password dialog.
fn is_denied(path: &Path, rights: c_int) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` ends with NUL and outlives the call, which only reads it.
    let result = unsafe { access(path.as_ptr(), rights) };
    result != 0 && io::Error::last_os_error().kind() == io::ErrorKind::PermissionDenied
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

/// protects=files next to a plain binary, and a quit without a password dialog;
/// fails_when=the updater may run outside an app, or the check and a real swap
/// disagree; no_claim=the updater's own path logic, and the dialog itself.
#[cfg(test)]
mod tests {
    use std::{path::PathBuf, process::Command};

    use tempfile::TempDir;

    use super::*;

    extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> c_int;
    }

    /// Makes `Applications/Signage.app` and, in another directory, the new version.
    fn installed_app() -> (TempDir, PathBuf, PathBuf) {
        let root = TempDir::new().unwrap();
        let bundle = root.path().join("Applications/Signage.app");
        let new_version = root.path().join("tmp/new_version");
        fs::create_dir_all(bundle.join("Contents")).unwrap();
        fs::create_dir_all(new_version.join("Contents")).unwrap();
        (root, bundle, new_version)
    }

    /// Does the swap of `tauri-plugin-updater`, which asks for the password when
    /// this returns `PermissionDenied`.
    fn swap(bundle: &Path, new_version: &Path) -> io::Result<()> {
        const RENAME_SWAP: u32 = 2;
        let from = CString::new(new_version.as_os_str().as_bytes()).unwrap();
        let to = CString::new(bundle.as_os_str().as_bytes()).unwrap();
        // SAFETY: both strings end with NUL and outlive the call.
        match unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_SWAP) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn run(command: &[&str], path: &Path) {
        let status = Command::new(command[0])
            .args(&command[1..])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success(), "{command:?}");
    }

    #[test]
    fn an_update_of_a_writable_app_needs_no_administrator() {
        // Arrange
        let (_root, bundle, new_version) = installed_app();

        // Act
        let is_locked = is_locked(&bundle);

        // Assert
        assert!(!is_locked);
        let names: Vec<_> = fs::read_dir(bundle.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["Signage.app"], "the check left a file behind");
        swap(&bundle, &new_version).unwrap();
    }

    #[test]
    fn an_app_that_the_user_may_not_replace_needs_an_administrator() {
        const APP: &str = "Applications/Signage.app";
        const DIRECTORY: &str = "Applications";
        // What is locked, how, and whether it stops root too.
        let cases: [(&str, &[&str], bool); 6] = [
            // Another admin owns the app, and the user may write to the directory.
            (APP, &["chmod", "555"], false),
            (DIRECTORY, &["chmod", "555"], false),
            (APP, &["chmod", "+a", "everyone deny delete"], false),
            (
                DIRECTORY,
                &["chmod", "+a", "everyone deny add_subdirectory"],
                false,
            ),
            (APP, &["chflags", "uchg"], true),
            (DIRECTORY, &["chflags", "uchg"], true),
        ];
        for (locked, lock, stops_root) in cases {
            // Arrange
            let (root, bundle, new_version) = installed_app();
            let is_root = fs::metadata(root.path()).unwrap().uid() == 0;
            run(lock, &root.path().join(locked));

            // Act
            let is_locked = is_locked(&bundle);
            let swapped = swap(&bundle, &new_version);

            // Without this, the temporary directory would stay.
            run(&["chflags", "-R", "nouchg"], root.path());
            run(&["chmod", "-R", "-N"], root.path());
            run(&["chmod", "-R", "755"], root.path());

            // Assert
            let is_refused =
                swapped.is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied);
            assert_eq!(is_refused, stops_root || !is_root, "{lock:?} {locked}");
            assert_eq!(is_locked, is_refused, "{lock:?} {locked}");
        }
    }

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
