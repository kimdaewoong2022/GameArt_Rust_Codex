#Requires -Version 7.0
# Windows x64. Each backend uses a separate venv. No model downloads or global installs.
[CmdletBinding(DefaultParameterSetName='Setup')]
param(
    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Runtime')]
    [string] $Python = 'python',

    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Runtime')]
    [ValidateSet('cuda', 'cpu', 'xpu')] [string] $Backend = 'cuda',

    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Runtime')]
    [ValidateRange(0, 65535)] [int] $CudaDevice,

    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Verify')]
    [Parameter(ParameterSetName='Register')]
    [string] $ModelDir,

    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Verify')]
    [Parameter(ParameterSetName='Register')]
    [string] $Model,

    [Parameter(ParameterSetName='Setup')]
    [Parameter(ParameterSetName='Register')]
    [switch] $CopyModels,

    [Parameter(Mandatory, ParameterSetName='Verify')] [switch] $VerifyOnly,
    [Parameter(Mandatory, ParameterSetName='Register')] [switch] $RegisterOnly,
    [Parameter(Mandatory, ParameterSetName='Runtime')] [switch] $RuntimeOnly
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$runtime = Join-Path $root '.runtime'
$comfy = Join-Path $runtime 'ComfyUI'
$Backend = $Backend.ToLowerInvariant()
if ($Backend -ne 'cuda' -and $PSBoundParameters.ContainsKey('CudaDevice')) {
    throw '-CudaDevice requires -Backend cuda.'
}
$environment = if ($Backend -eq 'cuda') { 'venv' } else { "venv-$Backend" }
$venv = Join-Path $runtime $environment
$py = Join-Path $venv 'Scripts/python.exe'
$constraints = Join-Path $PSScriptRoot 'comfy-constraints.txt'
$weights = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'models.json') | ConvertFrom-Json
$models = Join-Path $comfy 'models'
if ($weights.Count -ne 3) { throw 'Invalid model manifest' }
foreach ($weight in $weights) {
    if ($weight.subdir -cnotin 'diffusion_models','text_encoders','vae' -or
        $weight.filename -cnotmatch '^[a-z0-9_-]+\.safetensors$' -or
        $weight.sha256 -cnotmatch '^[a-f0-9]{64}$' -or $weight.bytes -le 0) {
        throw 'Invalid model manifest entry'
    }
}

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

function Assert-ModelFile([string] $Path, $Weight) {
    Assert-PlainPath $Path
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) {
        foreach ($ext in 'part','partial','tmp','crdownload','download') {
            if (Test-Path -LiteralPath "$Path.$ext") { throw "PARTIAL_FILE · $Path.$ext" }
        }
        throw "MODEL_MISSING · $Path"
    }
    $file = Get-Item -LiteralPath $Path
    if ($file.Length -ne $Weight.bytes) {
        $head = [byte[]]::new(256)
        $stream = [IO.File]::OpenRead($Path)
        try { $count = $stream.Read($head, 0, $head.Length) } finally { $stream.Dispose() }
        $text = [Text.Encoding]::UTF8.GetString($head, 0, $count).TrimStart()
        if ($text -match '^<(html|!doctype)') { throw "HTML_RESPONSE · $Path" }
        if ($text -like 'version https://git-lfs.github.com/spec/*') { throw "MODEL_POINTER · $Path" }
        throw "SIZE_MISMATCH · $Path · $($file.Length) / $($Weight.bytes) bytes"
    }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Weight.sha256) {
        throw "HASH_MISMATCH · $Path · SHA-256 $($Weight.sha256)"
    }
    Write-Host "Verified $Path ($($file.Length) bytes)"
}

function Get-ModelPlan {
    $errors = @()
    foreach ($w in $weights) {
        $name = $w.filename
        $relative = "$($w.subdir)/$name"
        $target = Join-Path $models $relative
        try {
            # Existing registrations take precedence. For verification an explicit
            # input folder must be checked on its own, even on a developer's PC.
            $source = $target
            $override = $Model -and $w.subdir -eq 'diffusion_models'
            if (!$VerifyOnly -or !($ModelDir -or $override)) { Assert-PlainPath $target }
            if (($VerifyOnly -and ($ModelDir -or $override)) -or !(Test-Path -LiteralPath $target)) {
                if ($override) {
                    $source = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Model)
                    if ([IO.Path]::GetFileName($source) -cne $name) { throw "Expected $name · $source" }
                } elseif ($ModelDir) {
                    $dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ModelDir)
                    Assert-PlainPath $dir
                    $source = Join-Path $dir $name
                    if (!(Test-Path -LiteralPath $source) -and (Test-Path -LiteralPath (Join-Path $dir $w.subdir))) {
                        $source = Join-Path $dir $relative
                    }
                } else {
                    $source = Join-Path $HOME "Downloads/$name"
                    if (!(Test-Path -LiteralPath $source) -and (Test-Path -LiteralPath (Join-Path $root $name))) {
                        $source = Join-Path $root $name
                    }
                }
            }
            Assert-ModelFile $source $w
            if ($source -ne $target -and !$VerifyOnly) {
                if (!$CopyModels -and [IO.Path]::GetPathRoot($source) -ne [IO.Path]::GetPathRoot($target)) {
                    throw '다른 드라이브에 등록하려면 -CopyModels 를 지정하세요.'
                }
                [pscustomobject]@{ Source=$source; Target=$target; Weight=$w }
            }
        } catch {
            $errors += "$($_.Exception.Message) · models/$relative · $($w.url)"
        }
    }
    if ($errors.Count) { throw ("모델 파일을 직접 준비하세요. " + [Environment]::NewLine + ($errors -join [Environment]::NewLine)) }
}

