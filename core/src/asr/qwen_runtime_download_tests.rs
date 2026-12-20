use std::io::Write;
use std::path::Path;

use super::qwen_runtime_download::{assets, extract, installed};

fn zip_archive(path: &Path, omitted: Option<&str>) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let windows = assets::select("windows", "x86_64", "vulkan").unwrap();
    for name in windows.required_files().filter(|n| *n != "LICENSE") {
        if Some(name) != omitted {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"runtime fixture").unwrap();
        }
    }
    for name in ["../escaped.dll", "llama-cli.exe"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"must not extract").unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn windows_runtime_keeps_legacy_layout_and_requires_its_dependencies() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("runtime.zip");
    let mut asset = assets::select("windows", "x86_64", "vulkan")
        .unwrap()
        .clone();
    asset.licenses.clear();
    let directory = asset.directory(root.path());
    assert_eq!(directory, root.path().join(assets::version()));
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("LICENSE"), b"license fixture").unwrap();
    zip_archive(&source, Some("llama-server-impl.dll"));
    assert!(extract::extract_archive(&source, &directory, &asset).is_err());
    assert!(!extract::installed(&directory, &asset));
    extract::remove_owned_directory(&directory, &asset).unwrap();
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("LICENSE"), b"license fixture").unwrap();
    zip_archive(&source, None);
    extract::extract_archive(&source, &directory, &asset).unwrap();
    assert!(extract::installed(&directory, &asset));
    assert!(!root.path().join("escaped.dll").exists());
    assert!(!directory.join("llama-cli.exe").exists());
    std::fs::write(directory.join("ggml-vulkan.dll"), b"").unwrap();
    assert!(!extract::installed(&directory, &asset));
}

type TarEntry<'a> = (&'a str, tar::EntryType, &'a str, &'a [u8], Option<u64>);
// Build raw tar headers so malicious paths are exercised even when tar's
// writer would refuse to create them through its normal path API.
fn tar_archive(path: &Path, entries: &[TarEntry<'_>]) {
    let gzip = flate2::write::GzEncoder::new(
        std::fs::File::create(path).unwrap(),
        flate2::Compression::default(),
    );
    let mut archive = tar::Builder::new(gzip);
    for (name, kind, target, contents, declared_size) in entries {
        let mut header = tar::Header::new_gnu();
        header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
        header.set_entry_type(*kind);
        header.set_mode(0o7777);
        header.set_size(declared_size.unwrap_or(contents.len() as u64));
        if !target.is_empty() {
            header.set_link_name(target).unwrap();
        }
        header.set_cksum();
        archive.append(&header, *contents).unwrap();
    }
    archive.into_inner().unwrap().finish().unwrap();
}

#[test]
fn linux_tar_rejects_traversal_oversize_and_wrong_elf_architecture() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("runtime.tar.gz");
    let linux_x64 = assets::select("linux", "x86_64", "cpu").unwrap();
    let tar_root = linux_x64.archive_root.as_deref().unwrap();
    let cases: Vec<(String, Vec<u8>, Option<u64>)> = vec![
        (format!("{tar_root}/../escaped"), b"bad".to_vec(), None),
        ("/tmp/escaped".to_owned(), b"bad".to_vec(), None),
        (
            format!("{tar_root}/unused"),
            Vec::new(),
            Some(128 * 1024 * 1024 + 1),
        ),
        (
            format!("{tar_root}/llama-server"),
            {
                let mut header = vec![0u8; 20];
                header[..6].copy_from_slice(b"\x7fELF\x02\x01");
                header[18..20].copy_from_slice(&183u16.to_le_bytes());
                header
            },
            None,
        ),
    ];
    for (index, (name, contents, size)) in cases.iter().enumerate() {
        let stage = root.path().join(format!("stage-{index}"));
        std::fs::create_dir(&stage).unwrap();
        tar_archive(
            &source,
            &[(name.as_str(), tar::EntryType::Regular, "", contents, *size)],
        );
        assert!(extract::extract_archive(&source, &stage, linux_x64).is_err());
        assert!(!stage.join("version.txt").exists());
    }
    assert!(!root.path().join("escaped").exists());
}

