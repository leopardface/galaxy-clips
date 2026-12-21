@echo off
cd /d "%~dp0"
cargo build --locked --release --target x86_64-pc-windows-msvc || goto fail
copy /Y target\x86_64-pc-windows-msvc\release\galaxy-clips.exe GalaxyClipsRust.exe || goto fail
set "NSIS=makensis.exe"
if exist "%ProgramFiles(x86)%\NSIS\makensis.exe" set "NSIS=%ProgramFiles(x86)%\NSIS\makensis.exe"
"%NSIS%" Setup.nsi || goto fail
echo Built GalaxyClips-Rust-Setup.exe
if not defined CI pause
exit /b 0
:fail
echo See README.md and the first error above.
if not defined CI pause
exit /b 1
