//! VRCS CLI & TUI library (zero dependency on `vrcs-core`).

pub mod cli;
pub mod commands;
pub mod session;
pub mod tui;

use std::io::IsTerminal;
use std::process::ExitCode;

use clap::Parser;
use cli::{Cli, Commands};
use session::{DaemonLaunchRequest, HostHooks, connect_or_launch, resolve_config_path};

pub use cli::is_cli_invocation;

/// Entrypoint invoked by both the thin `vrcs` binary and Unix `vrcs-desktop` multi-call dispatch.
pub fn run_with_host(args: Vec<String>, hooks: HostHooks) -> ExitCode {
    let parsed = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => {
            let code = if error.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
            let _ = error.print();
            return code;
        }
    };

    if let Some(Commands::Completions { shell }) = parsed.command {
        cli::print_completions(shell);
        return ExitCode::SUCCESS;
    }

    if let Some(Commands::Daemon { host, port }) = parsed.command {
        let config_path = resolve_config_path(parsed.config.as_deref());
        return match (hooks.run_daemon)(DaemonLaunchRequest {
            config_path,
            host,
            port,
            token: parsed.token,
        }) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("vrcs daemon: {error}");
                ExitCode::FAILURE
            }
        };
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(error) => {
            eprintln!("vrcs: failed to initialize async runtime: {error}");
            return ExitCode::FAILURE;
        }
    };

    match rt.block_on(async_dispatch(parsed, hooks)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("vrcs: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn async_dispatch(cli: Cli, hooks: HostHooks) -> Result<(), String> {
    let command = match cli.command {
        Some(cmd) => cmd,
        None => {
            if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
                Commands::Tui {
                    compact: false,
                    ascii: false,
                    theme: Default::default(),
                }
            } else {
                Commands::Status
            }
        }
    };

    let session = connect_or_launch(
        cli.config.as_deref(),
        cli.connect.as_deref(),
        cli.token.as_deref(),
        cli.standalone,
        false,
        true,
        &hooks,
    )
    .await?;

    let result = match command {
        Commands::Tui {
            compact,
            ascii,
            theme,
        } => {
            tui::theme::init(theme, ascii);
            tui::run_tui(&session, compact).await
        }
        other => commands::run_command(&session, other, cli.json).await,
    };

    session.shutdown();
    result
}