#[test]
fn linux_tar_rejects_external_dangling_and_cyclic_links() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("runtime.tar.gz");
    let stage = root.path().join("stage");
    let linux_x64 = assets::select("linux", "x86_64", "cpu").unwrap();
    let tar_root = linux_x64.archive_root.as_deref().unwrap();
    let lib_path = format!("{tar_root}/libllama.so");
    let lib0_path = format!("{tar_root}/libllama.so.0");
    std::fs::create_dir(&stage).unwrap();
    for target in ["../outside", "/tmp/outside", "libllama.so.0", "libllama.so"] {
        tar_archive(
            &source,
            &[(
                lib_path.as_str(),
                tar::EntryType::Symlink,
                target,
                b"",
                None,
            )],
        );
        assert!(extract::extract_archive(&source, &stage, linux_x64).is_err());
        assert!(!stage.join("libllama.so").symlink_metadata().is_ok());
    }
    tar_archive(
        &source,
        &[
            (
                lib_path.as_str(),
                tar::EntryType::Symlink,
                "libllama.so.0",
                b"",
                None,
            ),
            (
                lib0_path.as_str(),
                tar::EntryType::Symlink,
                "libllama.so",
                b"",
                None,
            ),
        ],
    );
    assert!(extract::extract_archive(&source, &stage, linux_x64).is_err());
}

#[test]
fn truncated_gzip_is_never_marked_installed() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("runtime.tar.gz");
    std::fs::write(&source, b"\x1f\x8b\x08broken").unwrap();
    let stage = root.path().join("stage");
    std::fs::create_dir(&stage).unwrap();
    let linux_x64 = assets::select("linux", "x86_64", "cpu").unwrap();
    assert!(extract::extract_archive(&source, &stage, linux_x64).is_err());
    assert!(!stage.join("version.txt").exists());
}

#[cfg(unix)]
#[test]
fn linux_vulkan_installation_requires_the_gpu_backend() {
    let root = tempfile::tempdir().unwrap();
    let asset = assets::select("linux", "x86_64", "vulkan").unwrap();
    let linux_cpu = assets::select("linux", "x86_64", "cpu").unwrap();
    let directory = asset.directory(root.path());
    std::fs::create_dir_all(&directory).unwrap();
    let mut elf = [0u8; 20];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[18..20].copy_from_slice(&62u16.to_le_bytes());
    for name in asset.required_files() {
        std::fs::write(directory.join(name), elf).unwrap();
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        directory.join(&asset.executable),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::fs::write(directory.join("version.txt"), &asset.archive.sha256).unwrap();
    assert!(extract::installed(&directory, asset));
    assert!(!extract::installed(&directory, linux_cpu));
    std::fs::remove_file(directory.join("libggml-vulkan.so")).unwrap();
    assert!(!extract::installed(&directory, asset));
}

#[test]
fn failed_activation_restores_previous_installation() {
    let root = tempfile::tempdir().unwrap();
    let windows = assets::select("windows", "x86_64", "vulkan").unwrap();
    let directory = root.path().join(assets::version());
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join("llama-server.exe"),
        b"previous usable executable",
    )
    .unwrap();
    let error =
        extract::activate(&root.path().join("missing-stage"), &directory, windows).unwrap_err();
    assert!(error.contains("Could not activate"));
    assert_eq!(
        std::fs::read(directory.join("llama-server.exe")).unwrap(),
        b"previous usable executable"
    );
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn runtime_asset_with_a_wrong_checksum_cannot_be_activated() {
    use axum::{Router, routing::get};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/runtime.zip", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            Router::new().route("/runtime.zip", get(|| async { "abd" })),
        )
        .await
        .unwrap();
    });
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("runtime.zip");
    let (_sender, mut cancel) = tokio::sync::watch::channel(false);
    let result = super::qwen_models::download_file(
        &crate::http_client(),
        reqwest::Url::parse(&url).unwrap(),
        super::qwen_models::AssetSpec {
            name: "runtime.zip",
            bytes: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        },
        &target,
        &root.path().join("runtime.zip.part"),
        &mut cancel,
        |_| {},
    )
    .await;
    assert!(result.unwrap_err().contains("SHA-256"));
    assert!(!target.exists());
    server.abort();
}

