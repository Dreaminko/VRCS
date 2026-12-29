use std::path::Path;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use tokio::sync::{Mutex, watch};

use crate::config::ModelDownloadSource;

// Revisions belong to each hosting service. Keep these mappings pinned to the
// exact assets verified by the model manifests; never rewrite arbitrary URLs.
const MIRRORS: [(&str, &str); 9] = [
    (
        "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/928ab958557df9aa2ef1c93e0e83c7ad0933fae2/Qwen3-ASR-0.6B-Q8_0.gguf",
        "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-0.6B-GGUF/repo?Revision=86222636b790fae434fb24c03c46fc817dfb27b2&FilePath=Qwen3-ASR-0.6B-Q8_0.gguf",
    ),
    (
        "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/928ab958557df9aa2ef1c93e0e83c7ad0933fae2/mmproj-Qwen3-ASR-0.6B-Q8_0.gguf",
        "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-0.6B-GGUF/repo?Revision=86222636b790fae434fb24c03c46fc817dfb27b2&FilePath=mmproj-Qwen3-ASR-0.6B-Q8_0.gguf",
    ),
    (
        "https://huggingface.co/ggml-org/Qwen3-ASR-1.7B-GGUF/resolve/36a678687ba7d07a74ca70ccb0e36902e005fb80/Qwen3-ASR-1.7B-Q8_0.gguf",
        "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-1.7B-GGUF/repo?Revision=fd6f16ded582f5b0789ef4aea7401707ce49746b&FilePath=Qwen3-ASR-1.7B-Q8_0.gguf",
    ),
    (
        "https://huggingface.co/ggml-org/Qwen3-ASR-1.7B-GGUF/resolve/36a678687ba7d07a74ca70ccb0e36902e005fb80/mmproj-Qwen3-ASR-1.7B-Q8_0.gguf",
        "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-1.7B-GGUF/repo?Revision=fd6f16ded582f5b0789ef4aea7401707ce49746b&FilePath=mmproj-Qwen3-ASR-1.7B-Q8_0.gguf",
    ),
    (
        "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx",
        "https://modelscope.cn/api/v1/models/PaddlePaddle/PP-OCRv6_small_det_onnx/repo?Revision=37b02eded8dbca659f8ee5d51f822ea1ebd9bcba&FilePath=inference.onnx",
    ),
    (
        "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx",
        "https://modelscope.cn/api/v1/models/PaddlePaddle/PP-OCRv6_small_rec_onnx/repo?Revision=ba215b1cc49d9ed4459d161b96778e8643fe0c1f&FilePath=inference.onnx",
    ),
    (
        "https://huggingface.co/pipecat-ai/smart-turn-v3/resolve/f766f81d3cfdf7737ac64aad813d91bbfd56bf93/smart-turn-v3.2-cpu.onnx",
        "https://modelscope.cn/api/v1/models/pipecat-ai/smart-turn-v3/repo?Revision=dd6b4b37fa45d30a8d0d56735a1727c96c11711e&FilePath=smart-turn-v3.2-cpu.onnx",
    ),
    (
        "https://huggingface.co/pfnet/plamo-3-translate-0.8b-GGUF/resolve/7de4409f84a9d70e3a5e87b81e84883d49f77b58/plamo-3-translate-0.8b-Q4_K_M.gguf",
        "https://modelscope.cn/api/v1/models/pfnet/plamo-3-translate-0.8b-GGUF/repo?Revision=5c240395be9b0f3a1c34ee8db7348e53e696b6a4&FilePath=plamo-3-translate-0.8b-Q4_K_M.gguf",
    ),
    (
        "https://huggingface.co/pfnet/plamo-3-translate-0.8b-GGUF/resolve/7de4409f84a9d70e3a5e87b81e84883d49f77b58/LICENSE/en",
        "https://modelscope.cn/api/v1/models/pfnet/plamo-3-translate-0.8b-GGUF/repo?Revision=5c240395be9b0f3a1c34ee8db7348e53e696b6a4&FilePath=LICENSE/en",
    ),
];

const GITHUB_RAW_REPOS: [&str; 3] = [
    "snakers4/silero-vad",
    "PaddlePaddle/PaddleOCR",
    "ggml-org/llama.cpp",
];
const GITHUB_RELEASE_PREFIXES: [&str; 2] = [
    "https://github.com/ggml-org/llama.cpp/releases/download/",
    "https://github.com/Dreaminko/VRCS/releases/",
];
const GITHUB_NIGHTLY_URL: &str =
    "https://raw.githubusercontent.com/Dreaminko/VRCS/nightly-updates/nightly.json";
