# Windows + NVIDIA, explicit installation only. No global Python or driver changes.
[CmdletBinding()]
param(
    [string] $Python = 'python',
    [string] $Model
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $root '.runtime'
$comfy = Join-Path $runtime 'ComfyUI'
$venv = Join-Path $runtime 'venv'
$py = Join-Path $venv 'Scripts/python.exe'
$constraints = Join-Path $PSScriptRoot 'comfy-constraints.txt'
$mainName = 'flux-2-klein-4b.safetensors'
$mainSha = 'ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343'
$revision = '5b3abca5c0dc1ecd4eaf3340868d09063fc1c965'

function Assert-PlainPath([string] $Path) {
    $current = [IO.Path]::GetFullPath($Path)
    if ($current -notmatch '^[A-Za-z]:[\\/]') { throw 'Use a local drive' }
    while ($current) {
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -Force -LiteralPath $current
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
                throw "Reparse point rejected: $current"
            }
        }
        $current = Split-Path -Parent $current
    }
}

function Assert-ModelFile([string] $Path, [long] $Size, [string] $Sha) {
    Assert-PlainPath $Path
    $file = Get-Item -LiteralPath $Path
    if ($file.PSIsContainer -or $file.Length -ne $Size -or
        (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Sha) {
        throw "Unexpected file length or SHA-256: $Path"
    }
    Write-Host "Verified $($file.Name) ($Size bytes)"
}

function Install-KleinFile([string] $Relative, [long] $Size, [string] $Sha) {
    $target = Join-Path $comfy "models/$Relative"
    Assert-PlainPath $target
    if (Test-Path -LiteralPath $target) {
        Assert-ModelFile $target $Size $Sha
        return
    }
    $url = "https://huggingface.co/Comfy-Org/Flux-2-Klein-4B/resolve/$revision/split_files/$Relative"
    $temp = "$target.$([guid]::NewGuid()).part"
    & curl.exe --fail --location --proto '=https' --retry 3 --connect-timeout 15 --output $temp $url
    if ($LASTEXITCODE) { throw "Download failed. Incomplete file: $temp" }
    Assert-ModelFile $temp $Size $Sha
    [IO.File]::Move($temp, $target)
}

if (!$Model) {
    $Model = Join-Path $HOME "Downloads/$mainName"
    if (!(Test-Path -LiteralPath $Model)) { $Model = Join-Path $root $mainName }
}
if ((Split-Path -Leaf $Model) -cne $mainName) { throw "Expected $mainName" }
Assert-PlainPath ($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Model))
$Model = (Get-Item -LiteralPath $Model).FullName
Assert-ModelFile $Model 7751105712 $mainSha
Assert-PlainPath $comfy
Assert-PlainPath $py
if (!(Test-Path -LiteralPath $runtime)) {
    New-Item -ItemType Directory -Path $runtime | Out-Null
}
if (!(Test-Path -LiteralPath $comfy)) {
    & git clone --depth 1 --branch v0.49.0 https://github.com/Comfy-Org/ComfyUI.git $comfy
    if ($LASTEXITCODE) { throw 'ComfyUI clone failed' }
}
$commit = & git -C $comfy rev-parse HEAD
if ($LASTEXITCODE -or $commit -ne '81ede5430d11d1b4020e8bf0d84fbf990896696e') {
    throw 'Unexpected ComfyUI version. Expected v0.49.0'
}
& git -C $comfy diff --quiet HEAD --
if ($LASTEXITCODE) { throw 'Local ComfyUI files changed. Check them before continuing.' }

$target = Join-Path $comfy "models/diffusion_models/$mainName"
Assert-PlainPath $target
if (Test-Path -LiteralPath $target) {
    Assert-ModelFile $target 7751105712 $mainSha
} else {
    # Same NTFS volume. The original is neither moved nor downloaded.
    New-Item -ItemType HardLink -Path $target -Target $Model | Out-Null
}
if (!(Test-Path -LiteralPath $venv)) {
    & $Python -c 'import sys; sys.exit(sys.version_info[:2] != (3, 12))'
    if ($LASTEXITCODE) { throw 'Pass a Python 3.12 executable with -Python' }
    & $Python -m venv $venv
    if ($LASTEXITCODE) { throw 'Virtual environment creation failed' }
}
& $py -c 'import sys; sys.exit(sys.prefix == sys.base_prefix or sys.version_info[:2] != (3, 12))'
if ($LASTEXITCODE) { throw 'Expected a Python 3.12 virtual environment' }
& $py -m pip install -c $constraints torch torchvision --index-url https://download.pytorch.org/whl/cu130
if ($LASTEXITCODE) { throw 'PyTorch CUDA installation failed' }
& $py -m pip install -c $constraints -r (Join-Path $comfy 'requirements.txt')
if ($LASTEXITCODE) { throw 'ComfyUI dependencies failed' }
& $py -m pip check
if ($LASTEXITCODE) { throw 'Inconsistent Python dependencies' }
& $py -c 'import torch; print(torch.__version__, torch.cuda.get_device_name(0))'
if ($LASTEXITCODE) { throw 'Check NVIDIA GPU driver and CUDA runtime' }

Install-KleinFile 'text_encoders/qwen_3_4b.safetensors' 8044982048 '6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a'
Install-KleinFile 'vae/flux2-vae.safetensors' 336211292 '868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3'
Write-Host 'Setup complete. Run scripts/Start-Comfy.ps1 in a separate terminal.'
