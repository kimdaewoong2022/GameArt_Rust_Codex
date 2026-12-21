# Run in a dedicated terminal. Ctrl+C stops this instance only.
[CmdletBinding()]
param([ValidateRange(1, 65535)] [int] $Port = 8188)
$ErrorActionPreference = 'Stop'
$runtime = Join-Path (Split-Path -Parent $PSScriptRoot) '.runtime'
$python = Join-Path $runtime 'venv/Scripts/python.exe'
$main = Join-Path $runtime 'ComfyUI/main.py'
if (!(Test-Path -LiteralPath $python) -or !(Test-Path -LiteralPath $main)) {
    throw 'Run scripts/Setup-Comfy.ps1 first.'
}
$previous = $env:HF_HUB_OFFLINE
try {
    $env:HF_HUB_OFFLINE = '1'
    & $python -u $main --listen 127.0.0.1 --port $Port --offline --disable-auto-launch --disable-all-custom-nodes --disable-metadata --disable-product-tips
    if ($LASTEXITCODE) { throw "ComfyUI exited with code $LASTEXITCODE" }
} finally {
    $env:HF_HUB_OFFLINE = $previous
}
