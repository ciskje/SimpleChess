@echo off
rem SimpleChess launcher for Windows: release build or run only,
rem no version bump, no publish. Mirrors run.sh.
rem Usage:
rem   run.bat                 open the window
rem   run.bat --selfcheck     headless checks
rem   run.bat --diag          per-engine bench
rem   run.bat --match ember random --games 2 --depth 3
setlocal
cd /d "%~dp0"
if defined USERPROFILE set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if defined HOME set "PATH=%HOME%\.cargo\bin;%PATH%"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%TEMP%\simplechess-target"
where cargo >nul 2>&1
if errorlevel 1 (
    echo error: cargo not found. Install Rust: https://rustup.rs 1>&2
    exit /b 1
)
cargo run --release -- %*
exit /b %ERRORLEVEL%
