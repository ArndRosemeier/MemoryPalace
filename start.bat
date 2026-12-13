@echo off
rem Memory palace: fetch the newest version, build it and start it.
rem Pass a folder to open it; without one a folder picker asks.
rem The clone only follows main: local changes to tracked files (a Cargo.lock
rem left by a test build) are thrown away so the update never stops on them.
rem Untracked files (target, test output) stay. Everything runs inside one
rem block, read before it starts, because the update may rewrite this file.
cd /d "%~dp0"
(
  where git >nul 2>nul && (git fetch -q origin main && git checkout -q -f main && git reset -q --hard origin/main)
  cargo run --release -- %*
  if errorlevel 1 pause
  exit /b
)
