#requires -Version 7.0
# Exercise local verification and registration with tiny files and mocked probes.
param([switch] $MockOnly)
$ErrorActionPreference = 'Stop'

function Assert-SetupFailure([string[]] $Expected, [scriptblock] $Run) {
    try { & $Run }
    catch {
        $message = $_.Exception.Message
        foreach ($part in $Expected) {
            if (!$message.Contains($part)) { throw "Expected $part in $message" }
        }
        return
    }
    throw "Setup should have failed with $($Expected[0])"
}

# Only inspect PowerShell metadata. The mock-only path neither creates files
# nor invokes the installer. Full registration, copy and hard-link tests run by default.
$parameters = (Get-Command "$PSScriptRoot/Setup-Comfy.ps1").Parameters
foreach ($option in 'VerifyOnly','VerifyInstalled','CheckPython','RegisterOnly','RuntimeOnly') {
    if (!$parameters.ContainsKey($option)) { throw "Missing installation option $option" }
}
& {
    function Invoke-RestMethod {
        param($Uri, $Method, [switch] $NoProxy, $MaximumRedirection, $TimeoutSec)
        if ($Uri -ne 'http://127.0.0.1:8189/system_stats' -or $Method -ne 'Get' -or
            !$NoProxy -or $MaximumRedirection -ne 0 -or $TimeoutSec -ne 5) { throw 'Unexpected request' }
        if ($offline) { throw 'offline' }
        @{ system = @{ comfyui_version = $version } }
    }
    $check = { & "$PSScriptRoot/Start-Comfy.ps1" -CheckServer -Port 8189 6>$null }
    $offline = $false
    $version = '0.49.0'
    & $check
    foreach ($version in '0.48.0','0.49.1',$null) { Assert-SetupFailure 'VERSION_MISMATCH' $check }
    $offline = $true
    Assert-SetupFailure 'SERVER_OFFLINE' $check
}
Write-Host 'Setup options and mocked shared server checks passed.'
if ($MockOnly) { return }

