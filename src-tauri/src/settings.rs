//! The settings, stored as one JSON file in the app data directory.

use std::{
    fs::{self, File, TryLockError},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::{Map, Value};
use tauri::{AppHandle, Manager};

use crate::shortcuts::DEFAULT_TOGGLE_SHORTCUT;

/// Saving takes about a millisecond, so a longer wait means that a copy hangs.
const LOCK_TIMEOUT: Duration = Duration::from_secs(1);

/// The minutes that **Open Mental Reset Mode when idle** offers. 0 is off.
const IDLE_MINUTES: [u64; 5] = [0, 5, 10, 15, 30];

/// What the Settings window edits.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub toggle_shortcut: String,
    pub show_in_menu_bar: bool,
    pub hide_app_icon: bool,
    pub start_at_login: bool,
    /// One of [`IDLE_MINUTES`]. `idle.rs` opens the start screen after this time.
    pub mental_reset_after_idle_minutes: u64,
    /// Keys this version does not know. Saving writes them back unchanged.
    #[serde(flatten)]
    unknown: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            toggle_shortcut: DEFAULT_TOGGLE_SHORTCUT.to_owned(),
            show_in_menu_bar: true,
            hide_app_icon: false,
            start_at_login: false,
            mental_reset_after_idle_minutes: 0,
            unknown: Map::new(),
        }
    }
}

impl Settings {
    /// Reads each key on its own, so one bad value never resets the others.
    ///
    /// Called by [`SettingsStore::open`] for the current file and for the file
    /// that Signage 1.x (Electron) left behind.
    fn from_json(text: &str) -> serde_json::Result<Self> {
        let mut values: Map<String, Value> = serde_json::from_str(text)?;
        let defaults = Self::default();

        let toggle_shortcut = match values.remove("toggleShortcut") {
            Some(Value::String(shortcut)) if !shortcut.trim().is_empty() => shortcut,
            _ => defaults.toggle_shortcut,
        };
        let mental_reset_after_idle_minutes = values
            .remove("mentalResetAfterIdleMinutes")
            .and_then(|value| value.as_u64())
            .filter(|minutes| IDLE_MINUTES.contains(minutes))
            .unwrap_or(defaults.mental_reset_after_idle_minutes);
        let mut read_bool = |key: &str, default: bool| {
            values
                .remove(key)
                .and_then(|value| value.as_bool())
                .unwrap_or(default)
        };

        Ok(Self {
            toggle_shortcut,
            show_in_menu_bar: read_bool("showInMenuBar", defaults.show_in_menu_bar),
            hide_app_icon: read_bool("hideAppIcon", defaults.hide_app_icon),
            start_at_login: read_bool("startAtLogin", defaults.start_at_login),
            mental_reset_after_idle_minutes,
            unknown: values,
        })
    }
}

/// Keeps the current [`Settings`] in memory and on disk.
///
/// `main.rs` opens one store at launch. Commands change it through [`Self::update`].
pub struct SettingsStore {
    path: PathBuf,
    current: Settings,
    /// A file exists that could not be read or locked. Saving could destroy it, so
    /// nothing changes until the next launch reads it again.
    is_read_only: bool,
}

