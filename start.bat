@echo off
rem Memory palace: fetch the newest version, build it and start it.
rem Pass a folder to open it; without one a folder picker asks.
cd /d "%~dp0"
where git >nul 2>nul && (git checkout -q main & git pull -q --ff-only origin main)
cargo run --release -- %*
if errorlevel 1 pause
