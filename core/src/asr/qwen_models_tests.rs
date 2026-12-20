use std::path::Path;

use super::qwen_models::{
    AssetSpec, PackageSpec, activate_staging, download_into_staging, is_installed, package_dir,
    prepare_migration, staging_dir,
};

const FILES: [AssetSpec; 2] = [
    AssetSpec {
        name: "main.gguf",
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    },
    AssetSpec {
        name: "mmproj.gguf",
        bytes: 3,
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    },
];

const FIXTURE: PackageSpec = PackageSpec {
    id: "fixture-q8",
    repository: "fixture/repo",
    revision: "revision-1",
    files: &FILES,
};

fn write_file(directory: &Path, name: &str, bytes: &[u8]) {
    std::fs::create_dir_all(directory).unwrap();
    std::fs::write(directory.join(name), bytes).unwrap();
}

#[test]
fn qwen_package_becomes_visible_only_after_both_files_verify() {
    let root = tempfile::tempdir().unwrap();
    let stage = staging_dir(root.path(), FIXTURE);
    let installed = package_dir(root.path(), FIXTURE);

    write_file(&stage, "main.gguf", b"abc");
    assert!(activate_staging(root.path(), FIXTURE).is_err());
    assert!(!installed.exists());

    write_file(&stage, "mmproj.gguf", b"abd");
    assert!(activate_staging(root.path(), FIXTURE).is_err());
    assert!(!installed.exists());

    write_file(&stage, "mmproj.gguf", b"abc");
    activate_staging(root.path(), FIXTURE).unwrap();
    assert!(is_installed(root.path(), FIXTURE, true).unwrap());
    assert!(!stage.exists());

    write_file(&installed, "mmproj.gguf", b"abd");
    assert!(!is_installed(root.path(), FIXTURE, true).unwrap());
}

#[test]
fn qwen_package_does_not_activate_with_unmanaged_staging_files() {
    let root = tempfile::tempdir().unwrap();
    let stage = staging_dir(root.path(), FIXTURE);
    write_file(&stage, "main.gguf", b"abc");
    write_file(&stage, "mmproj.gguf", b"abc");
    write_file(&stage, "user-note.txt", b"keep this");

    assert!(activate_staging(root.path(), FIXTURE).is_err());
    assert!(!package_dir(root.path(), FIXTURE).exists());
    assert_eq!(
        std::fs::read(stage.join("user-note.txt")).unwrap(),
        b"keep this"
    );
}

#[test]
fn qwen_download_respects_an_existing_model_download() {
    use std::sync::Arc;

    let root = tempfile::tempdir().unwrap();
    let manager = Arc::new(super::ModelManager::new(root.path().to_path_buf()).unwrap());
    let (cancel, _) = tokio::sync::watch::channel(false);
    let (_done, done) = tokio::sync::watch::channel(false);
    manager.jobs.lock().unwrap().insert(
        "existing-package".into(),
        super::DownloadJob {
            status: "downloading",
            downloaded_bytes: 0,
            total_bytes: 100,
            error: None,
            cancel,
            done,
        },
    );
    assert!(manager.start_qwen_download("qwen3-asr-0.6b-q8_0").is_err());
}

#[test]
fn model_directory_change_cannot_leave_qwen_packages_behind() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let managed = source.path().join("qwen-asr").join("qwen3-asr-0.6b-q8_0");
    std::fs::create_dir_all(&managed).unwrap();
    std::fs::write(managed.join("marker"), b"owned by user").unwrap();
    let manager = super::ModelManager::new(source.path().to_path_buf()).unwrap();

    assert!(manager.move_model_dir(target.path().to_path_buf()).is_err());
    assert_eq!(manager.model_dir(), source.path());
    assert!(managed.join("marker").exists());
}

#[test]
fn qwen_delete_preserves_unmanaged_files() {
    let root = tempfile::tempdir().unwrap();
    let manager = super::ModelManager::new(root.path().to_path_buf()).unwrap();
    let spec = super::qwen_models::PACKAGES[0];
    let stage = staging_dir(root.path(), spec);
    write_file(&stage, "user-note.txt", b"keep this");

    assert!(manager.delete_qwen(spec.id).is_err());
    assert_eq!(
        std::fs::read(stage.join("user-note.txt")).unwrap(),
        b"keep this"
    );
}

#[test]
fn qwen_migration_keeps_the_source_until_commit_and_can_rollback() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let old_package = package_dir(source.path(), FIXTURE);
    let new_package = package_dir(target.path(), FIXTURE);
    write_file(&old_package, "main.gguf", b"abc");
    write_file(&old_package, "mmproj.gguf", b"abc");

    let migration = prepare_migration(source.path(), target.path(), &[FIXTURE]).unwrap();
    assert!(is_installed(source.path(), FIXTURE, true).unwrap());
    assert!(is_installed(target.path(), FIXTURE, true).unwrap());
    migration.rollback().unwrap();
    assert!(old_package.exists());
    assert!(!new_package.exists());

    let migration = prepare_migration(source.path(), target.path(), &[FIXTURE]).unwrap();
    migration.commit().unwrap();
    assert!(!old_package.exists());
    assert!(is_installed(target.path(), FIXTURE, true).unwrap());
}

