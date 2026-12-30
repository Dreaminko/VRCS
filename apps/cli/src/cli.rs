//! Command-line argument definitions and Unix multi-call dispatch detection.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;

const CLI_SUBCOMMANDS: &[&str] = &[
    "tui",
    "daemon",
    "status",
    "capture",
    "tail",
    "chatbox",
    "preset",
    "translate",
    "dict",
    "search",
    "ai",
    "models",
    "ocr",
    "vision",
    "completions",
    "help",
];

/// Returns true when the process should enter CLI/TUI mode instead of launching the desktop GUI.
pub fn is_cli_invocation(args: &[String]) -> bool {
    if let Some(argv0) = args.first() {
        let filename = argv0.rsplit(['/', '\\']).next().unwrap_or(argv0);
        let stem = Path::new(filename)
            .file_stem()
            .and_then(OsStr::to_str)
            .unwrap_or("");
        if stem.eq_ignore_ascii_case("vrcs") {
            return true;
        }
    }
    let Some(first) = args.get(1).map(String::as_str) else {
        return false;
    };
    if CLI_SUBCOMMANDS.contains(&first)
        || matches!(
            first,
            "-h" | "--help"
                | "-V"
                | "--version"
                | "-c"
                | "--config"
                | "--connect"
                | "--token"
                | "--standalone"
                | "--json"
        )
    {
        return true;
    }
    first.starts_with("--config=")
        || first.starts_with("--connect=")
        || first.starts_with("--token=")
}

#[derive(Debug, Parser)]
#[command(
    name = "vrcs",
    version,
    about = "VRCS terminal user interface and command-line client"
)]
pub struct Cli {
    /// Path to config.json (overrides VRCS_CONFIG and platform default app data dir)
    #[arg(short = 'c', long, global = true, env = "VRCS_CONFIG")]
    pub config: Option<PathBuf>,

    /// Explicitly connect to a running VRCS Core HTTP URL (e.g. http://127.0.0.1:8766)
    #[arg(long, global = true, env = "VRCS_REMOTE_URL")]
    pub connect: Option<String>,

    /// Bearer token for authenticating with VRCS Core
    #[arg(long, global = true, env = "VRCS_SESSION_TOKEN")]
    pub token: Option<String>,

    /// Require a dedicated local Core instance instead of attaching to a running one
    #[arg(long, global = true)]
    pub standalone: bool,

    /// Emit structured JSON / NDJSON output for non-interactive subcommands
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Launch the interactive terminal user interface (default when run in a TTY)
    Tui {
        /// Minimal single-pane compact subtitle mode for small splits / tmux panes
        #[arg(long)]
        compact: bool,

        /// Use plain ASCII borders and glyphs instead of Unicode symbols
        #[arg(long)]
        ascii: bool,

        /// Color palette tuned for dark or light terminal backgrounds (NO_COLOR disables colors)
        #[arg(long, value_enum, default_value_t)]
        theme: crate::tui::theme::ThemeKind,
    },

    /// Run VRCS Core in the foreground without a GUI
    Daemon {
        /// Override listen host (default from config.json, usually 127.0.0.1)
        #[arg(long, env = "VRCS_HOST")]
        host: Option<String>,

        /// Override listen port (default from config.json, usually 8766)
        #[arg(long, env = "VRCS_PORT")]
        port: Option<u16>,
    },

    /// Show Core connection mode, capture state, audio devices, and VRChat room info
    Status,

    /// Control audio and experimental VRChat network capture
    Capture {
        #[command(subcommand)]
        action: CaptureAction,
    },

    /// Stream live subtitles and translations to stdout
    Tail {
        /// Comma-separated source filter (speaker,microphone,chatbox,vrchat_chatbox,world)
        #[arg(long, value_delimiter = ',')]
        source: Vec<String>,

        /// Include interim partial recognition frames
        #[arg(long)]
        partials: bool,
    },

    /// Send or preview a VRChat OSC Chatbox message
    Chatbox {
        #[command(subcommand)]
        action: ChatboxAction,
    },

