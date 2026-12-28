@echo off
rem Build tjcleaner on Windows: CLI + GUI (release, locked deps)
rem Prerequisite: Rust 1.85+  (https://www.rust-lang.org/tools/install)
setlocal
cargo build --release --locked -p tjcleaner-cli -p tjcleaner-gui
if errorlevel 1 (
  echo BUILD FAILED
  exit /b 1
)
echo.
echo Built:
echo   target\release\tjcleaner.exe        (CLI, ~2 MB)
echo   target\release\tjcleaner-gui.exe    (GUI)
echo.
echo Try:  target\release\tjcleaner.exe oneclick
echo       target\release\tjcleaner-gui.exe
endlocal