#[test]
fn asr_directory_change_moves_qwen_and_preserves_legacy_files() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    write_file(source.path(), "ggml-old.bin", b"legacy");
    let old_qwen = package_dir(source.path(), FIXTURE);
    write_file(&old_qwen, "main.gguf", b"abc");
    write_file(&old_qwen, "mmproj.gguf", b"abc");
    super::migration::move_model_dir_with_specs(
        source.path().to_path_buf(),
        target.path().to_path_buf(),
        &[FIXTURE],
    )
    .unwrap();
    assert!(!old_qwen.exists());
    assert!(is_installed(target.path(), FIXTURE, true).unwrap());
    assert_eq!(
        std::fs::read(source.path().join("ggml-old.bin")).unwrap(),
        b"legacy"
    );
    assert!(!target.path().join("ggml-old.bin").exists());
}

#[test]
fn qwen_migration_conflict_keeps_source_and_target_files() {
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let old_qwen = package_dir(source.path(), FIXTURE);
    let new_qwen = package_dir(target.path(), FIXTURE);
    write_file(&old_qwen, "main.gguf", b"abc");
    write_file(&old_qwen, "mmproj.gguf", b"abc");
    write_file(&new_qwen, "main.gguf", b"abd");
    write_file(&new_qwen, "mmproj.gguf", b"abc");
    assert!(
        super::migration::move_model_dir_with_specs(
            source.path().to_path_buf(),
            target.path().to_path_buf(),
            &[FIXTURE],
        )
        .is_err()
    );
    assert!(is_installed(source.path(), FIXTURE, true).unwrap());
    assert_eq!(std::fs::read(new_qwen.join("main.gguf")).unwrap(), b"abd");
}

#[test]
fn qwen_verification_detects_same_size_replacement_with_stale_cache() {
    let root = tempfile::tempdir().unwrap();
    let package = package_dir(root.path(), FIXTURE);
    write_file(&package, "main.gguf", b"abc");
    write_file(&package, "mmproj.gguf", b"abc");
    assert!(is_installed(root.path(), FIXTURE, false).unwrap());
    let model = package.join("main.gguf");
    std::fs::write(&model, b"abd").unwrap();
    let cache = super::verification::verification_path(&model);
    let mut record: super::verification::VerificationRecord =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    record.modified_nanos = record.modified_nanos.saturating_sub(1);
    std::fs::write(&cache, serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(!is_installed(root.path(), FIXTURE, false).unwrap());
}

#[tokio::test]
async fn qwen_download_reuses_verified_files_after_a_failed_companion_download() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use axum::{Router, http::StatusCode, routing::get};

    let main_hits = Arc::new(AtomicUsize::new(0));
    let companion_fails = Arc::new(AtomicBool::new(true));
    let first_hits = Arc::clone(&main_hits);
    let second_fails = Arc::clone(&companion_fails);
    let app = Router::new()
        .route(
            "/main.gguf",
            get(move || {
                let hits = Arc::clone(&first_hits);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    b"abc".to_vec()
                }
            }),
        )
        .route(
            "/mmproj.gguf",
            get(move || {
                let fails = Arc::clone(&second_fails);
                async move {
                    if fails.load(Ordering::SeqCst) {
                        (StatusCode::INTERNAL_SERVER_ERROR, b"error".to_vec())
                    } else {
                        (StatusCode::OK, b"abc".to_vec())
                    }
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let root = tempfile::tempdir().unwrap();
    let client = crate::http_client();
    let (_cancel_sender, cancel) = tokio::sync::watch::channel(false);
    let url = format!("http://{address}");

    let first_error = download_into_staging(
        root.path(),
        FIXTURE,
        &url,
        &client,
        &crate::downloads::DownloadSources::new(crate::config::ModelDownloadSource::Official),
        cancel.clone(),
        |_, _| {},
    )
    .await
    .unwrap_err();
    assert!(!package_dir(root.path(), FIXTURE).exists());
    assert!(
        staging_dir(root.path(), FIXTURE).join("main.gguf").exists(),
        "{first_error}"
    );

    companion_fails.store(false, Ordering::SeqCst);
    download_into_staging(
        root.path(),
        FIXTURE,
        &url,
        &client,
        &crate::downloads::DownloadSources::new(crate::config::ModelDownloadSource::Official),
        cancel,
        |_, _| {},
    )
    .await
    .unwrap();
    assert!(is_installed(root.path(), FIXTURE, true).unwrap());
    assert_eq!(main_hits.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn qwen_download_and_activation_succeed_on_small_runtime_with_concurrent_tasks() {
    use axum::{Router, routing::get};

    let app = Router::new()
        .route("/main.gguf", get(|| async { b"abc".to_vec() }))
        .route("/mmproj.gguf", get(|| async { b"abc".to_vec() }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let root = tempfile::tempdir().unwrap();
    let client = crate::http_client();
    let (_cancel_sender, cancel) = tokio::sync::watch::channel(false);
    let url = format!("http://{address}");

    let concurrent = tokio::spawn(async {
        let mut ticks = 0usize;
        for _ in 0..8 {
            tokio::task::yield_now().await;
            ticks += 1;
        }
        ticks
    });

    download_into_staging(
        root.path(),
        FIXTURE,
        &url,
        &client,
        &crate::downloads::DownloadSources::new(crate::config::ModelDownloadSource::Official),
        cancel,
        |_, _| {},
    )
    .await
    .unwrap();

    assert_eq!(concurrent.await.unwrap(), 8);
    assert!(is_installed(root.path(), FIXTURE, false).unwrap());
    assert!(!staging_dir(root.path(), FIXTURE).exists());
    for file in FIXTURE.files {
        let asset = package_dir(root.path(), FIXTURE).join(file.name);
        assert!(super::verification::verification_path(&asset).is_file());
    }
    server.abort();
}