$parent = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$name = "gameart-models-$([guid]::NewGuid())"
$fixture = (New-Item -ItemType Directory -Path (Join-Path $parent $name)).FullName
try {
    $scripts = (New-Item -ItemType Directory -Path "$fixture/scripts").FullName
    $source = (New-Item -ItemType Directory -Path "$fixture/모델 파일").FullName
    $setup = Join-Path $scripts 'Setup-Comfy.ps1'
    Copy-Item -LiteralPath "$PSScriptRoot/Setup-Comfy.ps1" -Destination $setup
    $manifest = Get-Content -LiteralPath "$PSScriptRoot/models.json" -Raw | ConvertFrom-Json
    if ($manifest.Count -ne 3) { throw 'Expected three models' }
    foreach ($item in $manifest) {
        if ($item.filename -notmatch '^[\w.-]+\.safetensors$' -or $item.subdir -notmatch '^\w+$') {
            throw 'Unexpected model path'
        }
        $bytes = [Text.Encoding]::UTF8.GetBytes("fixture-$($item.subdir)")
        $item.bytes = $bytes.Length
        $inputStream = [IO.MemoryStream]::new($bytes)
        try { $item.sha256 = (Get-FileHash -InputStream $inputStream -Algorithm SHA256).Hash.ToLowerInvariant() }
        finally { $inputStream.Dispose() }
    }
    $manifest | ConvertTo-Json | Set-Content -LiteralPath "$scripts/models.json" -Encoding utf8

    $verify = { & $setup -VerifyOnly -ModelDir $source 6>$null }
    Assert-SetupFailure (@('MODEL_MISSING') + $manifest.filename + $manifest.url) $verify
    $first = Join-Path $source $manifest[0].filename
    [IO.File]::WriteAllText("$first.part", 'partial')
    Assert-SetupFailure 'PARTIAL_FILE' $verify
    [IO.File]::Move("$first.part", $first)
    Assert-SetupFailure 'SIZE_MISMATCH' $verify
    [IO.File]::WriteAllText($first, 'x' * $manifest[0].bytes)
    Assert-SetupFailure 'HASH_MISMATCH' $verify
    [IO.File]::WriteAllText($first, '<!doctype html><html>Download page</html>')
    Assert-SetupFailure 'HTML_RESPONSE' $verify
    [IO.File]::WriteAllText($first, 'version https://git-lfs.github.com/spec/v1')
    Assert-SetupFailure 'MODEL_POINTER' $verify

    foreach ($item in $manifest) {
        [IO.File]::WriteAllText((Join-Path $source $item.filename), "fixture-$($item.subdir)")
    }
    & $verify
    # A flat download folder passes content checks but cannot be used by the loaders.
    Assert-SetupFailure (@('MODEL_MISSING') + $manifest.subdir) {
        & $setup -VerifyInstalled -ModelDir $source 6>$null
    }
    Assert-SetupFailure 'PYTHON_REQUIRED' {
        & $setup -CheckPython -Python (Join-Path $fixture 'missing.exe')
    }
    # Import the script's functions into an isolated scope through the read-only path.
    & {
        . $setup -VerifyOnly -ModelDir $source 6>$null
        $aliasFile = Join-Path $fixture 'Microsoft/WindowsApps/python.exe'
        $validFile = Join-Path $fixture 'python.exe'
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($aliasFile))
        [IO.File]::WriteAllText($aliasFile, '')
        [IO.File]::WriteAllText($validFile, '')
        function Get-PythonCandidates { $aliasFile; $validFile }
        $probes = [Collections.Generic.List[string]]::new()
        function Read-PythonIdentity([string] $Executable) { $probes.Add($Executable); $identity }
        $identity = 'cpython 3 12 win-amd64 0'
        if ((Get-SetupPython) -ne $validFile -or $probes.Count -ne 1 -or $probes[0] -ne $validFile) {
            throw 'WindowsApps alias was selected or executed'
        }
        if (Test-PythonRuntime $validFile -RequireVenv) { throw 'Base Python accepted as venv' }
        $identity = 'cpython 3 12 win-amd64 1'
        if (!(Test-PythonRuntime $validFile -RequireVenv)) { throw 'Valid venv rejected' }
        foreach ($identity in 'cpython 3 12 win32 1','cpython 3 12 win-arm64 1',
                              'pypy 3 12 win-amd64 1','cpython 3 13 win-amd64 1') {
            Assert-SetupFailure 'PYTHON_REQUIRED' { Get-SetupPython }
            if (Test-PythonRuntime $validFile -RequireVenv) { throw 'Invalid venv accepted' }
        }
    }
    if (Test-Path -LiteralPath "$fixture/.runtime") { throw 'Verification created a runtime' }

    $comfy = (New-Item -ItemType Directory -Path "$fixture/.runtime/ComfyUI" -Force).FullName
    [IO.File]::WriteAllText("$comfy/main.py", '')
    [void][IO.Directory]::CreateDirectory("$fixture/.runtime/venv-cpu")
    Assert-SetupFailure 'PYTHON_VENV' { & $setup -CheckPython -Backend cpu -Python 'missing.exe' }
    $copy = { & $setup -RegisterOnly -ModelDir $source -CopyModels 6>$null }
    $last = Join-Path $source $manifest[-1].filename
    [IO.File]::Move($last, "$last.part")
    Assert-SetupFailure 'PARTIAL_FILE' $copy
    if (Test-Path -LiteralPath "$comfy/models") { throw 'Partial registration on preflight failure' }
    [IO.File]::Move("$last.part", $last)
    & $copy
    & $setup -VerifyOnly -ModelDir "$comfy/models" 6>$null
    & $setup -VerifyInstalled 6>$null
    & $setup -VerifyInstalled -ModelDir "$comfy/models" 6>$null
    $target = Join-Path "$comfy/models" $manifest[0].subdir $manifest[0].filename
    [IO.File]::WriteAllText($first, 'changed')
    Assert-SetupFailure 'SIZE_MISMATCH' $verify
    & $setup -RegisterOnly 6>$null  # The registered copy must work without its download.
    [IO.File]::WriteAllText($first, "fixture-$($manifest[0].subdir)")
    [IO.File]::WriteAllText($target, 'bad')
    Copy-Item -LiteralPath $first -Destination "$comfy/models"
    Assert-SetupFailure 'SIZE_MISMATCH' { & $setup -VerifyInstalled -ModelDir "$comfy/models" 6>$null }
    Assert-SetupFailure 'SIZE_MISMATCH' $copy
    if ([IO.File]::ReadAllText($target) -ne 'bad') { throw 'Conflicting target was replaced' }
    Remove-Item -LiteralPath $target
    & $setup -RegisterOnly -ModelDir $source 6>$null
    [IO.File]::WriteAllText($first, 'linked')
    if ([IO.File]::ReadAllText($target) -ne 'linked') { throw 'Expected same-volume hard link' }
    if (Test-Path -LiteralPath "$fixture/.runtime/venv") { throw 'Registration created a venv' }
    Write-Host 'Model registration and Python selection passed.'
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).ProviderPath
    if ($resolved -ne (Join-Path $parent $name) -or (Get-Item -LiteralPath $resolved).LinkType) {
        throw 'Unexpected fixture path'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