#[test]
fn linux_runtime_accepts_versioned_runtime_shared_objects_without_hardcoded_patch_versions() {
    let linux_x64 = assets::select("linux", "x86_64", "cpu").unwrap();
    for valid in ["libllama.so.0.6.0", "libggml.so.0.99.1"] {
        assert!(linux_x64.runtime_file(valid), "{valid}");
    }
    for invalid in [
        "libevil.so.0.1.0",
        "libllama.so.",
        "libllama.so.0..1",
        "../libllama.so.0.6.0",
    ] {
        assert!(!linux_x64.runtime_file(invalid), "{invalid}");
    }
}

#[test]
fn manifest_loads_all_platforms_with_valid_metadata() {
    let is_hex = |value: &str, len: usize| {
        value.len() == len
            && value
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    assert!(!assets::version().is_empty());
    assert!(is_hex(assets::license().sha256, 64));
    assert!(assets::license().bytes > 0);
    let commit = assets::license_url()
        .strip_prefix("https://raw.githubusercontent.com/ggml-org/llama.cpp/")
        .and_then(|rest| rest.strip_suffix("/LICENSE"))
        .expect("license_url points to llama.cpp LICENSE at a pinned commit");
    assert!(is_hex(commit, 40), "commit={commit}");

    for (os, arch, backend) in [
        ("windows", "x86_64", "vulkan"),
        ("linux", "x86_64", "cpu"),
        ("linux", "aarch64", "cpu"),
        ("linux", "x86_64", "vulkan"),
        ("linux", "aarch64", "vulkan"),
    ] {
        let asset = assets::select(os, arch, backend).unwrap();
        assert!(asset.archive.bytes > 0);
        assert!(is_hex(&asset.archive.sha256, 64));
        assert!(
            asset
                .url
                .starts_with("https://github.com/ggml-org/llama.cpp/releases/download/")
        );
        if asset.format == assets::ArchiveFormat::TarGz {
            assert!(
                asset.archive_root.as_deref().is_some_and(|r| !r.is_empty()),
                "missing archive_root for {os}/{arch}/{backend}"
            );
        }
        for license in &asset.licenses {
            assert!(license.bytes > 0);
            assert!(is_hex(&license.sha256, 64));
        }
    }
}

#[test]
fn cleanup_stale_versions_removes_only_managed_old_directories() {
    let root = tempfile::tempdir().unwrap();
    let windows = assets::select("windows", "x86_64", "vulkan").unwrap();
    let active = windows.directory(root.path());
    std::fs::create_dir(&active).unwrap();
    std::fs::write(active.join("version.txt"), &windows.archive.sha256).unwrap();

    let stale = root.path().join("b11000");
    std::fs::create_dir(&stale).unwrap();
    std::fs::write(stale.join("version.txt"), "old-sha").unwrap();
    std::fs::write(stale.join("llama-server.exe"), b"old binary").unwrap();

    let without_marker = root.path().join("custom-dir");
    std::fs::create_dir(&without_marker).unwrap();
    std::fs::write(without_marker.join("llama-server.exe"), b"user binary").unwrap();

    let unmanaged_contents = root.path().join("b10999");
    std::fs::create_dir(&unmanaged_contents).unwrap();
    std::fs::write(unmanaged_contents.join("version.txt"), "old-sha").unwrap();
    std::fs::write(unmanaged_contents.join("notes.txt"), b"keep me").unwrap();

    extract::cleanup_stale_versions(&active, windows);

    assert!(active.exists());
    assert!(!stale.exists());
    assert!(without_marker.exists());
    assert!(unmanaged_contents.exists());
}

#[tokio::test]
async fn cancelling_runtime_download_cleans_staging_and_releases_the_download_slot() {
    use std::sync::Arc;
    let root = tempfile::tempdir().unwrap();
    let manager = Arc::new(super::ModelManager::new(root.path().join("models")).unwrap());
    let runtime = Arc::new(super::QwenRuntime::new(root.path().join("runtimes/qwen")));
    let start_result = manager.start_qwen_runtime_download(Arc::clone(&runtime));
    if !crate::platform_capabilities::managed_inference_supported() {
        assert!(start_result.is_err());
        return;
    }
    start_result.unwrap();
    manager
        .start_qwen_runtime_download(Arc::clone(&runtime))
        .unwrap();
    manager.cancel_qwen_runtime_download().await;
    assert!(!runtime.directory.exists());
    assert_eq!(
        std::fs::read_dir(runtime.directory.parent().unwrap())
            .unwrap()
            .count(),
        0
    );
    manager
        .move_model_dir(root.path().join("other-models"))
        .unwrap();
}

#[test]
fn runtime_installation_reports_update_available_only_when_stale_version_exists() {
    let root = tempfile::tempdir().unwrap();
    let manager = super::ModelManager::new(root.path().join("models")).unwrap();
    let runtime = super::QwenRuntime::new(root.path().join("runtimes/qwen"));
    let asset_result = assets::current();
    if !crate::platform_capabilities::managed_inference_supported() {
        assert!(asset_result.is_err());
        return;
    }
    let asset = asset_result.unwrap();
    let parent = runtime.directory.parent().unwrap();
    std::fs::create_dir_all(parent).unwrap();

    // Sibling without version.txt must not trigger an update prompt.
    let unmanaged = parent.join("custom-runtime");
    std::fs::create_dir(&unmanaged).unwrap();
    std::fs::write(unmanaged.join(&asset.executable), b"custom").unwrap();

    let fresh = serde_json::to_value(
        manager.qwen_runtime_installation_for_directory(&runtime.directory, false),
    )
    .unwrap();
    assert_eq!(fresh["status"], "not_downloaded");
    assert_eq!(fresh["version"], assets::version());
    assert!(fresh["installed_version"].is_null());
    assert_eq!(fresh["update_available"], false);

    let stale = parent.join("b11501");
    std::fs::create_dir(&stale).unwrap();
    std::fs::write(stale.join("version.txt"), "old-sha").unwrap();
    std::fs::write(stale.join(&asset.executable), b"old binary").unwrap();

    let update = serde_json::to_value(
        manager.qwen_runtime_installation_for_directory(&runtime.directory, false),
    )
    .unwrap();
    assert_eq!(update["status"], "not_downloaded");
    assert_eq!(update["version"], assets::version());
    assert_eq!(update["installed_version"], "b11501");
    assert_eq!(update["update_available"], true);

    let installed_view = serde_json::to_value(
        manager.qwen_runtime_installation_for_directory(&runtime.directory, true),
    )
    .unwrap();
    assert_eq!(installed_view["status"], "installed");
    assert_eq!(installed_view["installed_version"], assets::version());
    assert_eq!(installed_view["update_available"], false);
}

#[tokio::test]
#[ignore = "downloads the pinned runtime from GitHub and launches it on the native architecture"]
async fn real_qwen_runtime_download_installs_and_launches() {
    use std::sync::Arc;
    use std::time::Duration;
    let root = tempfile::tempdir().unwrap();
    let manager = Arc::new(super::ModelManager::new(root.path().join("models")).unwrap());
    let runtime = Arc::new(super::QwenRuntime::new(root.path().join("runtimes/qwen")));
    manager
        .start_qwen_runtime_download(Arc::clone(&runtime))
        .unwrap();
    tokio::time::timeout(Duration::from_secs(180), async {
        loop {
            let installation =
                serde_json::to_value(manager.qwen_runtime_installation(&runtime)).unwrap();
            match installation["status"].as_str().unwrap() {
                "installed" => break,
                "error" => panic!("{}", installation["error"]),
                _ => tokio::time::sleep(Duration::from_millis(100)).await,
            }
        }
    })
    .await
    .unwrap();
    let executable = runtime.executable_path().unwrap();
    assert!(executable.starts_with(root.path()));
    assert!(installed(executable.parent().unwrap()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&executable).unwrap().permissions().mode() & 0o777,
            0o755
        );
        if cfg!(target_os = "macos") {
            assert!(
                std::fs::read_link(executable.parent().unwrap().join("libllama.dylib")).is_ok()
            );
        } else {
            assert!(std::fs::read_link(executable.parent().unwrap().join("libllama.so")).is_ok());
        }
    }
    let output = crate::llm::llama_server::runtime_command(&executable)
        .arg("--list-devices")
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    println!("{}", String::from_utf8_lossy(&output.stdout));
}