const GITHUB_PROXIES: [&str; 4] = [
    "https://edgeone.gh-proxy.org/",
    "https://hk.gh-proxy.org/",
    "https://githubproxy.cc/",
    "https://gh.ddlc.top/",
];
const PYPI_OFFICIAL_PREFIX: &str = "https://files.pythonhosted.org/packages/";
pub(crate) const SUDACHIDICT_CORE_WHEEL_URL: &str = "https://files.pythonhosted.org/packages/3d/6a/9dddc36e33ff7f86e394315a77b90d0f41bfd161e011d77a8397662d53e0/sudachidict_core-20261015-py3-none-any.whl";
const PYPI_MIRRORS: [&str; 5] = [
    "https://pypi.tuna.tsinghua.edu.cn/packages/",
    "https://mirrors.aliyun.com/pypi/packages/",
    "https://pypi.mirrors.ustc.edu.cn/packages/",
    "https://mirrors.cloud.tencent.com/pypi/packages/",
    "https://repo.huaweicloud.com/repository/pypi/packages/",
];

fn github_probe_official() -> &'static str {
    crate::asr::llama_runtime_probe_url()
}

fn github_probe_mirror() -> String {
    format!("{}{}", GITHUB_PROXIES[0], github_probe_official())
}

fn pypi_probe_official() -> &'static str {
    crate::ort_runtime::probe_wheel_url()
}

fn pypi_probe_mirror() -> String {
    let official = pypi_probe_official();
    official
        .strip_prefix(PYPI_OFFICIAL_PREFIX)
        .map(|rest| format!("{}{rest}", PYPI_MIRRORS[0]))
        .unwrap_or_else(|| official.to_owned())
}

pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    crate::http_client_builder()
        // ModelScope's CDN rejects requests without a User-Agent.
        .user_agent(concat!("VRCS/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
}

#[derive(Debug, Clone)]
pub(crate) struct DownloadJob {
    pub(crate) status: &'static str,
    pub(crate) downloaded_bytes: u64,
    pub(crate) total_bytes: u64,
    pub(crate) error: Option<String>,
    cancel: watch::Sender<bool>,
    done: watch::Receiver<bool>,
}

pub(crate) struct DownloadJobControl {
    cancel: watch::Receiver<bool>,
    done: watch::Sender<bool>,
}

impl DownloadJob {
    pub(crate) fn start(total_bytes: u64) -> (Self, DownloadJobControl) {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (done_tx, done_rx) = watch::channel(false);
        (
            Self {
                status: "downloading",
                downloaded_bytes: 0,
                total_bytes,
                error: None,
                cancel: cancel_tx,
                done: done_rx,
            },
            DownloadJobControl {
                cancel: cancel_rx,
                done: done_tx,
            },
        )
    }

    pub(crate) fn is_active(&self) -> bool {
        matches!(self.status, "downloading" | "verifying")
    }

    pub(crate) fn request_cancel(&self) {
        self.cancel.send_replace(true);
    }

    pub(crate) async fn wait_done(&self) {
        let mut done = self.done.clone();
        while !*done.borrow() {
            if done.changed().await.is_err() {
                break;
            }
        }
    }

    pub(crate) async fn cancel_and_wait(&self) {
        self.request_cancel();
        self.wait_done().await;
    }
}

impl DownloadJobControl {
    pub(crate) fn cancel_receiver(&self) -> watch::Receiver<bool> {
        self.cancel.clone()
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        *self.cancel.borrow()
    }

    pub(crate) fn finish(&self) {
        self.done.send_replace(true);
    }
}

pub(crate) struct DropGuard<F: FnOnce()> {
    on_drop: Option<F>,
}

impl<F: FnOnce()> DropGuard<F> {
    pub(crate) fn new(on_drop: F) -> Self {
        Self {
            on_drop: Some(on_drop),
        }
    }

    pub(crate) fn disarm(mut self) {
        self.on_drop = None;
    }
}

impl<F: FnOnce()> Drop for DropGuard<F> {
    fn drop(&mut self) {
        if let Some(on_drop) = self.on_drop.take() {
            on_drop();
        }
    }
}

#[derive(Default)]
pub(crate) struct AbortTaskSlot {
    task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl AbortTaskSlot {
    pub(crate) fn store(&self, task: tokio::task::JoinHandle<()>) {
        *self.task.lock().unwrap_or_else(|error| error.into_inner()) = Some(task);
    }

    pub(crate) async fn abort_and_wait(&self) -> bool {
        let task = self
            .task
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(task) = task.filter(|task| !task.is_finished()) {
            task.abort();
            let _ = task.await;
            return true;
        }
        false
    }
}

pub struct DownloadSources {
    preference: RwLock<ModelDownloadSource>,
    probe: Mutex<Option<ModelDownloadSource>>,
    github_probe: Mutex<Option<ModelDownloadSource>>,
    pypi_probe: Mutex<Option<ModelDownloadSource>>,
}

impl Default for DownloadSources {
    fn default() -> Self {
        Self::new(ModelDownloadSource::Auto)
    }
}

impl DownloadSources {
    pub(crate) fn new(source: ModelDownloadSource) -> Self {
        Self {
            preference: RwLock::new(source),
            probe: Mutex::new(None),
            github_probe: Mutex::new(None),
            pypi_probe: Mutex::new(None),
        }
    }

    pub fn from_config_path(path: &Path) -> Self {
        let source = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|value| value.get("storage")?.get("model_download_source").cloned())
            .and_then(|value| serde_json::from_value::<ModelDownloadSource>(value).ok())
            .unwrap_or_default();
        Self::new(source)
    }

    fn preference(&self) -> ModelDownloadSource {
        *self
            .preference
            .read()
            .expect("download source preference lock")
    }

    pub(crate) fn set_preference(&self, source: ModelDownloadSource) {
        *self
            .preference
            .write()
            .expect("download source preference lock") = source;
    }

    async fn detect_source(
        &self,
        cache: &Mutex<Option<ModelDownloadSource>>,
        official_url: &str,
        mirror_url: &str,
    ) -> Option<ModelDownloadSource> {
        let mut cached = cache.lock().await;
        if let Some(source) = *cached {
            return Some(source);
        }
        let (official_latency_ms, mirror_latency_ms) = match client_builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(4))
            .build()
        {
            Ok(client) => tokio::join!(
                probe_url(&client, official_url),
                probe_url(&client, mirror_url),
            ),
            Err(error) => {
                tracing::warn!(%error, "Could not build HTTP client for download source probe");
                (None, None)
            }
        };
        let recommended = recommend_source(official_latency_ms, mirror_latency_ms);
        // An offline first launch must not freeze automatic selection for the
        // rest of the session. Retry when a later download needs a source.
        *cached = recommended;
        recommended
    }

    pub async fn urls(&self, official: &str) -> Vec<String> {
        enum MirrorGroup {
            HuggingFace,
            GitHub,
            PyPi,
        }

        let (mirrors, group) =
            if let Some((_, mirror)) = MIRRORS.iter().find(|(url, _)| *url == official) {
                (vec![(*mirror).into()], MirrorGroup::HuggingFace)
            } else if let Some(github) = github_mirrors(official) {
                (github, MirrorGroup::GitHub)
            } else if let Some(pypi) = pypi_mirrors(official) {
                (pypi, MirrorGroup::PyPi)
            } else {
                return vec![official.into()];
            };
        let detected = if self.preference() == ModelDownloadSource::Auto {
            match group {
                MirrorGroup::GitHub => {
                    let mirror = github_probe_mirror();
                    self.detect_source(&self.github_probe, github_probe_official(), &mirror)
                        .await
                }
                MirrorGroup::PyPi => {
                    let mirror = pypi_probe_mirror();
                    self.detect_source(&self.pypi_probe, pypi_probe_official(), &mirror)
                        .await
                }
                MirrorGroup::HuggingFace => {
                    self.detect_source(&self.probe, MIRRORS[0].0, MIRRORS[0].1)
                        .await
                }
            }
        } else {
            None
        };
        // Re-read after the probe so an explicit setting wins over an in-flight
        // network check. A running file transfer keeps its current source.
        let mut urls = Vec::with_capacity(mirrors.len() + 1);
        match self.preference() {
            ModelDownloadSource::Official => urls.push(official.into()),
            ModelDownloadSource::Mirror => {
                urls.extend(mirrors);
                urls.push(official.into());
            }
            ModelDownloadSource::Auto if detected == Some(ModelDownloadSource::Mirror) => {
                urls.extend(mirrors);
                urls.push(official.into());
            }
            ModelDownloadSource::Auto => {
                urls.push(official.into());
                urls.extend(mirrors);
            }
        }
        urls
    }
}

