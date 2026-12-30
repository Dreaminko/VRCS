//! Headless Core submode (`--headless-core`) and Unix multi-call CLI/TUI dispatch.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::diagnostics;

#[cfg(unix)]
pub fn is_cli_invocation(args: &[String]) -> bool {
    vrcs_cli::is_cli_invocation(args)
}

#[cfg(unix)]
pub fn run_unix_cli(args: Vec<String>) -> ExitCode {
    let hooks = vrcs_cli::session::HostHooks {
        start_local: Box::new(|req| start_in_process_core(req.config_path, req.log_to_stderr)),
        run_daemon: Box::new(|req| {
            run_headless_core_options(HeadlessCoreArgs {
                config_path: req.config_path,
                host: req.host,
                port: req.port,
                token: req.token,
                host_kind: "headless".into(),
                stdin_eof_exit: false,
                log_to_stderr: true,
            })
        }),
    };
    vrcs_cli::run_with_host(args, hooks)
}

#[cfg(unix)]
fn start_in_process_core(
    config_path: PathBuf,
    log_to_stderr: bool,
) -> Result<vrcs_cli::session::ManagedCore, String> {
    let log_dir = diagnostics::desktop_log_dir();
    let logging_guard = vrcs_core::init_tracing_with_options(vrcs_core::TracingOptions {
        log_dir: Some(&log_dir),
        log_to_stderr,
    })
    .ok();

    let rt = tokio::runtime::Handle::current();
    let handle = tokio::task::block_in_place(|| {
        rt.block_on(vrcs_core::start_with_host(
            vrcs_core::CoreOptions {
                config_path,
                host: Some("127.0.0.1".into()),
                port: Some(0),
                session_token: None,
                vad_model_path: None,
                asr_model_dir: None,
            },
            true,
            "cli",
        ))
    })?;
    let port = handle.address().port();
    let http_url = format!("http://127.0.0.1:{port}");
    let ws_url = format!("ws://127.0.0.1:{port}/ws");
    let token = handle.session_token().to_owned();
    let shutdown_rt = rt.clone();
    let shutdown = Box::new(move || {
        let _guard = logging_guard;
        let _ = tokio::task::block_in_place(|| shutdown_rt.block_on(handle.shutdown()));
    });
    Ok(vrcs_cli::session::ManagedCore::new(
        http_url,
        ws_url,
        token,
        Some(shutdown),
    ))
}

struct HeadlessCoreArgs {
    config_path: PathBuf,
    host: Option<String>,
    port: Option<u16>,
    token: Option<String>,
    host_kind: String,
    stdin_eof_exit: bool,
    log_to_stderr: bool,
}

fn parse_headless_args(args: impl IntoIterator<Item = String>) -> Result<HeadlessCoreArgs, String> {
    let mut iter = args.into_iter();
    let mut parsed = HeadlessCoreArgs {
        config_path: vrcs_core::default_desktop_config_path(),
        host: std::env::var("VRCS_HOST").ok(),
        port: std::env::var("VRCS_PORT").ok().and_then(|v| v.parse().ok()),
        token: std::env::var("VRCS_SESSION_TOKEN").ok(),
        host_kind: "headless".into(),
        stdin_eof_exit: false,
        log_to_stderr: false,
    };
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--config" => {
                let value = iter.next().ok_or("missing value for --config")?;
                parsed.config_path = PathBuf::from(value);
            }
            "--host" => {
                parsed.host = Some(iter.next().ok_or("missing value for --host")?);
            }
            "--port" => {
                let value = iter.next().ok_or("missing value for --port")?;
                parsed.port = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --port value: {value}"))?,
                );
            }
            "--token" => {
                parsed.token = Some(iter.next().ok_or("missing value for --token")?);
            }
            "--host-kind" => {
                parsed.host_kind = iter.next().ok_or("missing value for --host-kind")?;
            }
            "--stdin-eof-exit" => parsed.stdin_eof_exit = true,
            "--log-to-stderr" => parsed.log_to_stderr = true,
            other => return Err(format!("unknown --headless-core argument: {other}")),
        }
    }
    Ok(parsed)
}

pub fn run_headless_core(args: impl IntoIterator<Item = String>) -> Result<(), String> {
    let parsed = parse_headless_args(args)?;
    run_headless_core_options(parsed)
}

fn run_headless_core_options(args: HeadlessCoreArgs) -> Result<(), String> {
    let log_dir = diagnostics::desktop_log_dir();
    let _logging_guard = vrcs_core::init_tracing_with_options(vrcs_core::TracingOptions {
        log_dir: Some(&log_dir),
        log_to_stderr: args.log_to_stderr,
    })
    .ok();

    let worker_threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 4))
        .unwrap_or(2);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .max_blocking_threads(8)
        .enable_all()
        .build()
        .map_err(|error| format!("failed to build Tokio runtime: {error}"))?;

    rt.block_on(async move {
        let token_supplied = args
            .token
            .as_deref()
            .is_some_and(|token| !token.trim().is_empty());
        let handle = vrcs_core::start_with_host(
            vrcs_core::CoreOptions {
                config_path: args.config_path,
                host: args.host,
                port: args.port,
                session_token: args.token,
                vad_model_path: None,
                asr_model_dir: None,
            },
            true,
            &args.host_kind,
        )
        .await?;

        if args.log_to_stderr && !token_supplied {
            eprintln!(
                "VRCS Core listening on http://{} (token: {})",
                handle.address(),
                handle.session_token()
            );
        }

        wait_for_shutdown_signal(args.stdin_eof_exit).await;
        handle.shutdown().await
    })
}

async fn wait_for_shutdown_signal(stdin_eof_exit: bool) {
    let stdin_eof = async {
        if !stdin_eof_exit {
            std::future::pending::<()>().await;
            return;
        }
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let _ = std::thread::Builder::new()
            .name("vrcs-headless-stdin-eof".into())
            .spawn(move || {
                let mut stdin = std::io::stdin();
                let mut buf = [0u8; 64];
                loop {
                    match stdin.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                let _ = tx.send(());
            });
        let _ = rx.await;
    };

    #[cfg(unix)]
    {
        if let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
                _ = stdin_eof => {}
            }
            return;
        }
    }

    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = stdin_eof => {}
    }
}