#[cfg(unix)]
#[test]
fn macos_tar_validates_macho_arm64_and_versioned_dylib_symlinks() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("macos-runtime.tar.gz");
    let mut macos_asset = assets::select("macos", "aarch64", "metal").unwrap().clone();
    macos_asset.licenses.clear();
    let tar_root = macos_asset.archive_root.as_deref().unwrap();

    let mut arm64_macho = Vec::new();
    arm64_macho.extend_from_slice(&0xfeed_facf_u32.to_le_bytes());
    arm64_macho.extend_from_slice(&0x0100_000c_u32.to_le_bytes());
    arm64_macho.extend_from_slice(&[0u8; 16]);

    let mut x64_macho = arm64_macho.clone();
    x64_macho[4..8].copy_from_slice(&0x0100_0007_u32.to_le_bytes());

    let bad_stage = root.path().join("bad-arch");
    std::fs::create_dir(&bad_stage).unwrap();
    let bad_name = format!("{tar_root}/llama-server");
    tar_archive(
        &source,
        &[(
            bad_name.as_str(),
            tar::EntryType::Regular,
            "",
            &x64_macho,
            None,
        )],
    );
    assert!(extract::extract_archive(&source, &bad_stage, &macos_asset).is_err());
    assert!(!bad_stage.join("version.txt").exists());

    let mut entries: Vec<(String, tar::EntryType, String, Vec<u8>)> = vec![
        (
            format!("{tar_root}/llama-server"),
            tar::EntryType::Regular,
            String::new(),
            arm64_macho.clone(),
        ),
        (
            format!("{tar_root}/LICENSE"),
            tar::EntryType::Regular,
            String::new(),
            b"MIT".to_vec(),
        ),
        (
            format!("{tar_root}/libllama-server-impl.dylib"),
            tar::EntryType::Regular,
            String::new(),
            arm64_macho.clone(),
        ),
    ];
    for (stem, version) in [
        ("libllama", "1.1.0"),
        ("libllama-common", "1.1.0"),
        ("libmtmd", "1.1.0"),
        ("libggml", "1.1.1"),
        ("libggml-base", "1.1.1"),
        ("libggml-cpu", "1.1.1"),
        ("libggml-metal", "1.1.1"),
        ("libggml-blas", "1.1.1"),
    ] {
        let concrete = format!("{stem}.{version}.dylib");
        let soname = format!("{stem}.1.dylib");
        let unversioned = format!("{stem}.dylib");
        entries.push((
            format!("{tar_root}/{concrete}"),
            tar::EntryType::Regular,
            String::new(),
            arm64_macho.clone(),
        ));
        entries.push((
            format!("{tar_root}/{soname}"),
            tar::EntryType::Symlink,
            concrete,
            Vec::new(),
        ));
        entries.push((
            format!("{tar_root}/{unversioned}"),
            tar::EntryType::Symlink,
            soname,
            Vec::new(),
        ));
    }
    let borrowed: Vec<TarEntry<'_>> = entries
        .iter()
        .map(|(n, kind, target, bytes)| {
            (n.as_str(), *kind, target.as_str(), bytes.as_slice(), None)
        })
        .collect();
    tar_archive(&source, &borrowed);

    let ok_stage = root.path().join("ok");
    std::fs::create_dir(&ok_stage).unwrap();
    extract::extract_archive(&source, &ok_stage, &macos_asset).unwrap();
    assert!(extract::installed(&ok_stage, &macos_asset));
}
