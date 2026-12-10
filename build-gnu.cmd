@echo off
rem Build everything with the Windows GNU toolchain (x86_64-pc-windows-gnu).
rem
rem The GUI's dependencies need dlltool.exe to create import libraries. The one
rem that rustup ships cannot run without a GNU assembler, so this script first
rem builds a small stand-in (tools\dlltool-shim) and puts it on PATH for the
rem build. Nothing is installed and your own PATH is not changed.
rem
rem Usage:  build-gnu.cmd            (release build of the whole workspace)
rem         build-gnu.cmd -p bm-gui  (extra arguments go to cargo build)

setlocal
set "ROOT=%~dp0"

rem Use cargo from the default rustup location when it is not on PATH.
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

cargo build --release --manifest-path "%ROOT%tools\dlltool-shim\Cargo.toml" || exit /b 1
set "PATH=%ROOT%tools\dlltool-shim\target\release;%PATH%"
cargo build --release --manifest-path "%ROOT%Cargo.toml" %* || exit /b 1

echo.
echo Built: %ROOT%target\release\bootmapper.exe (GUI), %ROOT%target\release\bm.exe (command line)
