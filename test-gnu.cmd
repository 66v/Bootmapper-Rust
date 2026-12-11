@echo off
rem Run the tests with the Windows GNU toolchain (x86_64-pc-windows-gnu).
rem
rem The GUI crate's tests link the same libraries as the GUI, so they need the
rem dlltool stand-in just like build-gnu.cmd. This script builds it first and
rem puts it on PATH for the test run only.
rem
rem Usage:  test-gnu.cmd              (cargo test for the whole workspace)
rem         test-gnu.cmd -p bm-core   (extra arguments go to cargo test)

setlocal
set "ROOT=%~dp0"

rem Use cargo from the default rustup location when it is not on PATH.
where cargo >nul 2>nul || set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

cargo build --release --manifest-path "%ROOT%tools\dlltool-shim\Cargo.toml" || exit /b 1
set "PATH=%ROOT%tools\dlltool-shim\target\release;%PATH%"
cargo test --manifest-path "%ROOT%Cargo.toml" %* || exit /b 1
