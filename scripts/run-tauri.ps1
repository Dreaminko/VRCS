$ErrorActionPreference = "Stop"

$tauriCli = Join-Path $PSScriptRoot "..\node_modules\@tauri-apps\cli\tauri.js"
& node $tauriCli @args
exit $LASTEXITCODE
