#Requires -Version 7.0
# Run in a dedicated terminal. Ctrl+C stops this instance only.
[CmdletBinding(DefaultParameterSetName='Start')]
param(
    [Parameter(ParameterSetName='Start')]
    [Parameter(ParameterSetName='Check')]
    [Parameter(ParameterSetName='List')]
    [ValidateSet('cuda', 'cpu', 'xpu')] [string] $Backend = 'cuda',
    [Parameter(ParameterSetName='Start')]
    [Parameter(ParameterSetName='Server')]
    [ValidateRange(1, 65535)] [int] $Port = 8188,
    [Parameter(ParameterSetName='Start')]
    [string] $ModelDir,
    [Parameter(ParameterSetName='Start')]
    [switch] $LowMemory,
    [Parameter(ParameterSetName='Start')]
    [Parameter(ParameterSetName='Check')]
    [ValidateRange(0, 65535)] [int] $CudaDevice,
    [Parameter(Mandatory, ParameterSetName='List')] [switch] $ListDevices,
    [Parameter(Mandatory, ParameterSetName='Server')] [switch] $CheckServer,
    [Parameter(Mandatory, ParameterSetName='Check')] [switch] $CheckOnly
)
$ErrorActionPreference = 'Stop'
foreach ($action in 'CheckServer','CheckOnly','ListDevices') {
    if ($PSBoundParameters.ContainsKey($action) -and !$PSBoundParameters[$action]) {
        throw "Invalid switch -$action"
    }
}
if ($CheckServer) {
    # Shared-server check needs no local runtime, model files or device probes.
    try {
        $stats = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/system_stats" -Method Get `
            -NoProxy -MaximumRedirection 0 -TimeoutSec 5
    } catch {
        throw "SERVER_OFFLINE · 127.0.0.1의 $Port 포트에서 ComfyUI 응답을 확인할 수 없습니다."
    }
    $version = $stats.system.comfyui_version
    if ($version -isnot [string] -or $version -cne '0.49.0') {
        throw "VERSION_MISMATCH · $Port 포트에 ComfyUI 0.49.0이 필요합니다. 다른 포트나 별도 설치를 사용하세요."
    }
    Write-Host "ComfyUI 0.49.0 · 127.0.0.1:$Port 버전 확인 완료. 장치, 모델과 노드는 앱에서 별도로 확인하세요."
    return
}
$runtime = Join-Path (Split-Path -Parent $PSScriptRoot) '.runtime'
if (!$PSBoundParameters.ContainsKey('Backend') -and $env:GAMEART_BACKEND) {
    $Backend = $env:GAMEART_BACKEND
}
$Backend = $Backend.ToLowerInvariant()
if ($Backend -notin 'cuda', 'cpu', 'xpu') { throw 'Expected -Backend cuda, cpu or xpu.' }
if ($Backend -ne 'cuda' -and $PSBoundParameters.ContainsKey('CudaDevice')) {
    throw '-CudaDevice requires -Backend cuda.'
}
$environment = if ($Backend -eq 'cuda') { 'venv' } else { "venv-$Backend" }
$python = Join-Path $runtime "$environment/Scripts/python.exe"
$main = Join-Path $runtime 'ComfyUI/main.py'
if (!(Test-Path -LiteralPath $python) -or !(Test-Path -LiteralPath $main)) {
    throw "Run scripts/Setup-Comfy.ps1 -RuntimeOnly -Backend $Backend first."
}
$options = @('start', '--port', $Port)
if ($ListDevices) { $options = @('list') }
if ($CheckOnly) { $options = @('check') }
$options += @('--backend', $Backend)
if ($LowMemory) { $options += '--low-memory' }
if ($PSBoundParameters.ContainsKey('CudaDevice')) { $options += @('--cuda-device', $CudaDevice) }
if ($ModelDir) {
    $options += @('--model-dir', $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ModelDir))
}
& $python -B -X utf8 (Join-Path $PSScriptRoot 'comfy_runtime.py') @options
if ($LASTEXITCODE) { throw "ComfyUI preflight or startup failed ($LASTEXITCODE)." }
