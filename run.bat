@echo off
rem SimpleChess launcher for Windows: release build or run only,
rem no version bump, no publish. Mirrors run.sh.
rem Usage:
rem   run.bat                 open the window
rem   run.bat --selfcheck     headless checks
rem   run.bat --diag          per-engine bench
rem   run.bat --match ember random --games 2 --depth 3
rem
rem Toolchain: MSVC when the Visual Studio C++ build tools are installed,
rem otherwise the gnu (MinGW) toolchain. macOS/Linux are unaffected:
rem run.sh never reads this file.
setlocal
cd /d "%~dp0"
if defined USERPROFILE set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
if defined HOME set "PATH=%HOME%\.cargo\bin;%PATH%"
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%TEMP%\simplechess-target"
where cargo >nul 2>&1
if errorlevel 1 (
    echo error: cargo not found. Install Rust: https://rustup.rs 1>&2
    if not defined CI pause
    exit /b 1
)
set "TOOLCHAIN_ARGS="
where cl.exe >nul 2>&1
if not errorlevel 1 goto :have_toolchain
call :find_msvc
if defined HAVE_MSVC goto :have_toolchain
call :find_gnu
if defined GNU_TOOLCHAIN (
    echo info: MSVC build tools not found, using gnu toolchain %GNU_TOOLCHAIN%. 1>&2
    set "TOOLCHAIN_ARGS=+%GNU_TOOLCHAIN%"
    goto :have_toolchain
)
echo error: MSVC build tools not found - no cl.exe and no Visual Studio C++ install - 1>&2
echo error: and no gnu toolchain is installed. 1>&2
echo error: either install "Desktop development with C++" via the Visual Studio Build Tools, 1>&2
echo error: or run: rustup toolchain install stable-x86_64-pc-windows-gnu 1>&2
if not defined CI pause
exit /b 1
:have_toolchain
cargo %TOOLCHAIN_ARGS% run --release -- %*
set "EXITCODE=%ERRORLEVEL%"
if not "%EXITCODE%"=="0" (
    echo error: cargo run failed with exit code %EXITCODE% 1>&2
    if not defined CI pause
)
exit /b %EXITCODE%
rem --- subroutines (callers resume after call) ---
:find_msvc
set "HAVE_MSVC="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" exit /b 0
for /f "usebackq delims=" %%i in (`"%VSWHERE%" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find "MSVC\**\bin\Hostx64\x64\cl.exe" 2^>nul`) do set "HAVE_MSVC=1"
exit /b 0
:find_gnu
set "GNU_TOOLCHAIN="
for /f "tokens=1" %%t in ('rustup toolchain list 2^>nul ^| findstr "pc-windows-gnu"') do set "GNU_TOOLCHAIN=%%t"
exit /b 0
