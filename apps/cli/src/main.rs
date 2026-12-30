//! Thin console entrypoint for `vrcs` (zero `vrcs-core` code duplication).

use std::process::{Command, ExitCode};

fn forward_to_sibling_desktop(args: &[String]) -> ExitCode {
    let desktop = match vrcs_cli::session::find_sibling_desktop_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("vrcs: {error}");
            return ExitCode::FAILURE;
        }
    };
    match Command::new(&desktop).args(&args[1..]).status() {
        Ok(status) => status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .map(ExitCode::from)
            .unwrap_or(ExitCode::FAILURE),
        Err(error) => {
            eprintln!("vrcs: failed to execute {}: {error}", desktop.display());
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if matches!(
        args.get(1).map(String::as_str),
        Some("--network-helper" | "--mcp-stdio")
    ) {
        return forward_to_sibling_desktop(&args);
    }
    let hooks = vrcs_cli::session::sibling_desktop_host_hooks();
    vrcs_cli::run_with_host(args, hooks)
}
