@echo off
setlocal
cd /d "%~dp0"
set "APP=target\desktop-052\release\gameart.exe"
if not exist "%APP%" set "APP=target\desktop-051\release\gameart.exe"
if not exist "%APP%" set "APP=target\desktop-05\release\gameart.exe"
if not exist "%APP%" set "APP=target\desktop-04\release\gameart.exe"
if not exist "%APP%" set "APP=target\desktop-03\release\gameart.exe"
if not exist "%APP%" set "APP=target\desktop\release\gameart.exe"
if not exist "%APP%" set "APP=target\release\gameart.exe"
if not exist "%APP%" (
  echo Build the desktop app first. See README.md.
  pause
  exit /b 1
)
set "HF_HUB_OFFLINE=1"
set "PY=.runtime\venv\Scripts\python.exe"
if not exist "%PY%" goto desktop
if not exist ".runtime\ComfyUI\main.py" goto desktop
rem The quick launcher is for the bundled local environment on port 8188.
"%PY%" -c "import socket; s=socket.socket(); s.settimeout(1); exit(s.connect_ex(('127.0.0.1',8188))!=0)"
if not errorlevel 1 goto desktop
start "GameArt - ComfyUI (Ctrl+C to stop)" /min "%PY%" -u .runtime\ComfyUI\main.py --listen 127.0.0.1 --port 8188 --offline --disable-auto-launch --disable-all-custom-nodes --disable-metadata --disable-product-tips
echo Waiting for local ComfyUI...
"%PY%" -c "import socket,time; ready=any(socket.socket().connect_ex(('127.0.0.1',8188))==0 or time.sleep(1) for i in range(25)); exit(not ready)"
if errorlevel 1 echo ComfyUI is not ready yet. Check the server window and repeat diagnostics.
:desktop
tasklist /fi "imagename eq gameart.exe" /nh | findstr /i /b "gameart.exe" >nul
if not errorlevel 1 (
  echo GameArt is already running. Close the old window first to start an updated build.
  pause
  exit /b 0
)
start "" "%APP%"
