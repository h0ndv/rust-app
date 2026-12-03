$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# The port lives in `build.devUrl`; `security_config.rs` asserts that the dev
# CSP uses the same one, so this script and the app cannot drift apart.
$config = Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$port = ([Uri]$config.build.devUrl).Port
if ($port -le 0) {
    throw 'build.devUrl must include an explicit port'
}

$tailwind = Join-Path (Get-Location).Path 'tools\tailwindcss.exe'
& $tailwind -i assets\tailwind.css -o assets\app.css --minify
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$watcher = Start-Job -ScriptBlock {
    param($Root)
    Set-Location $Root
    & (Join-Path $Root 'tools\tailwindcss.exe') -i assets\tailwind.css -o assets\app.css --minify --watch
} -ArgumentList (Get-Location).Path

try {
    dx serve --port $port --interactive false
    $code = $LASTEXITCODE
}
finally {
    Stop-Job $watcher -ErrorAction SilentlyContinue
    Remove-Job $watcher -Force -ErrorAction SilentlyContinue
}

exit $code
