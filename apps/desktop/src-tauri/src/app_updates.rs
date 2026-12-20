#[cfg(not(target_os = "macos"))]
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use semver::Version;
#[cfg(any(target_os = "macos", test))]
use serde::Deserialize;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use tauri_plugin_store::StoreExt;
use tauri_plugin_updater::Update;
#[cfg(not(target_os = "macos"))]
use tauri_plugin_updater::UpdaterExt;

const STABLE_ENDPOINT: &str =
    "https://github.com/Dreaminko/VRCS/releases/latest/download/latest.json";
const RELEASE_PAGE_URL: &str = "https://github.com/Dreaminko/VRCS/releases/latest";
const NIGHTLY_ENDPOINT: &str =
    "https://raw.githubusercontent.com/Dreaminko/VRCS/nightly-updates/nightly.json";
const NIGHTLY_PREFERENCE: &str = "receiveNightlyUpdates";
const UPDATE_TIMEOUT: Duration = Duration::from_secs(12);
#[cfg(not(target_os = "macos"))]
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
#[cfg(not(target_os = "macos"))]
const DOWNLOAD_READ_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_os = "macos"))]
const UPDATER_PUBLIC_KEY: Option<&str> = option_env!("TAURI_UPDATER_PUBLIC_KEY");

pub(crate) struct UpdateState {
    pending: Mutex<Option<Update>>,
    busy: AtomicBool,
}

impl UpdateState {
    pub(crate) fn new() -> Self {
        Self {
            pending: Mutex::new(None),
            busy: AtomicBool::new(false),
        }
    }
}

struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BuildInfo {
    version: String,
    variant: &'static str,
    os: &'static str,
    arch: &'static str,
    package_channel: &'static str,
    updater_available: bool,
    can_install: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateMetadata {
    version: String,
    current_version: String,
    notes: Option<String>,
    published_at: Option<String>,
    channel: UpdateChannel,
    release_tag: Option<String>,
    release_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum UpdateChannel {
    Stable,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Nightly,
}

impl UpdateChannel {
    fn endpoint(self) -> &'static str {
        match self {
            Self::Stable => STABLE_ENDPOINT,
            Self::Nightly => NIGHTLY_ENDPOINT,
        }
    }

    fn matches(self, version: &Version) -> bool {
        match self {
            Self::Stable => version.pre.is_empty(),
            Self::Nightly => version
                .pre
                .as_str()
                .strip_prefix("nightly.")
                .is_some_and(|date| {
                    date.len() == 8 && date.bytes().all(|digit| digit.is_ascii_digit())
                }),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(
    tag = "event",
    content = "data",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum DownloadEvent {
    Started { content_length: Option<u64> },
    Progress { chunk_length: usize },
    Finished,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UpdateError {
    Unavailable,
    Busy,
    NoPendingUpdate,
    CheckFailed(UpdateChannel),
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    BothChecksFailed,
    PreferenceSaveFailed,
    Timeout,
    DownloadFailed,
    SignatureInvalid,
    InstallFailed,
    Failed,
}

impl Serialize for UpdateError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let code = match self {
            Self::Unavailable => "update.unavailable",
            Self::Busy => "update.busy",
            Self::NoPendingUpdate => "update.no_pending",
            Self::CheckFailed(UpdateChannel::Stable) => "update.stable_check_failed",
            Self::CheckFailed(UpdateChannel::Nightly) => "update.nightly_check_failed",
            Self::BothChecksFailed => "update.both_checks_failed",
            Self::PreferenceSaveFailed => "update.preference_save_failed",
            Self::Timeout => "update.timeout",
            Self::DownloadFailed => "update.download_failed",
            Self::SignatureInvalid => "update.signature_invalid",
            Self::InstallFailed => "update.install_failed",
            Self::Failed => "update.failed",
        };
        serializer.serialize_str(code)
    }
}

fn release_tag_for(channel: UpdateChannel, version: &str) -> Option<String> {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return None;
    }
    match channel {
        UpdateChannel::Stable => Some(trimmed.to_owned()),
        UpdateChannel::Nightly => {
            let parsed = Version::parse(trimmed).ok()?;
            let date = parsed.pre.as_str().strip_prefix("nightly.")?;
            if date.len() == 8 && date.bytes().all(|digit| digit.is_ascii_digit()) {
                Some(format!("nightly-{date}"))
            } else {
                None
            }
        }
    }
}

fn release_url_for(channel: UpdateChannel, version: &str) -> String {
    match release_tag_for(channel, version) {
        Some(tag) => format!("https://github.com/Dreaminko/VRCS/releases/tag/{tag}"),
        None => RELEASE_PAGE_URL.to_owned(),
    }
}

fn classify_install_error(error: &tauri_plugin_updater::Error) -> UpdateError {
    match error {
        tauri_plugin_updater::Error::Reqwest(reqwest_error) if reqwest_error.is_timeout() => {
            UpdateError::Timeout
        }
        tauri_plugin_updater::Error::Reqwest(_)
        | tauri_plugin_updater::Error::Network(_)
        | tauri_plugin_updater::Error::Http(_) => UpdateError::DownloadFailed,
        tauri_plugin_updater::Error::Minisign(_)
        | tauri_plugin_updater::Error::Base64(_)
        | tauri_plugin_updater::Error::SignatureUtf8(_)
        | tauri_plugin_updater::Error::SignedVersionMismatch { .. }
        | tauri_plugin_updater::Error::MissingSignedVersion
        | tauri_plugin_updater::Error::InsecureTransportProtocol => UpdateError::SignatureInvalid,
        tauri_plugin_updater::Error::Io(_)
        | tauri_plugin_updater::Error::TempDirNotOnSameMountPoint
        | tauri_plugin_updater::Error::TempDirNotFound
        | tauri_plugin_updater::Error::AuthenticationFailed
        | tauri_plugin_updater::Error::DebInstallFailed
        | tauri_plugin_updater::Error::PackageInstallFailed
        | tauri_plugin_updater::Error::InvalidUpdaterFormat
        | tauri_plugin_updater::Error::FailedToDetermineExtractPath
        | tauri_plugin_updater::Error::BinaryNotFoundInArchive => UpdateError::InstallFailed,
        _ => UpdateError::Failed,
    }
}

fn variant() -> &'static str {
    "standard"
}

#[cfg(any(not(target_os = "macos"), test))]
fn target() -> String {
    format!(
        "{}-{}-{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        variant()
    )
}

#[cfg(target_os = "linux")]
fn appimage_writable() -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Some(appimage) = std::env::var_os("APPIMAGE").filter(|path| !path.is_empty()) else {
        return false;
    };
    let writable = |path: &std::path::Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            .is_ok_and(|cstr| unsafe { libc::access(cstr.as_ptr(), libc::W_OK) == 0 })
    };
    let path = std::path::Path::new(&appimage);
    path.parent().is_some_and(writable) && writable(path)
}

#[cfg(not(target_os = "macos"))]
fn has_public_key() -> bool {
    UPDATER_PUBLIC_KEY.is_some_and(|key| !key.trim().is_empty())
}

