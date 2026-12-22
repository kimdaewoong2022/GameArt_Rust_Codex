#requires -Version 7.0
# Exercise only the local verification and registration paths with tiny files.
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
    if (Test-Path -LiteralPath "$fixture/.runtime") { throw 'Verification created a runtime' }

    $comfy = (New-Item -ItemType Directory -Path "$fixture/.runtime/ComfyUI" -Force).FullName
    [IO.File]::WriteAllText("$comfy/main.py", '')
    $copy = { & $setup -RegisterOnly -ModelDir $source -CopyModels 6>$null }
    $last = Join-Path $source $manifest[-1].filename
    [IO.File]::Move($last, "$last.part")
    Assert-SetupFailure 'PARTIAL_FILE' $copy
    if (Test-Path -LiteralPath "$comfy/models") { throw 'Partial registration on preflight failure' }
    [IO.File]::Move("$last.part", $last)
    & $copy
    & $setup -VerifyOnly -ModelDir "$comfy/models" 6>$null
    $target = Join-Path "$comfy/models" $manifest[0].subdir $manifest[0].filename
    [IO.File]::WriteAllText($first, 'changed')
    Assert-SetupFailure 'SIZE_MISMATCH' $verify
    & $setup -RegisterOnly 6>$null  # The registered copy must work without its download.
    [IO.File]::WriteAllText($first, "fixture-$($manifest[0].subdir)")
    [IO.File]::WriteAllText($target, 'bad')
    Assert-SetupFailure 'SIZE_MISMATCH' $copy
    if ([IO.File]::ReadAllText($target) -ne 'bad') { throw 'Conflicting target was replaced' }
    Remove-Item -LiteralPath $target
    & $setup -RegisterOnly -ModelDir $source 6>$null
    [IO.File]::WriteAllText($first, 'linked')
    if ([IO.File]::ReadAllText($target) -ne 'linked') { throw 'Expected same-volume hard link' }
    if (Test-Path -LiteralPath "$fixture/.runtime/venv") { throw 'Registration created a venv' }
    Write-Host 'Manual model verification and registration passed.'
} finally {
    $resolved = (Resolve-Path -LiteralPath $fixture).ProviderPath
    if ($resolved -ne (Join-Path $parent $name) -or (Get-Item -LiteralPath $resolved).LinkType) {
        throw 'Unexpected fixture path'
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}
