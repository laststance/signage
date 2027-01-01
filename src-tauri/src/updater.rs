//! Finds, downloads and installs new versions from GitHub Releases.
//!
//! `app/components/ui/update-banner.tsx` shows the events this module sends.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{
    window::{ProgressBarState, ProgressBarStatus},
    AppHandle, Emitter, Manager,
};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{
    app_bundle,
    events::send,
    windows::{MAIN_WINDOW, SETTINGS_WINDOW},
};

const FIRST_CHECK_DELAY: Duration = Duration::from_secs(5);
const CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Limits for requests that hang. Without them, no later check would run.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// A verified archive that waits for a restart.
pub struct Download {
    update: Update,
    archive: Vec<u8>,
}

/// Tracks the one running check and the one finished download.
///
/// Generic, so tests need no real [`Update`].
pub struct UpdateState<T> {
    busy: bool,
    status: Status,
    ready: Option<(String, T)>,
}

impl<T> Default for UpdateState<T> {
    fn default() -> Self {
        Self {
            busy: false,
            status: Status::Idle,
            ready: None,
        }
    }
}

impl<T> UpdateState<T> {
    /// Claims the single check slot. `false` means a check already runs.
    fn begin(&mut self) -> bool {
        !std::mem::replace(&mut self.busy, true)
    }

    fn finish(&mut self) {
        self.busy = false;
    }

    /// Whether the release `latest` is already downloaded.
    ///
    /// Drops any other one. It is gone or replaced, so quitting must not install
    /// it, even when the download of `latest` fails.
    fn keep_only(&mut self, latest: Option<&str>) -> bool {
        self.ready
            .take_if(|(ready, _)| Some(ready.as_str()) != latest);
        self.ready.is_some()
    }

    fn set_ready(&mut self, release: String, download: T) {
        self.ready = Some((release, download));
    }

    /// Hands out the download once, so it never installs twice.
    fn take_ready(&mut self) -> Option<T> {
        self.ready.take().map(|(_, download)| download)
    }
}

pub type SharedState = Mutex<UpdateState<Download>>;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    release_date: Option<String>,
    release_notes: Option<String>,
}

impl From<&Update> for UpdateInfo {
    fn from(update: &Update) -> Self {
        Self {
            version: update.version.clone(),
            // The text from latest.json, so the date stays ISO 8601.
            release_date: update.raw_json["pub_date"].as_str().map(str::to_owned),
            release_notes: update.body.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    percent: f64,
    bytes_per_second: f64,
    transferred: u64,
    total: u64,
}

impl UpdateProgress {
    /// `total` is 0 when the server sends no length. The percentage is then 0.
    fn new(transferred: u64, total: u64, elapsed: Duration) -> Self {
        let percent = if total == 0 {
            0.0
        } else {
            transferred as f64 / total as f64 * 100.0
        };
        Self {
            percent: percent.min(100.0),
            bytes_per_second: transferred as f64 / elapsed.as_secs_f64().max(0.001),
            transferred,
            total,
        }
    }
}

/// Settings may open halfway through a background download.
#[derive(Clone, Default, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available {
        version: String,
    },
    Downloading {
        percent: Option<f64>,
    },
    Ready {
        version: String,
    },
    Error {
        message: String,
    },
}

pub fn status(app: &AppHandle) -> Status {
    state(app, |state| state.status.clone())
}

fn report(app: &AppHandle, status: Status) {
    state(app, |state| state.status = status.clone());
    if let Err(error) = app.emit_to(SETTINGS_WINDOW, "update-status", status) {
        log::warn!("Failed to notify Settings: {error}");
    }
}

fn failed(app: &AppHandle, message: String) {
    report(
        app,
        Status::Error {
            message: message.clone(),
        },
    );
    send(app, "update-error", message);
}

/// Starts the update checks. `main.rs` calls this once at launch.
///
/// Development builds skip them, so a test build does not replace itself.
pub fn start(app: &AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_DELAY).await;
        loop {
            check(&app, true).await;
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

/// Checks now without blocking the menu that asked for it.
pub fn check_in_background(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { check(&app, true).await });
}