pub(crate) fn can_install_updates() -> bool {
    #[cfg(windows)]
    {
        has_public_key()
    }
    #[cfg(target_os = "linux")]
    {
        package_channel() == "appimage" && appimage_writable() && has_public_key()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

fn updater_supported() -> bool {
    #[cfg(windows)]
    {
        true
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        package_channel() != "development"
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

pub(crate) fn updater_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        updater_supported()
    }
    #[cfg(not(target_os = "macos"))]
    {
        updater_supported() && has_public_key()
    }
}

#[cfg(not(target_os = "macos"))]
fn nightly_supported() -> bool {
    cfg!(windows)
}

#[cfg(any(target_os = "macos", test))]
fn classify_macos_bundle_channel(exe_path: &std::path::Path, debug: bool) -> &'static str {
    if debug {
        return "development";
    }
    let path = exe_path.to_string_lossy();
    if path.contains("/AppTranslocation/") {
        "translocated"
    } else if path.starts_with("/Volumes/") {
        "dmg"
    } else if path.contains(".app/Contents/MacOS/") {
        "app"
    } else {
        "manual"
    }
}

fn package_channel() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some()
            || matches!(
                tauri::utils::platform::bundle_type(),
                Some(tauri::utils::config::BundleType::AppImage)
            )
        {
            "appimage"
        } else if matches!(
            tauri::utils::platform::bundle_type(),
            Some(tauri::utils::config::BundleType::Rpm)
        ) {
            "rpm"
        } else if matches!(
            tauri::utils::platform::bundle_type(),
            Some(tauri::utils::config::BundleType::Deb)
        ) {
            "deb"
        } else if std::env::current_exe()
            .ok()
            .is_some_and(|path| path == std::path::Path::new("/usr/bin/vrcs-desktop"))
        {
            "system"
        } else if cfg!(debug_assertions) {
            "development"
        } else {
            "manual"
        }
    }
    #[cfg(target_os = "macos")]
    {
        std::env::current_exe()
            .map(|path| classify_macos_bundle_channel(&path, cfg!(debug_assertions)))
            .unwrap_or(if cfg!(debug_assertions) {
                "development"
            } else {
                "manual"
            })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        if cfg!(debug_assertions) {
            "development"
        } else if cfg!(windows) {
            "installer"
        } else {
            "manual"
        }
    }
}

fn acquire_busy(state: &UpdateState) -> Result<BusyGuard<'_>, UpdateError> {
    state
        .busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| UpdateError::Busy)?;
    Ok(BusyGuard(&state.busy))
}

pub(crate) fn register_plugin(app: &tauri::App) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !updater_supported() {
            return Ok(());
        }
        let Some(public_key) = UPDATER_PUBLIC_KEY.filter(|key| !key.trim().is_empty()) else {
            tracing::info!("application updater is disabled because no public key was configured");
            return Ok(());
        };
        app.handle().plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(public_key)
                .target(target())
                .build(),
        )
    }
}

