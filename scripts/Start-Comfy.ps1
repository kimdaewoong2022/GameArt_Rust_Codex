# Run in a dedicated terminal. Ctrl+C stops this instance only.
[CmdletBinding(DefaultParameterSetName='Start')]
param(
    [ValidateSet('cuda', 'cpu', 'xpu')] [string] $Backend = 'cuda',
    [Parameter(ParameterSetName='Start')]
    [ValidateRange(1, 65535)] [int] $Port = 8188,
    [Parameter(ParameterSetName='Start')]
    [string] $ModelDir,
    [Parameter(ParameterSetName='Start')]
    [switch] $LowMemory,
    [Parameter(ParameterSetName='Start')]
    [Parameter(ParameterSetName='Check')]
    [ValidateRange(0, 65535)] [int] $CudaDevice,
    [Parameter(Mandatory, ParameterSetName='List')] [switch] $ListDevices,
    [Parameter(Mandatory, ParameterSetName='Check')] [switch] $CheckOnly
)
$ErrorActionPreference = 'Stop'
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
