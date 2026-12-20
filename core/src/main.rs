//! Standalone entrypoint for VRCS Core.

use std::process::ExitCode;

fn install_panic_hook() {
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown".into());
        tracing::error!(location = %location, panic = %message, "VRCS Core panicked");
        original_hook(info);
    }));
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--network-helper") {
        if let Err(error) = vrcs_core::run_network_helper(std::env::args().skip(2)) {
            eprintln!("vrcs-network-helper: {error}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("PKEXEC_UID").is_some() {
        eprintln!("Refusing to run VRCS Core under pkexec; only --network-helper is permitted.");
        return ExitCode::FAILURE;
    }
    if std::env::args().nth(1).as_deref() == Some("--mcp-stdio") {
        if let Err(error) = vrcs_core::run_mcp_stdio(std::env::args().skip(2)) {
            eprintln!("vrcs-mcp-stdio: {error}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    let worker_threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 4))
        .unwrap_or(2);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .max_blocking_threads(8)
        .enable_all()
        .build()
        .expect("tokio runtime")
        .block_on(async_main())
}

async fn async_main() -> ExitCode {
    let options = vrcs_core::CoreOptions::from_env();
    let token_was_supplied = options
        .session_token
        .as_deref()
        .is_some_and(|token| !token.trim().is_empty());
    let log_dir = std::env::var("VRCS_LOG_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| {
            #[cfg(target_os = "macos")]
            return vrcs_core::macos_log_directory();
            #[cfg(target_os = "linux")]
            return vrcs_core::linux_log_directory();
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            options
                .config_path
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join("logs")
        });
    let _logging_guard = match vrcs_core::init_tracing(Some(&log_dir)) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    install_panic_hook();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "VRCS Core starting");
    let handle = match vrcs_core::start(options).await {
        Ok(handle) => handle,
        Err(error) => {
            tracing::error!(%error, "VRCS Core failed to start");
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    if !token_was_supplied {
        eprintln!("VRCS Core session token: {}", handle.session_token());
    }

    #[cfg(unix)]
    {
        let mut terminate =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(signal) => signal,
                Err(error) => {
                    tracing::error!(%error, "Failed to register SIGTERM handler");
                    eprintln!("{error}");
                    let _ = handle.shutdown().await;
                    return ExitCode::FAILURE;
                }
            };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    if let Err(error) = handle.shutdown().await {
        tracing::error!(%error, "VRCS Core shutdown failed");
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
