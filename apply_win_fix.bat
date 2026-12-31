@echo off
setlocal
cd /d "%~dp0"

echo ==================================================
echo   Ostinato v6.20.0 Desktop - Clean Release Build
echo ==================================================

taskkill /F /IM ostinato.exe >nul 2>&1
cargo clean -p ostinato
cargo build --release
if errorlevel 1 (
    echo [ERROR] Oshibka sborki cargo build --release!
    pause
    exit /b 1
)

ie4uinit.exe -show
echo.
echo [OK] Gotovo! Zapuskayu target\release\ostinato.exe...
start "" "target\release\ostinato.exe"