#[tauri::command]
pub(crate) fn app_build_info(app: AppHandle) -> BuildInfo {
    BuildInfo {
        version: app.package_info().version.to_string(),
        variant: variant(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        package_channel: package_channel(),
        updater_available: updater_available(),
        can_install: can_install_updates(),
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Deserialize)]
struct ReleaseManifest {
    version: String,
    notes: Option<String>,
    pub_date: Option<String>,
}

#[cfg(any(target_os = "macos", test))]
fn evaluate_manifest_update(
    current_version: &Version,
    channel: UpdateChannel,
    manifest: ReleaseManifest,
) -> Result<Option<UpdateMetadata>, UpdateError> {
    let raw_version = manifest.version.trim();
    let normalized = raw_version.strip_prefix('v').unwrap_or(raw_version);
    let release_version = Version::parse(normalized).map_err(|error| {
        tracing::warn!(?channel, version = raw_version, %error, "invalid release manifest version");
        UpdateError::CheckFailed(channel)
    })?;
    if !channel.matches(&release_version)
        || !release_version.cmp_precedence(current_version).is_gt()
    {
        return Ok(None);
    }
    let version = release_version.to_string();
    let published_at = manifest
        .pub_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let notes = manifest.notes.filter(|value| !value.trim().is_empty());
    let release_tag = release_tag_for(channel, &version);
    let release_url = release_url_for(channel, &version);
    Ok(Some(UpdateMetadata {
        version,
        current_version: current_version.to_string(),
        notes,
        published_at,
        channel,
        release_tag,
        release_url: Some(release_url),
    }))
}

#[cfg(target_os = "macos")]
async fn check_manifest_channel(
    current_version: &Version,
    channel: UpdateChannel,
    sources: &vrcs_core::downloads::DownloadSources,
) -> Result<Option<UpdateMetadata>, UpdateError> {
    let manifest: ReleaseManifest = sources
        .fetch_json(channel.endpoint(), UPDATE_TIMEOUT)
        .await
        .map_err(|error| {
            tracing::warn!(?channel, %error, "application update manifest check failed");
            UpdateError::CheckFailed(channel)
        })?;
    evaluate_manifest_update(current_version, channel, manifest)
}

#[cfg(not(target_os = "macos"))]
async fn check_channel(
    app: &AppHandle,
    channel: UpdateChannel,
    sources: &vrcs_core::downloads::DownloadSources,
) -> Result<Option<Update>, UpdateError> {
    let urls = sources.urls(channel.endpoint()).await;
    let endpoints = urls
        .into_iter()
        .map(|url| {
            url.parse().map_err(|error| {
                tracing::error!(?channel, %url, %error, "invalid updater endpoint");
                UpdateError::CheckFailed(channel)
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let before_exit_app = app.clone();
    let result = async {
        app.updater_builder()
            .endpoints(endpoints)?
            .version_comparator(move |current, release| {
                channel.matches(&release.version)
                    && release.version.cmp_precedence(&current).is_gt()
            })
            .timeout(UPDATE_TIMEOUT)
            .configure_client(|builder| {
                builder
                    .connect_timeout(DOWNLOAD_CONNECT_TIMEOUT)
                    .read_timeout(DOWNLOAD_READ_TIMEOUT)
            })
            .on_before_exit(move || crate::prepare_for_exit(&before_exit_app))
            .build()?
            .check()
            .await
    }
    .await;

    result.map_err(|error| {
        tracing::warn!(?channel, %error, "application update check failed");
        UpdateError::CheckFailed(channel)
    })
}

#[tauri::command]
pub(crate) async fn check_for_update(
    app: AppHandle,
    state: State<'_, UpdateState>,
    core: State<'_, crate::CoreRuntime>,
    background: Option<bool>,
) -> Result<Option<UpdateMetadata>, UpdateError> {
    if !updater_available() {
        return Err(UpdateError::Unavailable);
    }
    let _busy = acquire_busy(&state)?;
    let is_background = background.unwrap_or(false);
    if !is_background {
        *state.pending.lock().map_err(|_| UpdateError::Failed)? = None;
    }
    #[cfg(target_os = "macos")]
    {
        let sources = core.download_sources();
        let metadata =
            check_manifest_channel(&app.package_info().version, UpdateChannel::Stable, &sources)
                .await?;
        *state.pending.lock().map_err(|_| UpdateError::Failed)? = None;
        Ok(metadata)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let receive_nightly = nightly_supported()
            && app
                .store("preferences.json")
                .map_err(|error| {
                    tracing::warn!(%error, "could not read update preferences");
                    UpdateError::Failed
                })?
                .get(NIGHTLY_PREFERENCE)
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
        let sources: Arc<vrcs_core::downloads::DownloadSources> = core.download_sources();

        let (stable, nightly) = if receive_nightly {
            tokio::join!(
                check_channel(&app, UpdateChannel::Stable, &sources),
                check_channel(&app, UpdateChannel::Nightly, &sources)
            )
        } else {
            (
                check_channel(&app, UpdateChannel::Stable, &sources).await,
                Ok(None),
            )
        };
        let (update, channel) = match (stable, nightly) {
            (Ok(Some(stable)), Ok(Some(nightly))) => {
                let stable_version =
                    Version::parse(&stable.version).map_err(|_| UpdateError::Failed)?;
                let nightly_version =
                    Version::parse(&nightly.version).map_err(|_| UpdateError::Failed)?;
                if nightly_version.cmp_precedence(&stable_version).is_gt() {
                    (nightly, UpdateChannel::Nightly)
                } else {
                    (stable, UpdateChannel::Stable)
                }
            }
            (Ok(Some(stable)), _) => (stable, UpdateChannel::Stable),
            (_, Ok(Some(nightly))) => (nightly, UpdateChannel::Nightly),
            (Ok(None), Ok(None)) => {
                *state.pending.lock().map_err(|_| UpdateError::Failed)? = None;
                return Ok(None);
            }
            (Err(_), Err(_)) => return Err(UpdateError::BothChecksFailed),
            (Err(error), _) | (_, Err(error)) => return Err(error),
        };
        let published_at = update
            .raw_json
            .get("pub_date")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let release_tag = release_tag_for(channel, &update.version);
        let release_url = release_url_for(channel, &update.version);
        let metadata = UpdateMetadata {
            version: update.version.clone(),
            current_version: update.current_version.clone(),
            notes: update.body.clone(),
            published_at,
            channel,
            release_tag,
            release_url: Some(release_url),
        };
        *state.pending.lock().map_err(|_| UpdateError::Failed)? =
            can_install_updates().then_some(update);
        Ok(Some(metadata))
    }
}

#[tauri::command]
pub(crate) fn set_receive_nightly_updates(
    app: AppHandle,
    state: State<'_, UpdateState>,
    enabled: bool,
) -> Result<(), UpdateError> {
    let _busy = acquire_busy(&state)?;
    let mut pending = state.pending.lock().map_err(|_| UpdateError::Failed)?;
    let store = app.store("preferences.json").map_err(|error| {
        tracing::warn!(%error, "could not load update preferences");
        UpdateError::PreferenceSaveFailed
    })?;
    let previous = store.get(NIGHTLY_PREFERENCE);
    store.set(NIGHTLY_PREFERENCE, enabled);
    if let Err(error) = store.save() {
        if let Some(value) = previous {
            store.set(NIGHTLY_PREFERENCE, value);
        } else {
            store.delete(NIGHTLY_PREFERENCE);
        }
        tracing::warn!(%error, "could not save Nightly update preference");
        return Err(UpdateError::PreferenceSaveFailed);
    }
    *pending = None;
    Ok(())
}

#[tauri::command]
pub(crate) async fn download_and_install_update(
    app: AppHandle,
    state: State<'_, UpdateState>,
    core: State<'_, crate::CoreRuntime>,
    version: String,
    on_event: Channel<DownloadEvent>,
) -> Result<(), UpdateError> {
    if !can_install_updates() {
        return Err(UpdateError::Unavailable);
    }
    let _busy = acquire_busy(&state)?;
    let update = state
        .pending
        .lock()
        .map_err(|_| UpdateError::Failed)?
        .take_if(|update| update.version == version)
        .ok_or(UpdateError::NoPendingUpdate)?;

    let sources = core.download_sources();
    let candidate_urls = sources.urls(update.download_url.as_str()).await;
    let mut downloaded_bytes = None;
    let mut last_error = None;
    for url in candidate_urls {
        let Ok(parsed_url) = url.parse() else {
            continue;
        };
        let mut candidate = update.clone();
        candidate.download_url = parsed_url;
        let started = AtomicBool::new(false);
        match candidate
            .download(
                |chunk_length, content_length| {
                    if !started.swap(true, Ordering::AcqRel) {
                        let _ = on_event.send(DownloadEvent::Started { content_length });
                    }
                    let _ = on_event.send(DownloadEvent::Progress { chunk_length });
                },
                || {},
            )
            .await
        {
            Ok(bytes) => {
                let _ = on_event.send(DownloadEvent::Finished);
                downloaded_bytes = Some(bytes);
                break;
            }
            Err(error) => {
                tracing::warn!(%error, "application update download source failed");
                last_error = Some(error);
            }
        }
    }

    let install_result = match downloaded_bytes {
        Some(bytes) => update.install(bytes),
        None => Err(last_error.unwrap_or_else(|| {
            tauri_plugin_updater::Error::Network("No update download source succeeded".into())
        })),
    };
    if let Err(error) = install_result {
        tracing::error!(%error, "application update installation failed");
        if let Ok(mut pending) = state.pending.lock()
            && pending.is_none()
        {
            *pending = Some(update);
        }
        return Err(classify_install_error(&error));
    }
    #[cfg(target_os = "linux")]
    {
        let restart_app = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            crate::prepare_for_exit(&restart_app);
            restart_app.restart();
        })
        .await;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        DownloadEvent, ReleaseManifest, UpdateChannel, UpdateError, classify_install_error,
        classify_macos_bundle_channel, evaluate_manifest_update, release_tag_for, release_url_for,
        target, variant,
    };
    use semver::Version;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn macos_bundle_channel_detects_translocation_dmg_and_app_installs() {
        assert_eq!(
            classify_macos_bundle_channel(
                Path::new("/Applications/VRCS.app/Contents/MacOS/vrcs-desktop"),
                true
            ),
            "development"
        );
        for non_dev_path in [
            "/Applications/VRCS.app/Contents/MacOS/vrcs-desktop",
            "/Volumes/VRCS 0.5.5/VRCS.app/Contents/MacOS/vrcs-desktop",
            "/private/var/folders/ab/cd/T/AppTranslocation/1234/d/VRCS.app/Contents/MacOS/vrcs-desktop",
            "/usr/local/bin/vrcs-desktop",
        ] {
            assert_ne!(
                classify_macos_bundle_channel(Path::new(non_dev_path), false),
                "development"
            );
        }
        assert_eq!(
            classify_macos_bundle_channel(
                Path::new("/Applications/VRCS.app/Contents/MacOS/vrcs-desktop"),
                false
            ),
            "app"
        );
        assert_eq!(
            classify_macos_bundle_channel(
                Path::new("/Volumes/VRCS 0.5.5/VRCS.app/Contents/MacOS/vrcs-desktop"),
                false
            ),
            "dmg"
        );
        assert_eq!(
            classify_macos_bundle_channel(
                Path::new(
                    "/private/var/folders/ab/cd/T/AppTranslocation/1234/d/VRCS.app/Contents/MacOS/vrcs-desktop"
                ),
                false
            ),
            "translocated"
        );
        assert_eq!(
            classify_macos_bundle_channel(Path::new("/usr/local/bin/vrcs-desktop"), false),
            "manual"
        );
    }

    #[test]
    fn evaluate_manifest_update_handles_newer_equal_older_prerelease_and_invalid_versions() {
        let current = Version::parse("0.5.6").unwrap();

        let newer = evaluate_manifest_update(
            &current,
            UpdateChannel::Stable,
            ReleaseManifest {
                version: " v0.5.7 ".into(),
                notes: Some("### Fixes\n- macOS update check.".into()),
                pub_date: Some(" 2026-12-20T10:00:00Z ".into()),
            },
        )
        .unwrap()
        .expect("newer stable release should be reported");
        assert_eq!(newer.version, "0.5.7");
        assert_eq!(newer.current_version, "0.5.6");
        assert_eq!(
            newer.notes.as_deref(),
            Some("### Fixes\n- macOS update check.")
        );
        assert_eq!(newer.published_at.as_deref(), Some("2026-12-20T10:00:00Z"));
        assert_eq!(newer.channel, UpdateChannel::Stable);
        assert_eq!(newer.release_tag.as_deref(), Some("0.5.7"));
        assert_eq!(
            newer.release_url.as_deref(),
            Some("https://github.com/Dreaminko/VRCS/releases/tag/0.5.7")
        );

        let empty_notes = evaluate_manifest_update(
            &current,
            UpdateChannel::Stable,
            ReleaseManifest {
                version: "0.5.8".into(),
                notes: Some("   ".into()),
                pub_date: Some(" ".into()),
            },
        )
        .unwrap()
        .expect("newer release with blank metadata should still be reported");
        assert_eq!(empty_notes.notes, None);
        assert_eq!(empty_notes.published_at, None);

        for skip_version in ["0.5.6", "0.5.5", "0.5.7-nightly.20261220", "0.5.7-beta.1"] {
            assert!(
                evaluate_manifest_update(
                    &current,
                    UpdateChannel::Stable,
                    ReleaseManifest {
                        version: skip_version.into(),
                        notes: None,
                        pub_date: None,
                    },
                )
                .unwrap()
                .is_none(),
                "expected {skip_version} to be ignored on stable channel"
            );
        }

        assert_eq!(
            evaluate_manifest_update(
                &current,
                UpdateChannel::Stable,
                ReleaseManifest {
                    version: "not-a-semver".into(),
                    notes: None,
                    pub_date: None,
                },
            )
            .err(),
            Some(UpdateError::CheckFailed(UpdateChannel::Stable))
        );
    }

    #[test]
    fn download_events_match_the_frontend_contract() {
        assert_eq!(
            serde_json::to_value(DownloadEvent::Started {
                content_length: Some(512),
            })
            .unwrap(),
            json!({ "event": "started", "data": { "contentLength": 512 } })
        );
        assert_eq!(
            serde_json::to_value(DownloadEvent::Progress { chunk_length: 128 }).unwrap(),
            json!({ "event": "progress", "data": { "chunkLength": 128 } })
        );
    }

    #[test]
    fn updater_target_matches_build_variant() {
        assert_eq!(variant(), "standard");
        assert_eq!(
            target(),
            format!(
                "{}-{}-standard",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        );
    }

    #[test]
    fn release_tag_and_url_match_channel() {
        assert_eq!(
            release_tag_for(UpdateChannel::Stable, "0.4.1").as_deref(),
            Some("0.4.1")
        );
        assert_eq!(
            release_url_for(UpdateChannel::Stable, "0.4.1"),
            "https://github.com/Dreaminko/VRCS/releases/tag/0.4.1"
        );
        assert_eq!(
            release_tag_for(UpdateChannel::Nightly, "0.4.1-nightly.20261124").as_deref(),
            Some("nightly-20261124")
        );
        assert_eq!(
            release_url_for(UpdateChannel::Nightly, "0.4.1-nightly.20261124"),
            "https://github.com/Dreaminko/VRCS/releases/tag/nightly-20261124"
        );
        assert_eq!(
            release_tag_for(UpdateChannel::Nightly, "0.4.1-beta.1"),
            None
        );
    }

    #[test]
    fn update_channel_matches_versions_strictly() {
        assert!(UpdateChannel::Stable.matches(&Version::parse("0.4.1").unwrap()));
        assert!(!UpdateChannel::Stable.matches(&Version::parse("0.4.1-nightly.20261124").unwrap()));
        assert!(UpdateChannel::Nightly.matches(&Version::parse("0.4.1-nightly.20261124").unwrap()));
        assert!(!UpdateChannel::Nightly.matches(&Version::parse("0.4.1").unwrap()));
        assert!(!UpdateChannel::Nightly.matches(&Version::parse("0.4.1-nightly.202611").unwrap()));
    }

    #[test]
    fn update_error_serializes_expected_codes() {
        assert_eq!(
            serde_json::to_value(UpdateError::Timeout).unwrap(),
            json!("update.timeout")
        );
        assert_eq!(
            serde_json::to_value(UpdateError::DownloadFailed).unwrap(),
            json!("update.download_failed")
        );
        assert_eq!(
            serde_json::to_value(UpdateError::SignatureInvalid).unwrap(),
            json!("update.signature_invalid")
        );
        assert_eq!(
            serde_json::to_value(UpdateError::InstallFailed).unwrap(),
            json!("update.install_failed")
        );
    }

    #[test]
    fn classify_install_error_maps_error_categories() {
        assert_eq!(
            classify_install_error(&tauri_plugin_updater::Error::Network("reset".into())),
            UpdateError::DownloadFailed
        );
        assert_eq!(
            classify_install_error(&tauri_plugin_updater::Error::SignatureUtf8(
                "bad sig".into()
            )),
            UpdateError::SignatureInvalid
        );
        assert_eq!(
            classify_install_error(&tauri_plugin_updater::Error::SignedVersionMismatch {
                signed: "1.0.0".into(),
                announced: "2.0.0".into(),
            }),
            UpdateError::SignatureInvalid
        );
        assert_eq!(
            classify_install_error(&tauri_plugin_updater::Error::MissingSignedVersion),
            UpdateError::SignatureInvalid
        );
        assert_eq!(
            classify_install_error(&tauri_plugin_updater::Error::Io(std::io::Error::other(
                "disk full"
            ))),
            UpdateError::InstallFailed
        );
    }
}
