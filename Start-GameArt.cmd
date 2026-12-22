@echo off
setlocal
cd /d "%~dp0"
set "APP=target\release\gameart.exe"
if defined CARGO_TARGET_DIR set "APP=%CARGO_TARGET_DIR%\release\gameart.exe"
if not exist "%APP%" (
  echo Build the desktop app first. See README.md.
  pause
  exit /b 1
)
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $expected=(Get-Content -Raw -LiteralPath 'apps/desktop/src-tauri/tauri.conf.json' -Encoding UTF8 | ConvertFrom-Json).version; if ((Get-Item -LiteralPath $env:APP).VersionInfo.ProductVersion -ne $expected) { exit 1 }"
if errorlevel 1 (
  echo Version mismatch. Rebuild the desktop app and check CARGO_TARGET_DIR.
  pause
  exit /b 1
)
tasklist /fi "imagename eq gameart.exe" /nh | findstr /i /b "gameart.exe" >nul
if not errorlevel 1 (
  echo GameArt is already running. Close the old window first to start an updated build.
  pause
  exit /b 0
)
rem Bootstrap the settings reader with any installed environment. The helper
rem will use only the selected backend's interpreter for probes and ComfyUI.
set "PY=.runtime\venv\Scripts\python.exe"
if not exist "%PY%" set "PY=.runtime\venv-cpu\Scripts\python.exe"
if not exist "%PY%" set "PY=.runtime\venv-xpu\Scripts\python.exe"
if not exist "%PY%" goto desktop
if not exist ".runtime\ComfyUI\main.py" goto desktop
rem A preflight failure must never prevent simulation or local project management.
"%PY%" -B -X utf8 scripts\comfy_runtime.py auto
if errorlevel 1 (
  echo Check ComfyUI settings before generating. Press any key to open GameArt.
  pause
)
:desktop
start "" "%APP%"