impl SettingsStore {
    /// Loads the settings, or imports them on the first launch after 1.x.
    ///
    /// * `path` - File this version reads and writes.
    /// * `v1_path` - File Signage 1.x wrote. It is only ever read, so a
    ///   user who goes back to 1.x still finds their settings.
    pub fn open(path: PathBuf, v1_path: &Path) -> Self {
        let mut store = Self {
            path,
            current: Settings::default(),
            is_read_only: false,
        };

        // Another copy may import or save at this moment.
        let _lock = match store.lock() {
            Ok(lock) => lock,
            Err(error) => {
                log::warn!("Failed to lock the settings: {error}");
                // Reading is safe without the lock. Importing and saving are not.
                store.current = read(&store.path)
                    .or_else(|_| read(v1_path))
                    .unwrap_or_default();
                store.is_read_only = true;
                return store;
            }
        };

        // The new file wins as soon as it exists.
        let mut loaded = read(&store.path);
        if let Err(error) = &loaded {
            if error.kind() == ErrorKind::InvalidData {
                log::warn!("The settings file is broken: {error}");
                if let Err(error) = store.set_broken_file_aside() {
                    log::warn!("Failed to keep the broken settings: {error}");
                    store.is_read_only = true;
                    return store;
                }
                loaded = Err(ErrorKind::NotFound.into());
            }
        }
        let is_import = matches!(&loaded, Err(error) if error.kind() == ErrorKind::NotFound);
        if is_import {
            loaded = read(v1_path);
        }

        match loaded {
            Ok(settings) => {
                store.current = settings;
                // Write the import at once, so later 1.x changes cannot replace it.
                if is_import {
                    log::info!("Imported the settings of Signage 1.x");
                    if let Err(error) = store.write(&store.current) {
                        log::error!("Failed to save the imported settings: {error}");
                    }
                }
            }
            // The first launch ever, or a 1.x file that is not JSON.
            Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::InvalidData) => {}
            Err(error) => {
                log::warn!("Using default settings: {error}");
                // This error may pass, so the file must stay as it is.
                store.is_read_only = true;
            }
        }
        store
    }

    /// Returns the settings in memory. Used through [`with_store`].
    pub fn get(&self) -> &Settings {
        &self.current
    }

    /// Applies `change` to the saved settings and to the ones in memory.
    ///
    /// Another copy of Signage may have saved something else since the launch.
    /// Its change stays in the file. This copy goes on with its own values, since
    /// its shortcut and icons still follow them.
    ///
    /// # Errors
    ///
    /// Returns the file error. Memory and file then both keep the old values.
    pub fn update(&mut self, change: impl Fn(&mut Settings)) -> io::Result<()> {
        if self.is_read_only {
            return Err(io::Error::other(
                "the settings could not be read or locked at launch",
            ));
        }
        let _lock = self.lock()?;
        let mut saved = match read(&self.path) {
            Err(error) if error.kind() == ErrorKind::NotFound => self.current.clone(),
            saved => saved?,
        };
        change(&mut saved);
        self.write(&saved)?;
        change(&mut self.current);
        Ok(())
    }

    /// Makes other copies of Signage wait until the returned file is dropped.
    ///
    /// # Errors
    ///
    /// Gives up after [`LOCK_TIMEOUT`], so a copy that hangs cannot stop this one.
    fn lock(&self) -> io::Result<File> {
        self.create_directory()?;
        // No truncation, because the name may be a link to another file.
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.path.with_extension("lock"))?;
        let deadline = Instant::now() + LOCK_TIMEOUT;
        loop {
            match lock.try_lock() {
                Ok(()) => return Ok(lock),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => return Err(ErrorKind::TimedOut.into()),
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }

    fn create_directory(&self) -> io::Result<()> {
        self.path.parent().map_or(Ok(()), fs::create_dir_all)
    }

    /// Renames a file that is not JSON, so the next save does not replace it.
    fn set_broken_file_aside(&self) -> io::Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        // The time keeps an earlier broken file.
        let aside = format!("{}.broken.json", now.as_nanos());
        fs::rename(&self.path, self.path.with_extension(aside))
    }

    /// Has one name per process, so two copies never write into the same file.
    fn temporary_path(&self) -> PathBuf {
        self.path
            .with_extension(format!("{}.tmp", std::process::id()))
    }

    /// Writes a temporary file first, so a crash never leaves half a file.
    fn write(&self, settings: &Settings) -> io::Result<()> {
        self.create_directory()?;
        let temporary = self.temporary_path();
        fs::write(&temporary, serde_json::to_string_pretty(settings)?)?;
        fs::rename(&temporary, &self.path)
    }
}

/// Uses the store of the running app. Called wherever Rust needs a setting.
pub fn with_store<R>(app: &AppHandle, use_store: impl FnOnce(&mut SettingsStore) -> R) -> R {
    use_store(&mut app.state::<Mutex<SettingsStore>>().lock().unwrap())
}

/// Reads one settings file. Text that is not JSON gives [`ErrorKind::InvalidData`].
fn read(path: &Path) -> io::Result<Settings> {
    let text = fs::read_to_string(path)?;
    Settings::from_json(&text).map_err(|error| io::Error::new(ErrorKind::InvalidData, error))
}

