# Galaxy Clips Rust • 3.0 beta

This is a separate Windows x64 build of Galaxy Clips. The interface and recording controller are Rust. It loads the OBS Studio Rust 1.0.0 engine in the same process using the project's public libobs ABI. It does not start obs64.exe, use a WebSocket password, or require an existing OBS installation. OBS Studio Rust itself still contains native C/C++ components.

## GitHub updates

This beta adds Check for updates beside Settings. It reads public GitHub releases on demand. You can enter a trusted repository URL or owner/repository in the update window. The selection persists in %APPDATA%\GalaxyClips\update-repository.txt. GitHub Actions builds default to the repository that built them. Beta builds include beta and stable releases. Stable builds ignore prereleases.

Read the release notes, stop replay and finish pending transfers, then select Download and install. The app verifies the installer against GitHub's SHA-256 digest, closes and starts setup. Setup reopens the app on success. The digest checks file integrity. It cannot protect you if someone takes control of the repository. The installer is unsigned. Only use a repository you control or trust.

## Publish from Windows

1. Keep the extracted project folder for future changes. Install Git for Windows from https://git-scm.com/download/win and GitHub CLI from https://cli.github.com/. Open PUBLISH.cmd and follow the prompts. The first run offers to create a PUBLIC repository. This makes the project's source, workflow, sounds and icon public. Review the staged files before confirming. Your settings, webhook store and recordings are outside this project.
2. After a successful push the helper sets the repository locally if none was configured. Restart Galaxy Clips after the push. If your account already uses a GitHub CLI token without workflow permission, run gh auth refresh -h github.com -s workflow and retry.
3. Every push to main starts Publish Galaxy Clips. Tests must pass before the Windows installer is built. Each successful run publishes a GitHub prerelease with the installer, then compares its digest with the build. The first workflow run is 3.0.0-beta.3. Later runs use the workflow run number plus two. Failed runs can leave gaps.
4. Check Actions for the green tick. In Galaxy Clips select Check for updates. If asked, enter the public repository URL. Choose Download and install after stopping replay. Each Actions build defaults to the repository that built it.
5. Future source pushes to main need no extra release steps. Use Actions → Publish Galaxy Clips → Run workflow on main for an intentional rebuild. A rerun of a completed release cannot overwrite the existing tag. Keep the workflow filename and installer asset name unchanged.

The first update from beta 1 installs the verified runtime once. Subsequent app-only updates reuse matching runtime files. Normal settings and media stay outside the install folder. Keep a backup of important recordings.

## Install

1. Close Galaxy Clips 2.x, including its tray icon, to free F11 and F12.
2. Run GalaxyClips-Rust-Setup.exe from the extracted ZIP. Allow roughly 327 MB of downloads and 2 GB of free space for setup. The installer is unsigned. No admin or Rust installation is required. The two pinned archives are verified with SHA-256 before extraction. A failed installation reports details in %LOCALAPPDATA%\Programs\GalaxyClips-Rust\setup-error.txt.
3. Open Galaxy Clips Rust from the desktop or Start menu. X sends the app to the tray. Double-click the tray icon to reopen it. Exit stops the engine.
4. Start a supported game such as FiveM or Wardogs. For another game, select a running window and press Start replay, or add the executable name in Settings. Display capture records the entire default monitor, including other apps. To test without a game, select Display capture and Desktop audio, apply, then start replay.
5. Wait for BUFFERING, play for 15 seconds and press F11. Check the saved clip and its sound. F12 saves a PNG at the configured canvas dimensions. If a shortcut is busy, use the app buttons or close the competing hotkey utility. Record session writes a separate full-length video while replay is active.

## Files and settings

The default root is Videos\Galaxy Clips. The first run reads ClipFolder, CustomGameExecutables and ReplaySeconds from %APPDATA%\GalaxyClips\settings.json when available. Settings are saved separately in rust-v3.json. Stop replay before applying changes. Keep your library outside the application installation directory. Uninstall from Windows Apps after exiting from the tray.

Each game has Clips, Edited Clips, Full Sessions and Screenshots folders. Recordings use MKV. Click a thumbnail for FFplay playback. Space pauses, F toggles fullscreen and Esc closes the viewer. Trim sets a start and end time in seconds. Preview plays that interval. Save as copy keeps the original. Save exports an H.264/AAC MP4 and checks its duration before moving the original to .Recovery in the library root. Remove also uses .Recovery. Restore manually by removing the numeric prefix and .bak suffix and moving the file back. Recovery files use disk space until manually removed.

Share supports named Discord webhooks up to 20 MiB per file, with an optional numeric user ID. The app reads compatible v2 destinations, stores new ones separately with Windows DPAPI and sends only when you press Send. YouTube opens Studio for manual upload.

## Beta limitations

The Windows release was cross-compiled. Installer execution, capture, global keys, hardware encoding, Discord and tray operation still require Windows testing. Tests cover game matching, folder layout and FFmpeg export including invalid ranges and original recovery. The app checks OBS video source width, which cannot guarantee a game supplies usable frames. Check a short recording before relying on it. Game capture uses the supplied OBS Rust game capture plugin. Compatibility with protected titles varies. No anti-cheat guarantee is made.

This version has fixed F11/F12, separate playback, a default monitor, x264 and NVIDIA H.264 choices, and a 2 GB replay memory limit. Built-in YouTube OAuth, multi-selection, AV1 recording, automatic Windows startup, custom hotkeys, the integrated timeline player and the original overlay notifications have not been ported. The game list is explicit. Add unknown games manually. Screenshot conversion uses the OBS output scaled to canvas size.

## Rebuild

Install Rust stable for x64 MSVC, Visual Studio C++ Build Tools with Windows SDK, and NSIS 3. Run BUILD.cmd in the source directory. Install the resulting setup EXE so the Rust app runs next to the OBS Rust DLL and muxer. The included release was built with Rust 1.91.1 targeting x86_64-pc-windows-gnu and NSIS 3.11. For Linux tests use cargo test --locked with ffmpeg and ffprobe on PATH.

## Components

- OBS Studio Rust — https://obs-rust.com/ and https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.0.0
- FFmpeg 9.1 essentials — https://www.gyan.dev/ffmpeg/builds/ and https://ffmpeg.org/
- Rust dependencies are pinned in Cargo.lock. The included icon and sounds come from the supplied Galaxy Clips project. The new Rust source is distributed under GPL-2.0-or-later. See LICENSE. Third-party components retain their own licenses.
