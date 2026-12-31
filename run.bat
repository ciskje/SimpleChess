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
rem Default target dir: set below, at :have_toolchain, once the
rem toolchain is known - MSVC and gnu must never share one target dir
rem (mixed artifacts corrupt fingerprints/build-script outputs; the
rem MSVC build then fails on missing OUT_DIR files such as
rem rustversion's version.expr - see TODO.md, build row 2026-12-30).
rem An already-set CARGO_TARGET_DIR in the environment always wins.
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
rem Toolchain-dependent default target dir (only when the user has
rem not set CARGO_TARGET_DIR): MSVC keeps the shared lot cache
rem (%TEMP%\opencode\simplechess-target); the gnu fallback gets its
rem own dir (%TEMP%\opencode\simplechess-target-gnu) so the two
rem toolchains' artifacts never mix in one directory.
if not defined CARGO_TARGET_DIR (
    if defined TOOLCHAIN_ARGS (
        set "CARGO_TARGET_DIR=%TEMP%\opencode\simplechess-target-gnu"
    ) else (
        set "CARGO_TARGET_DIR=%TEMP%\opencode\simplechess-target"
    )
)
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
rem cl.exe lives under VC\Tools\MSVC\<version>\bin\Hostx64\x64, so the
rem -find pattern must include the VC\Tools\ prefix ("MSVC\**\..." alone
rem never matches); the component id is VC.Tools.x86.x64 (not x86_64).
rem The query must NOT run inside a FOR /F backquoted command: cmd splits
rem the quoted vswhere path there and tries to run "C:\Program", so the
rem old line silently matched nothing. Run it direct, capture to a temp
rem file, and read the file with FOR /F instead.
set "VSWHERE_OUT=%TEMP%\simplechess-vswhere-%RANDOM%.txt"
"%VSWHERE%" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find "VC\Tools\MSVC\**\bin\Hostx64\x64\cl.exe" > "%VSWHERE_OUT%" 2>nul
if exist "%VSWHERE_OUT%" for /f "usebackq delims=" %%i in ("%VSWHERE_OUT%") do set "HAVE_MSVC=%%i"
del /f /q "%VSWHERE_OUT%" >nul 2>&1
if defined HAVE_MSVC echo info: MSVC build tools found at %HAVE_MSVC%, using the default MSVC toolchain. 1>&2
if defined HAVE_MSVC exit /b 0
rem Fallback for installs that do not report the component above: look for
rem the same cl.exe path without the -requires filter.
"%VSWHERE%" -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\cl.exe" > "%VSWHERE_OUT%" 2>nul
if exist "%VSWHERE_OUT%" for /f "usebackq delims=" %%i in ("%VSWHERE_OUT%") do set "HAVE_MSVC=%%i"
del /f /q "%VSWHERE_OUT%" >nul 2>&1
if defined HAVE_MSVC echo info: MSVC build tools found at %HAVE_MSVC%, using the default MSVC toolchain. 1>&2
exit /b 0
:find_gnu
set "GNU_TOOLCHAIN="
for /f "tokens=1" %%t in ('rustup toolchain list 2^>nul ^| findstr "pc-windows-gnu"') do set "GNU_TOOLCHAIN=%%t"
exit /b 0