/// protects=the user's settings across launches and the update from 1.x;
/// fails_when=a value is lost, reset or written to the 1.x file;
/// no_claim=the real Application Support directory (VM run).
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Paths of the current file and the 1.x file inside one temporary directory.
    fn paths(directory: &TempDir) -> (PathBuf, PathBuf) {
        (
            directory
                .path()
                .join("com.laststance.signage/settings.json"),
            directory.path().join("signage/settings.json"),
        )
    }

    fn write(path: &PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn first_launch_without_any_file_uses_the_defaults() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);

        // Act
        let store = SettingsStore::open(path, &v1_path);

        // Assert
        assert_eq!(store.get().toggle_shortcut, "CommandOrControl+Shift+S");
        assert!(store.get().show_in_menu_bar);
        assert!(!store.get().hide_app_icon);
        assert!(!store.get().start_at_login);
        assert_eq!(store.get().mental_reset_after_idle_minutes, 0);
    }

    #[test]
    fn updating_from_1x_keeps_every_setting() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let v1_text = r#"{
  "toggleShortcut": "F6",
  "showInMenuBar": false,
  "hideAppIcon": true,
  "startAtLogin": true
}"#;
        write(&v1_path, v1_text);

        // Act
        let store = SettingsStore::open(path.clone(), &v1_path);

        // Assert
        assert_eq!(store.get().toggle_shortcut, "F6");
        assert!(!store.get().show_in_menu_bar);
        assert!(store.get().hide_app_icon);
        assert!(store.get().start_at_login);
        assert!(path.exists());
        assert_eq!(fs::read_to_string(&v1_path).unwrap(), v1_text);
    }

    #[test]
    fn settings_saved_after_the_update_win_over_the_1x_file() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&v1_path, r#"{"toggleShortcut":"F6"}"#);
        write(&path, r#"{"toggleShortcut":"F7"}"#);

        // Act
        let store = SettingsStore::open(path, &v1_path);

        // Assert
        assert_eq!(store.get().toggle_shortcut, "F7");
    }

    #[test]
    fn a_missing_key_gets_its_default_only() {
        let settings = Settings::from_json(r#"{"hideAppIcon":true}"#).unwrap();

        assert_eq!(settings.toggle_shortcut, "CommandOrControl+Shift+S");
        assert!(settings.show_in_menu_bar);
        assert!(settings.hide_app_icon);
    }

    #[test]
    fn one_wrong_type_does_not_reset_the_other_settings() {
        let settings = Settings::from_json(
            r#"{"toggleShortcut":"F6","showInMenuBar":"yes","startAtLogin":true}"#,
        )
        .unwrap();

        assert_eq!(settings.toggle_shortcut, "F6");
        assert!(settings.show_in_menu_bar);
        assert!(settings.start_at_login);
    }

    #[test]
    fn the_idle_time_is_still_there_after_a_restart() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let mut store = SettingsStore::open(path.clone(), &v1_path);

        // Act
        store
            .update(|settings| settings.mental_reset_after_idle_minutes = 15)
            .unwrap();

        // Assert
        let restarted = SettingsStore::open(path, &v1_path);
        assert_eq!(restarted.get().mental_reset_after_idle_minutes, 15);
    }

    #[test]
    fn an_idle_time_that_settings_does_not_offer_counts_as_off() {
        for value in ["7", "-5", "5.5", "\"5\"", "true", "null"] {
            let text =
                format!(r#"{{"toggleShortcut":"F6","mentalResetAfterIdleMinutes":{value}}}"#);
            let settings = Settings::from_json(&text).unwrap();

            assert_eq!(settings.mental_reset_after_idle_minutes, 0, "{value}");
            assert_eq!(settings.toggle_shortcut, "F6", "{value}");
        }
    }

    #[test]
    fn saving_keeps_keys_this_version_does_not_know() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&path, r#"{"toggleShortcut":"F6","theme":"dark"}"#);
        let mut store = SettingsStore::open(path.clone(), &v1_path);

        // Act
        store
            .update(|settings| settings.hide_app_icon = true)
            .unwrap();

        // Assert
        let saved: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({
                "toggleShortcut": "F6",
                "showInMenuBar": true,
                "hideAppIcon": true,
                "startAtLogin": false,
                "mentalResetAfterIdleMinutes": 0,
                "theme": "dark"
            })
        );
    }

    #[test]
    fn a_broken_file_starts_the_app_with_defaults() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&path, r#"{"toggleShortcut":"F6""#);

        // Act
        let store = SettingsStore::open(path, &v1_path);

        // Assert
        assert_eq!(store.get().toggle_shortcut, "CommandOrControl+Shift+S");
        assert!(store.get().show_in_menu_bar);
        assert!(!store.get().hide_app_icon);
        assert!(!store.get().start_at_login);
    }

    /// Reads every file that was set aside, oldest first.
    fn broken_files(path: &Path) -> Vec<String> {
        let mut files: Vec<PathBuf> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().ends_with(".broken.json"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|path| fs::read_to_string(path).unwrap())
            .collect()
    }

    #[test]
    fn every_broken_file_is_kept_when_new_settings_are_saved() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);

        // Act
        for text in ["first {", "second {"] {
            write(&path, text);
            SettingsStore::open(path.clone(), &v1_path)
                .update(|settings| settings.hide_app_icon = true)
                .unwrap();
        }

        // Assert
        assert_eq!(broken_files(&path), ["first {", "second {"]);
    }

    #[test]
    fn a_file_that_breaks_while_signage_runs_is_not_overwritten() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let mut store = SettingsStore::open(path.clone(), &v1_path);
        write(&path, "edited by hand {");

        // Act
        let result = store.update(|settings| settings.hide_app_icon = true);

        // Assert
        assert!(result.is_err());
        assert!(!store.get().hide_app_icon);
        assert_eq!(fs::read_to_string(path).unwrap(), "edited by hand {");
    }

    #[test]
    fn two_running_copies_keep_each_others_settings() {
        // Arrange: many copies save at the same moment.
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let stores: Vec<_> = (0..16)
            .map(|_| SettingsStore::open(path.clone(), &v1_path))
            .collect();

        // Act
        std::thread::scope(|scope| {
            for (index, mut store) in stores.into_iter().enumerate() {
                scope.spawn(move || {
                    store
                        .update(|settings| {
                            settings.unknown.insert(index.to_string(), true.into());
                        })
                        .unwrap();
                });
            }
        });

        // Assert
        assert_eq!(read(&path).unwrap().unknown.len(), 16);
    }

    #[test]
    fn a_slow_import_does_not_undo_what_another_copy_saved() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&v1_path, r#"{"toggleShortcut":"F6"}"#);

        // Act: every copy imports and then saves its own key.
        std::thread::scope(|scope| {
            for index in 0..16 {
                let (path, v1_path) = (path.clone(), &v1_path);
                scope.spawn(move || {
                    SettingsStore::open(path, v1_path)
                        .update(|settings| {
                            settings.unknown.insert(index.to_string(), true.into());
                        })
                        .unwrap();
                });
            }
        });

        // Assert
        let saved = read(&path).unwrap();
        assert_eq!(saved.toggle_shortcut, "F6");
        assert_eq!(saved.unknown.len(), 16);
    }

    #[test]
    fn a_copy_that_hangs_does_not_stop_the_launch() {
        // Arrange: another copy holds the lock and never lets go.
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&v1_path, r#"{"toggleShortcut":"F6"}"#);
        let hanging = SettingsStore::open(path.clone(), Path::new("none")).lock();
        assert!(hanging.is_ok());

        // Act
        let mut store = SettingsStore::open(path.clone(), &v1_path);

        // Assert: it starts with the right values and writes nothing.
        assert_eq!(store.get().toggle_shortcut, "F6");
        assert!(!path.exists());
        assert!(store
            .update(|settings| settings.hide_app_icon = true)
            .is_err());
    }

    #[test]
    fn a_link_in_place_of_the_lock_file_keeps_its_target() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let target = directory.path().join("notes.txt");
        fs::write(&target, "keep me").unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, path.with_extension("lock")).unwrap();

        // Act
        SettingsStore::open(path, &v1_path)
            .update(|settings| settings.hide_app_icon = true)
            .unwrap();

        // Assert
        assert_eq!(fs::read_to_string(target).unwrap(), "keep me");
    }

    #[test]
    fn a_change_in_another_copy_does_not_change_this_ones_shortcut() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        let mut first = SettingsStore::open(path.clone(), &v1_path);
        let mut second = SettingsStore::open(path.clone(), &v1_path);
        first
            .update(|settings| settings.toggle_shortcut = "F6".to_owned())
            .unwrap();

        // Act
        second
            .update(|settings| settings.hide_app_icon = true)
            .unwrap();

        // Assert
        assert_eq!(second.get().toggle_shortcut, "CommandOrControl+Shift+S");
        let saved = read(&path).unwrap();
        assert_eq!(saved.toggle_shortcut, "F6");
        assert!(saved.hide_app_icon);
    }

    #[test]
    fn a_failed_save_keeps_the_old_setting() {
        // Arrange: a directory with the name of the temporary file blocks the save.
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&path, r#"{"toggleShortcut":"F6"}"#);
        let mut store = SettingsStore::open(path.clone(), &v1_path);
        fs::create_dir(store.temporary_path()).unwrap();

        // Act
        let result = store.update(|settings| settings.toggle_shortcut = "F7".to_owned());

        // Assert
        assert!(result.is_err());
        assert_eq!(store.get().toggle_shortcut, "F6");
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            r#"{"toggleShortcut":"F6"}"#
        );
    }

    #[test]
    fn an_unreadable_1x_file_is_imported_at_the_next_launch() {
        // Arrange: a directory in place of the file makes reading fail.
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        fs::create_dir_all(&v1_path).unwrap();
        let mut store = SettingsStore::open(path.clone(), &v1_path);
        let change = store.update(|settings| settings.hide_app_icon = true);
        assert!(change.is_err());
        assert!(!path.exists());

        // Act
        fs::remove_dir(&v1_path).unwrap();
        write(&v1_path, r#"{"toggleShortcut":"F6"}"#);
        let store = SettingsStore::open(path, &v1_path);

        // Assert
        assert_eq!(store.get().toggle_shortcut, "F6");
    }

    #[test]
    fn a_broken_1x_file_does_not_block_new_settings() {
        // Arrange
        let directory = TempDir::new().unwrap();
        let (path, v1_path) = paths(&directory);
        write(&v1_path, "{");

        // Act
        let mut store = SettingsStore::open(path, &v1_path);
        let result = store.update(|settings| settings.hide_app_icon = true);

        // Assert
        assert!(result.is_ok());
        assert!(store.get().hide_app_icon);
    }
}