/// Checks for a new version. Settings can defer the download.
///
/// Called every 4 hours, by **Check for Updates…** and by **Retry** in the
/// update banner. Does nothing while another check or download runs.
pub async fn check(app: &AppHandle, download: bool) {
    if !app_bundle::is_running() {
        report(
            app,
            Status::Error {
                message: "Open the installed Signage app to check for updates.".into(),
            },
        );
        return;
    }
    if !state(app, UpdateState::begin) {
        log::info!("An update check already runs");
        return;
    }
    report(app, Status::Checking);
    // A preview in Settings must also clear a previous error in the banner.
    send(app, "update-checking", ());
    if let Err(error) = check_release(app, download).await {
        log::error!("Update failed: {error}");
        failed(app, error.to_string());
    }
    show_dock_progress(app, None);
    state(app, UpdateState::finish);
}

async fn check_release(app: &AppHandle, auto_download: bool) -> tauri_plugin_updater::Result<()> {
    let updater = app.updater_builder().timeout(CHECK_TIMEOUT).build()?;
    let found = updater.check().await.inspect_err(|error| {
        // The release and its manifest are gone. A network error says nothing.
        if matches!(error, tauri_plugin_updater::Error::ReleaseNotFound) {
            state(app, |state| state.keep_only(None));
        }
    })?;
    let Some(mut update) = found else {
        log::info!("No update available");
        state(app, |state| state.keep_only(None));
        report(app, Status::Current);
        send(app, "update-not-available", ());
        return Ok(());
    };

    let info = UpdateInfo::from(&update);
    log::info!("Update available: {}", info.version);

    // The signature tells apart two archives of the same version.
    let release = format!("{} {}", update.version, update.signature);
    // The same release may be waiting since the last check.
    if !state(app, |state| state.keep_only(Some(&release))) {
        if !auto_download {
            report(
                app,
                Status::Available {
                    version: info.version,
                },
            );
            return Ok(());
        }
        report(app, Status::Downloading { percent: None });
        send(app, "update-available", info.clone());
        update.timeout = Some(DOWNLOAD_TIMEOUT);
        let archive = download(app, &update).await?;
        log::info!("Update downloaded: {}", info.version);
        state(app, |state| {
            state.set_ready(release, Download { update, archive });
        });
    }
    report(
        app,
        Status::Ready {
            version: info.version.clone(),
        },
    );
    send(app, "update-downloaded", info);
    Ok(())
}

async fn download(app: &AppHandle, update: &Update) -> tauri_plugin_updater::Result<Vec<u8>> {
    let started = Instant::now();
    let mut last_sent = None::<Instant>;
    let mut transferred = 0;
    update
        .download(
            |chunk, total| {
                transferred += chunk as u64;
                // Chunks arrive far more often than the banner can show them.
                if last_sent.is_some_and(|sent| sent.elapsed() < PROGRESS_INTERVAL) {
                    return;
                }
                last_sent = Some(Instant::now());
                let progress =
                    UpdateProgress::new(transferred, total.unwrap_or(0), started.elapsed());
                show_dock_progress(app, Some(progress.percent));
                report(
                    app,
                    Status::Downloading {
                        percent: (progress.total > 0).then_some(progress.percent),
                    },
                );
                send(app, "update-progress", progress);
            },
            || {},
        )
        .await
}

/// Installs the waiting update and starts the new version.
///
/// Called by **Restart** in the update banner through `install_update`.
pub async fn install_and_restart(app: AppHandle) {
    let handle = app.clone();
    // Unpacking blocks, so it must stay off the async threads.
    let installed = tauri::async_runtime::spawn_blocking(move || install_ready(&handle)).await;
    if matches!(installed, Ok(true)) {
        app.restart();
    }
}