    /// List or activate language presets
    Preset {
        #[command(subcommand)]
        action: PresetAction,
    },

    /// Translate text using the active VRCS translation configuration
    Translate {
        /// Text to translate
        text: String,

        /// Target language tag (e.g. en, ja, zh-Hans)
        #[arg(long)]
        to: Option<String>,
    },

    /// Look up a word in imported Yomitan dictionaries
    Dict {
        /// Word or phrase to look up
        query: String,
    },

    /// Search stored subtitle history
    Search {
        /// Search query
        query: String,

        /// Maximum number of results
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },

    /// Plan and optionally execute a natural-language Global Search AI command
    Ai {
        /// Natural-language instruction
        prompt: String,

        /// Automatically confirm and execute planned actions without prompting
        #[arg(short = 'y', long)]
        yes: bool,
    },

    /// Inspect or manage local Qwen, PLaMo, Ruby, OCR, and custom GGUF models
    Models {
        #[command(subcommand)]
        action: ModelsAction,
    },

    /// Run OCR and translation on a local image file
    Ocr {
        /// Path to an image file (PNG/JPEG/WebP)
        image: PathBuf,
    },

    /// Ask a multimodal visual question about a local image file
    Vision {
        /// Path to an image file (PNG/JPEG/WebP)
        image: PathBuf,

        /// Question to ask about the image
        prompt: String,
    },

    /// Generate shell completion scripts
    Completions {
        #[arg(value_enum)]
        shell: CompletionShell,
    },
}

#[derive(Debug, Subcommand)]
pub enum CaptureAction {
    Start,
    Stop,
    NetworkStart,
    NetworkStop,
    Devices,
}

#[derive(Debug, Subcommand)]
pub enum ChatboxAction {
    /// Send text to VRChat Chatbox
    Send {
        /// Message text
        text: String,

        /// Send mode: original, translation, or bilingual
        #[arg(long)]
        mode: Option<String>,

        /// Target language override
        #[arg(long)]
        to: Option<String>,
    },
    /// Preview rendered Chatbox text without sending
    Preview {
        /// Message text
        text: String,

        /// Send mode: original, translation, or bilingual
        #[arg(long)]
        mode: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum PresetAction {
    List,
    Use {
        /// Preset name or ID
        target: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ModelsAction {
    List,
    Download {
        /// Target: qwen-runtime, qwen-0.6b, qwen-1.7b, plamo, ocr, ruby
        target: String,
    },
    Verify {
        /// Qwen package ID (e.g. qwen3-asr-0.6b-q8_0)
        package: String,
    },
    Remove {
        /// Target: qwen-0.6b, qwen-1.7b, plamo, ocr, ruby
        target: String,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

pub fn print_completions(shell: CompletionShell) {
    let mut cmd = Cli::command();
    let generator = match shell {
        CompletionShell::Bash => Shell::Bash,
        CompletionShell::Zsh => Shell::Zsh,
        CompletionShell::Fish => Shell::Fish,
        CompletionShell::Powershell => Shell::PowerShell,
    };
    clap_complete::generate(generator, &mut cmd, "vrcs", &mut std::io::stdout());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_vrcs_symlink_and_subcommand_invocations() {
        assert!(is_cli_invocation(&["vrcs".into()]));
        assert!(is_cli_invocation(&["/usr/bin/vrcs".into()]));
        assert!(is_cli_invocation(&["C:\\VRCS\\vrcs.exe".into()]));
        assert!(is_cli_invocation(&[
            "/Applications/VRCS.app/Contents/MacOS/vrcs-desktop".into(),
            "tui".into(),
        ]));
        assert!(is_cli_invocation(&[
            "vrcs-desktop".into(),
            "--config=/tmp/c.json".into(),
            "status".into(),
        ]));
        assert!(!is_cli_invocation(&[
            "/Applications/VRCS.app/Contents/MacOS/vrcs-desktop".into(),
        ]));
    }
}