function Register-ModelFile($Entry) {
    $target = $Entry.Target
    Assert-PlainPath $target
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
    Assert-PlainPath $Entry.Source
    if ($CopyModels) {
        # Create the temporary file exclusively. Only publish a verified copy.
        $temp = "$target.$([guid]::NewGuid()).part"
        $outFile = [IO.File]::Open($temp, 'CreateNew', 'Write', 'None')
        try {
            try {
                $source = [IO.File]::OpenRead($Entry.Source)
                try { $source.CopyTo($outFile) } finally { $source.Dispose() }
            } finally { $outFile.Dispose() }
            Assert-ModelFile $temp $Entry.Weight
            [IO.File]::Move($temp, $target)
        } finally {
            if ([IO.File]::Exists($temp)) { [IO.File]::Delete($temp) }
        }
    } else {
        try {
            New-Item -ItemType HardLink -Path $target -Target $Entry.Source | Out-Null
        } catch {
            throw "하드 링크 등록 실패 · $target · 복사하려면 -CopyModels 를 지정하세요. $($_.Exception.Message)"
        }
    }
    Write-Host "Registered $target"
}

if (!$RuntimeOnly) {
    # Validate all files before creating directories, cloning, installing, or linking.
    $plan = @(Get-ModelPlan)
    if ($VerifyOnly) { return }
    if ($RegisterOnly) {
        if (!(Test-Path -LiteralPath (Join-Path $comfy 'main.py') -PathType Leaf)) {
            throw '전용 ComfyUI가 없습니다. 먼저 -RuntimeOnly 로 준비하세요.'
        }
        foreach ($entry in $plan) { Register-ModelFile $entry }
        return
    }
}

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

if (!(Test-Path -LiteralPath $venv)) {
    & $Python -c 'import sys; sys.exit(sys.version_info[:2] != (3, 12))'
    if ($LASTEXITCODE) { throw 'Pass a Python 3.12 executable with -Python' }
    & $Python -m venv $venv
    if ($LASTEXITCODE) { throw 'Virtual environment creation failed' }
}
& $py -c 'import sys; sys.exit(sys.prefix == sys.base_prefix or sys.version_info[:2] != (3, 12))'
if ($LASTEXITCODE) { throw 'Expected a Python 3.12 virtual environment' }
$wheel = if ($Backend -eq 'cuda') { 'cu130' } else { $Backend }
$temporary = $null
try {
    if ($Backend -ne 'cuda') {
        # Keep the tested base versions and every non-torch constraint unchanged.
        $pins = Get-Content -LiteralPath $constraints -Encoding utf8
        $pattern = '^(torch|torchvision)==([0-9.]+)\+cu130$'
        if (($pins -cmatch $pattern).Count -ne 2) { throw 'Unexpected torch constraints.' }
        $pins = $pins -creplace $pattern, ('$1==$2+' + $wheel)
        $temporary = [IO.Path]::GetTempFileName()
        [IO.File]::WriteAllLines($temporary, $pins, [Text.UTF8Encoding]::new($false))
        $constraints = $temporary
    }
    & $py -m pip install -c $constraints torch torchvision --index-url "https://download.pytorch.org/whl/$wheel"
    if ($LASTEXITCODE) { throw "PyTorch $Backend installation failed" }
    & $py -m pip install -c $constraints -r (Join-Path $comfy 'requirements.txt')
    if ($LASTEXITCODE) { throw 'ComfyUI dependencies failed' }
    & $py -m pip check
    if ($LASTEXITCODE) { throw 'Inconsistent Python dependencies' }
} finally {
    if ($temporary) { Remove-Item -LiteralPath $temporary -Force }
}
$deviceArgs = @{ Backend = $Backend }
if ($PSBoundParameters.ContainsKey('CudaDevice')) { $deviceArgs.CudaDevice = $CudaDevice }
& (Join-Path $PSScriptRoot 'Start-Comfy.ps1') -CheckOnly @deviceArgs

if ($RuntimeOnly) {
    Write-Host 'Runtime ready. Register local weights with -RegisterOnly -ModelDir <folder>.'
} else {
    foreach ($entry in $plan) { Register-ModelFile $entry }
    Write-Host "Setup complete. Run scripts/Start-Comfy.ps1 -Backend $Backend in a separate terminal."
}