/// Installs the waiting update while the app quits, without a restart.
///
/// `main.rs` calls this when the app exits. After [`install_and_restart`]
/// nothing is left to install.
///
/// A quit, logout or shutdown must not ask for a password. An update that needs
/// one is dropped here. The check after the next launch finds it again, and
/// **Restart** in the update banner asks.
pub fn install_on_exit(app: &AppHandle) {
    let is_waiting = state(app, |state| state.ready.is_some());
    if is_waiting && app_bundle::needs_administrator() {
        log::info!("Update not installed on quit: it needs an administrator");
        return;
    }
    install_ready(app);
}

/// Returns whether a new version is now in place.
fn install_ready(app: &AppHandle) -> bool {
    let Some(download) = state(app, UpdateState::take_ready) else {
        return false;
    };
    // The installer replaces whatever is at the path Signage started from.
    if !app_bundle::is_unchanged() {
        let message = "Signage was moved or replaced. Quit it and open it again.";
        log::warn!("{message}");
        failed(app, message.into());
        return false;
    }
    log::info!("Installing {}", download.update.version);
    match download.update.install(&download.archive) {
        Ok(()) => true,
        Err(error) => {
            log::error!("Failed to install the update: {error}");
            failed(app, error.to_string());
            false
        }
    }
}

fn state<R>(app: &AppHandle, use_state: impl FnOnce(&mut UpdateState<Download>) -> R) -> R {
    use_state(&mut app.state::<SharedState>().lock().unwrap())
}

/// Shows the download on the Dock icon. `None` removes the bar.
fn show_dock_progress(app: &AppHandle, percent: Option<f64>) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    let result = window.set_progress_bar(ProgressBarState {
        status: Some(if percent.is_some() {
            ProgressBarStatus::Normal
        } else {
            ProgressBarStatus::None
        }),
        progress: percent.map(|percent| percent as u64),
    });
    if let Err(error) = result {
        log::warn!("Failed to update the Dock progress: {error}");
    }
}

/// protects=which archive installs and when; fails_when=a withdrawn, unfinished or
/// already installed update installs; no_claim=network, signatures and the file swap
/// (tauri-plugin-updater and the VM run).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_check_is_skipped_while_one_runs() {
        let mut state = UpdateState::<()>::default();

        assert!(state.begin());
        assert!(!state.begin());
        state.finish();
        assert!(state.begin());
    }

    #[test]
    fn the_same_archive_downloads_only_once() {
        let mut state = UpdateState::default();
        state.set_ready("2.1.0 A".to_owned(), "archive");

        assert!(state.keep_only(Some("2.1.0 A")));
        assert_eq!(state.take_ready(), Some("archive"));
    }

    #[test]
    fn nothing_installs_before_the_download_is_done() {
        let mut state = UpdateState::<&str>::default();
        state.begin();

        assert_eq!(state.take_ready(), None);
    }

    #[test]
    fn restart_and_quit_do_not_install_twice() {
        let mut state = UpdateState::default();
        state.set_ready("2.1.0".to_owned(), "archive");

        assert_eq!(state.take_ready(), Some("archive"));
        assert_eq!(state.take_ready(), None);
    }

    #[test]
    fn a_withdrawn_release_does_not_install_on_quit() {
        // No newer release, another version, and another archive of 2.1.0.
        for latest in [None, Some("2.0.1 B"), Some("2.1.0 C")] {
            let mut state = UpdateState::default();
            state.set_ready("2.1.0 A".to_owned(), "archive");

            assert!(!state.keep_only(latest), "{latest:?}");
            assert_eq!(state.take_ready(), None, "{latest:?}");
        }
    }

    #[test]
    fn the_banner_gets_the_download_percentage() {
        let progress = UpdateProgress::new(5_000_000, 7_500_000, Duration::from_secs(5));

        assert_eq!(progress.percent.round(), 67.0);
        assert_eq!(progress.bytes_per_second, 1_000_000.0);
    }

    #[test]
    fn a_download_without_a_length_shows_zero_percent() {
        let progress = UpdateProgress::new(5_000_000, 0, Duration::ZERO);

        assert_eq!(progress.percent, 0.0);
        assert!(progress.bytes_per_second.is_finite());
    }
}
