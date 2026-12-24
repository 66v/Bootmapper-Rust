@echo off
rem Build the release and collect only the files needed to run it into dist\.
rem
rem Output:  dist\bootmapper-<version>-windows-x64\      (folder)
rem          dist\bootmapper-<version>-windows-x64.zip  (the same folder, zipped)
rem
rem The version comes from Cargo.toml ([workspace.package] version), read back
rem from the built bm.exe so that the folder name always matches the programs.
rem Both programs need only DLLs that ship with Windows; nothing else is copied.

setlocal
set "ROOT=%~dp0"

call "%ROOT%build-gnu.cmd" || exit /b 1

set "VERFILE=%TEMP%\bootmapper-dist-version.txt"
"%ROOT%target\release\bm.exe" --version > "%VERFILE%" || exit /b 1
set /p VERLINE=<"%VERFILE%"
del "%VERFILE%"
rem bm --version prints "bm <version>".
set "VERSION=%VERLINE:~3%"
if "%VERSION%"=="" (
    echo Could not read the version from bm.exe.
    exit /b 1
)

set "NAME=bootmapper-%VERSION%-windows-x64"
set "OUT=%ROOT%dist\%NAME%"

if exist "%OUT%" rmdir /s /q "%OUT%"
if exist "%OUT%.zip" del "%OUT%.zip"
mkdir "%OUT%" || exit /b 1

copy /y "%ROOT%target\release\bootmapper.exe" "%OUT%\" >nul || exit /b 1
copy /y "%ROOT%target\release\bm.exe" "%OUT%\" >nul || exit /b 1
copy /y "%ROOT%README.md" "%OUT%\" >nul || exit /b 1
copy /y "%ROOT%CHANGELOG.md" "%OUT%\" >nul || exit /b 1
copy /y "%ROOT%LICENSE" "%OUT%\" >nul || exit /b 1

rem tar.exe ships with Windows 10 1803 and later; -a picks zip from the extension.
rem Call it by full path: GNU tar from Git for Windows may come first on PATH,
rem and it reads "D:\..." as a remote host name.
"%SystemRoot%\System32\tar.exe" -a -c -f "%OUT%.zip" -C "%ROOT%dist" "%NAME%" || exit /b 1

rem Also put the two programs straight under dist\, replacing the earlier ones,
rem so that one shortcut to dist\bootmapper.exe always starts the latest build.
rem A running program cannot be replaced, so stop with a hint in that case.
for %%f in (bootmapper.exe bm.exe) do (
    copy /y "%OUT%\%%f" "%ROOT%dist\" >nul || (
        echo Could not replace dist\%%f. Close the program and run dist.cmd again.
        exit /b 1
    )
)

echo.
echo Release %VERSION%:
echo   %OUT%\
echo   %OUT%.zip
echo   %ROOT%dist\bootmapper.exe, bm.exe  (latest, for shortcuts)
