$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Invoke-Checked {
    param([string]$Name, [scriptblock]$Command)
    Write-Host "==> $Name"
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Name failed with exit code $LASTEXITCODE"
    }
}

$targets = rustup target list --installed
if (-not ($targets | Select-String -SimpleMatch 'wasm32-unknown-unknown')) {
    throw 'The wasm32-unknown-unknown target is missing: rustup target add wasm32-unknown-unknown'
}

Invoke-Checked 'format' { cargo fmt --all --check }
Invoke-Checked 'interface tests' { cargo test -p rust-app-ui }
Invoke-Checked 'contract tests' { cargo test -p rust-app-contracts }
Invoke-Checked 'backend tests' { cargo test -p rust-app }
Invoke-Checked 'clippy' { cargo clippy --workspace --all-targets }
Invoke-Checked 'wasm check' { cargo check -p rust-app-ui --target wasm32-unknown-unknown --features web }
Invoke-Checked 'wasm smoke build' { cargo build --tests --test wasm_smoke --target wasm32-unknown-unknown --features web }
Invoke-Checked 'desktop e2e compiles' { cargo check -p rust-app-ui --test e2e }

Write-Host 'All checks passed.'