fn github_mirrors(official: &str) -> Option<Vec<String>> {
    if let Some(rest) = official.strip_prefix("https://raw.githubusercontent.com/") {
        if official == GITHUB_NIGHTLY_URL {
            return Some(
                GITHUB_PROXIES[..3]
                    .iter()
                    .map(|proxy| format!("{proxy}{official}"))
                    .collect(),
            );
        }
        let mut parts = rest.splitn(4, '/');
        let (Some(owner), Some(repo), Some(commit), Some(path)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let repo_slug = format!("{owner}/{repo}");
        if !GITHUB_RAW_REPOS.contains(&repo_slug.as_str())
            || commit.len() != 40
            || !commit.bytes().all(|b| b.is_ascii_hexdigit())
            || path.is_empty()
        {
            return None;
        }
        return Some(vec![
            format!("https://cdn.jsdelivr.net/gh/{repo_slug}@{commit}/{path}"),
            format!("https://fastly.jsdelivr.net/gh/{repo_slug}@{commit}/{path}"),
            format!("{}{official}", GITHUB_PROXIES[0]),
            format!("{}{official}", GITHUB_PROXIES[2]),
        ]);
    }
    if GITHUB_RELEASE_PREFIXES
        .iter()
        .any(|prefix| official.starts_with(prefix))
    {
        return Some(
            GITHUB_PROXIES
                .iter()
                .map(|proxy| format!("{proxy}{official}"))
                .collect(),
        );
    }
    None
}

fn pypi_mirrors(official: &str) -> Option<Vec<String>> {
    if !crate::ort_runtime::PINNED_WHEEL_URLS.contains(&official)
        && official != SUDACHIDICT_CORE_WHEEL_URL
    {
        return None;
    }
    let rest = official.strip_prefix(PYPI_OFFICIAL_PREFIX)?;
    Some(
        PYPI_MIRRORS
            .iter()
            .map(|prefix| format!("{prefix}{rest}"))
            .collect(),
    )
}

fn recommend_source(official: Option<u64>, mirror: Option<u64>) -> Option<ModelDownloadSource> {
    match (official, mirror) {
        (None, None) => None,
        (None, Some(_)) => Some(ModelDownloadSource::Mirror),
        (Some(_), None) => Some(ModelDownloadSource::Official),
        (Some(official), Some(mirror)) if mirror.saturating_add(150) < official => {
            Some(ModelDownloadSource::Mirror)
        }
        _ => Some(ModelDownloadSource::Official),
    }
}

async fn probe_url(client: &reqwest::Client, url: &str) -> Option<u64> {
    let started = Instant::now();
    let mut response = client
        .get(url)
        .header(reqwest::header::RANGE, "bytes=0-0")
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return None;
    }
    let range = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)?
        .to_str()
        .ok()?;
    let total = range.strip_prefix("bytes 0-0/")?.parse::<u64>().ok()?;
    if total == 0 || response.chunk().await.ok()??.len() != 1 {
        return None;
    }
    Some((started.elapsed().as_millis() as u64).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ModelDownloadSource::{Auto, Mirror, Official};

    #[test]
    fn recommendation_handles_unreachable_sources_and_prefers_stable_official_ties() {
        assert_eq!(recommend_source(None, Some(80)), Some(Mirror));
        assert_eq!(recommend_source(Some(80), None), Some(Official));
        assert_eq!(recommend_source(Some(900), Some(100)), Some(Mirror));
        assert_eq!(recommend_source(Some(100), Some(900)), Some(Official));
        assert_eq!(recommend_source(Some(100), Some(80)), Some(Official));
        assert_eq!(recommend_source(None, None), None);
    }

    #[tokio::test]
    async fn manual_source_is_effective_without_network_detection() {
        let sources = DownloadSources::new(Mirror);
        assert_eq!(sources.preference(), Mirror);
        assert_eq!(
            sources.urls(MIRRORS[0].0).await,
            vec![MIRRORS[0].1, MIRRORS[0].0]
        );
        assert!(sources.probe.lock().await.is_none());
        sources.set_preference(Official);
        assert_eq!(sources.preference(), Official);
        assert_eq!(sources.urls(MIRRORS[0].0).await, vec![MIRRORS[0].0]);
        assert!(sources.probe.lock().await.is_none());
        sources.set_preference(Auto);
        assert_eq!(sources.preference(), Auto);
    }

    #[tokio::test]
    async fn mirror_uses_its_own_revision_and_preserves_official_fallback() {
        let sources = DownloadSources::new(Mirror);
        let official = "https://huggingface.co/ggml-org/Qwen3-ASR-0.6B-GGUF/resolve/928ab958557df9aa2ef1c93e0e83c7ad0933fae2/Qwen3-ASR-0.6B-Q8_0.gguf";
        assert_eq!(
            sources.urls(official).await,
            vec![
                "https://modelscope.cn/api/v1/models/ggml-org/Qwen3-ASR-0.6B-GGUF/repo?Revision=86222636b790fae434fb24c03c46fc817dfb27b2&FilePath=Qwen3-ASR-0.6B-Q8_0.gguf",
                official,
            ]
        );
        sources.set_preference(Official);
        assert_eq!(sources.urls(official).await, vec![official]);
    }

    #[tokio::test]
    async fn unmirrored_assets_keep_their_official_url_without_probing() {
        let sources = DownloadSources::new(Auto);
        let url = "https://example.com/custom-glossary.json";
        assert_eq!(sources.urls(url).await, vec![url]);
        assert!(sources.probe.lock().await.is_none());
        assert!(sources.github_probe.lock().await.is_none());
        assert!(sources.pypi_probe.lock().await.is_none());
    }

    #[tokio::test]
    async fn pypi_mirrors_cover_pinned_ort_wheels_and_respect_preferences() {
        let official = crate::ort_runtime::PINNED_WHEEL_URLS[0];
        let rest = official.strip_prefix(PYPI_OFFICIAL_PREFIX).unwrap();
        let expected_mirrors: Vec<String> = PYPI_MIRRORS
            .iter()
            .map(|prefix| format!("{prefix}{rest}"))
            .collect();

        let sources = DownloadSources::new(Mirror);
        let mut expected_mirror_first = expected_mirrors.clone();
        expected_mirror_first.push(official.to_owned());
        assert_eq!(sources.urls(official).await, expected_mirror_first);

        let unpinned = "https://files.pythonhosted.org/packages/xx/yy/other.whl";
        assert_eq!(sources.urls(unpinned).await, vec![unpinned]);

        sources.set_preference(Official);
        assert_eq!(sources.urls(official).await, vec![official]);

        let auto = DownloadSources::new(Auto);
        *auto.pypi_probe.lock().await = Some(Official);
        let mut expected_official_first = vec![official.to_owned()];
        expected_official_first.extend(expected_mirrors);
        assert_eq!(auto.urls(official).await, expected_official_first);

        *auto.pypi_probe.lock().await = Some(Mirror);
        assert_eq!(auto.urls(official).await, expected_mirror_first);

        let sudachi_rest = SUDACHIDICT_CORE_WHEEL_URL
            .strip_prefix(PYPI_OFFICIAL_PREFIX)
            .unwrap();
        let mut expected_sudachi: Vec<String> = PYPI_MIRRORS
            .iter()
            .map(|prefix| format!("{prefix}{sudachi_rest}"))
            .collect();
        expected_sudachi.push(SUDACHIDICT_CORE_WHEEL_URL.to_owned());
        assert_eq!(
            auto.urls(SUDACHIDICT_CORE_WHEEL_URL).await,
            expected_sudachi
        );
    }

    #[tokio::test]
    async fn github_mirrors_cover_allowlisted_assets_and_respect_preferences() {
        let sources = DownloadSources::new(Mirror);
        let vad = "https://raw.githubusercontent.com/snakers4/silero-vad/7e30209a3e901f9842f81b225f3e93d8199902b1/src/silero_vad/data/silero_vad.onnx";
        assert_eq!(
            sources.urls(vad).await,
            vec![
                "https://cdn.jsdelivr.net/gh/snakers4/silero-vad@7e30209a3e901f9842f81b225f3e93d8199902b1/src/silero_vad/data/silero_vad.onnx".to_owned(),
                "https://fastly.jsdelivr.net/gh/snakers4/silero-vad@7e30209a3e901f9842f81b225f3e93d8199902b1/src/silero_vad/data/silero_vad.onnx".to_owned(),
                format!("https://edgeone.gh-proxy.org/{vad}"),
                format!("https://githubproxy.cc/{vad}"),
                vad.to_owned(),
            ]
        );

        let release = github_probe_official();
        assert_eq!(
            sources.urls(release).await,
            vec![
                format!("https://edgeone.gh-proxy.org/{release}"),
                format!("https://hk.gh-proxy.org/{release}"),
                format!("https://githubproxy.cc/{release}"),
                format!("https://gh.ddlc.top/{release}"),
                release.to_owned(),
            ]
        );

        assert_eq!(
            sources.urls(GITHUB_NIGHTLY_URL).await,
            vec![
                format!("https://edgeone.gh-proxy.org/{GITHUB_NIGHTLY_URL}"),
                format!("https://hk.gh-proxy.org/{GITHUB_NIGHTLY_URL}"),
                format!("https://githubproxy.cc/{GITHUB_NIGHTLY_URL}"),
                GITHUB_NIGHTLY_URL.to_owned(),
            ]
        );

        let unallowed = "https://github.com/other/repo/releases/download/v1/file.zip";
        assert_eq!(sources.urls(unallowed).await, vec![unallowed]);

        sources.set_preference(Official);
        assert_eq!(sources.urls(release).await, vec![release]);
    }

    #[tokio::test]
    async fn automatic_selection_uses_cached_probe_and_keeps_the_other_source_as_fallback() {
        let sources = DownloadSources::new(Auto);
        for preferred in [Mirror, Official] {
            *sources.probe.lock().await = Some(preferred);
            let urls = sources.urls(MIRRORS[0].0).await;
            assert_eq!(urls.len(), 2);
            assert_eq!(
                urls[0],
                if preferred == Mirror {
                    MIRRORS[0].1
                } else {
                    MIRRORS[0].0
                }
            );
            sources.set_preference(Official);
            assert_eq!(sources.urls(MIRRORS[0].0).await, [MIRRORS[0].0]);
            sources.set_preference(Auto);
        }

        *sources.github_probe.lock().await = Some(Official);
        let github_urls = sources.urls(github_probe_official()).await;
        assert_eq!(github_urls[0], github_probe_official());
        assert_eq!(github_urls[1], github_probe_mirror());
    }

    #[tokio::test]
    async fn probe_checks_download_response_and_rejects_error_pages_and_empty_bodies() {
        use axum::{
            Router,
            http::{HeaderMap, StatusCode},
            response::IntoResponse,
            routing::get,
        };
        let app = Router::new()
            .route(
                "/file",
                get(|headers: HeaderMap| async move {
                    if headers
                        .get("user-agent")
                        .and_then(|value| value.to_str().ok())
                        != Some(concat!("VRCS/", env!("CARGO_PKG_VERSION")))
                    {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [("content-range", "bytes 0-0/100")],
                        "x",
                    )
                        .into_response()
                }),
            )
            .route(
                "/redirect",
                get(|| async { axum::response::Redirect::temporary("/file") }),
            )
            .route("/html", get(|| async { "<html>Blocked</html>" }))
            .route("/blocked", get(|| async { StatusCode::FORBIDDEN }))
            .route("/empty", get(|| async { "" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = client_builder().build().unwrap();
        assert!(
            probe_url(&client, &format!("http://{address}/file"))
                .await
                .is_some()
        );
        assert!(
            probe_url(&client, &format!("http://{address}/redirect"))
                .await
                .is_some()
        );
        assert!(
            probe_url(&client, &format!("http://{address}/html"))
                .await
                .is_none()
        );
        assert!(
            probe_url(&client, &format!("http://{address}/blocked"))
                .await
                .is_none()
        );
        assert!(
            probe_url(&client, &format!("http://{address}/empty"))
                .await
                .is_none()
        );
        server.abort();
    }

    #[tokio::test]
    async fn plamo_assets_have_pinned_modelscope_mirrors_and_respect_preferences() {
        let sources = DownloadSources::new(Mirror);
        for official in crate::translation::plamo_official_asset_urls() {
            let mirror_urls = sources.urls(&official).await;
            assert_eq!(mirror_urls.len(), 2, "{official}");
            assert!(
                mirror_urls[0].starts_with(
                    "https://modelscope.cn/api/v1/models/pfnet/plamo-3-translate-0.8b-GGUF/repo?Revision=5c240395be9b0f3a1c34ee8db7348e53e696b6a4&FilePath="
                ),
                "{}",
                mirror_urls[0]
            );
            assert_eq!(mirror_urls[1], official);
        }

        sources.set_preference(Official);
        for official in crate::translation::plamo_official_asset_urls() {
            assert_eq!(sources.urls(&official).await, vec![official]);
        }

        let auto = DownloadSources::new(Auto);
        *auto.probe.lock().await = Some(Mirror);
        for official in crate::translation::plamo_official_asset_urls() {
            let urls = auto.urls(&official).await;
            assert_eq!(urls.len(), 2, "{official}");
            assert!(urls[0].starts_with("https://modelscope.cn/"), "{}", urls[0]);
            assert_eq!(urls[1], official);
        }

        *auto.probe.lock().await = Some(Official);
        for official in crate::translation::plamo_official_asset_urls() {
            let urls = auto.urls(&official).await;
            assert_eq!(urls.len(), 2, "{official}");
            assert_eq!(urls[0], official);
            assert!(urls[1].starts_with("https://modelscope.cn/"), "{}", urls[1]);
        }
    }

    #[tokio::test]
    #[ignore = "requires network access to the pinned ModelScope mirrors"]
    async fn live_modelscope_mirrors_support_range_probes() {
        let client = client_builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(4))
            .build()
            .unwrap();
        for (_, mirror) in MIRRORS {
            if mirror.ends_with("FilePath=LICENSE/en") {
                // Non-LFS git blobs on ModelScope return 200 OK instead of 206 Partial Content.
                let response = client.get(mirror).send().await.unwrap();
                assert_eq!(response.status(), reqwest::StatusCode::OK, "{mirror}");
                assert_eq!(response.content_length(), Some(14_585), "{mirror}");
            } else {
                assert!(probe_url(&client, mirror).await.is_some(), "{mirror}");
            }
        }
    }

    #[tokio::test]
    async fn download_job_cancel_and_wait_notifies_all_concurrent_waiters() {
        let (job, control) = DownloadJob::start(1024);
        assert!(job.is_active());
        assert!(!control.is_cancelled());

        let first = tokio::spawn({
            let job = job.clone();
            async move { job.cancel_and_wait().await }
        });
        let second = tokio::spawn({
            let job = job.clone();
            async move { job.cancel_and_wait().await }
        });
        tokio::task::yield_now().await;
        assert!(control.is_cancelled());

        control.finish();
        tokio::time::timeout(Duration::from_secs(1), async {
            first.await.unwrap();
            second.await.unwrap();
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn download_job_finish_before_wait_releases_later_cancel_waiter() {
        let (job, control) = DownloadJob::start(512);
        control.finish();

        tokio::time::timeout(Duration::from_secs(1), job.cancel_and_wait())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn download_job_dropping_control_releases_waiters() {
        let (job, control) = DownloadJob::start(512);
        let waiter = tokio::spawn(async move { job.wait_done().await });
        tokio::task::yield_now().await;
        drop(control);

        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .unwrap()
            .unwrap();
    }

    #[test]
    fn drop_guard_runs_on_drop_and_unwind_unless_disarmed() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let calls = AtomicUsize::new(0);
        {
            let _guard = DropGuard::new(|| {
                calls.fetch_add(1, Ordering::SeqCst);
            });
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        {
            let guard = DropGuard::new(|| {
                calls.fetch_add(1, Ordering::SeqCst);
            });
            guard.disarm();
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = DropGuard::new(|| {
                calls.fetch_add(1, Ordering::SeqCst);
            });
            panic!("simulated download worker panic");
        }));
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn abort_task_slot_aborts_running_task_and_is_idempotent() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let slot = AbortTaskSlot::default();
        assert!(!slot.abort_and_wait().await);

        let cleaned_up = Arc::new(AtomicBool::new(false));
        let cleaned_up_clone = Arc::clone(&cleaned_up);
        let task = tokio::spawn(async move {
            let _guard = DropGuard::new(move || {
                cleaned_up_clone.store(true, Ordering::SeqCst);
            });
            std::future::pending::<()>().await;
        });
        tokio::task::yield_now().await;
        slot.store(task);

        assert!(slot.abort_and_wait().await);
        assert!(cleaned_up.load(Ordering::SeqCst));
        assert!(!slot.abort_and_wait().await);

        let finished = tokio::spawn(async {});
        while !finished.is_finished() {
            tokio::task::yield_now().await;
        }
        slot.store(finished);
        assert!(!slot.abort_and_wait().await);
    }
}
