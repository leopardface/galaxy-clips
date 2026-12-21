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
2. Run GalaxyClips-Rust-Setup.exe from the [GitHub releases page](https://github.com/leopardface/galaxy-clips/releases). Allow roughly 327 MB of downloads and 2 GB of free space for setup. The installer is unsigned. No admin or Rust installation is required. The two pinned archives are verified with SHA-256 before extraction. A failed installation reports details in %LOCALAPPDATA%\Programs\GalaxyClips-Rust\setup-error.txt.
3. Open Galaxy Clips Rust from the desktop or Start menu. X sends the app to the tray. Double-click the tray icon to reopen it. Exit stops the engine.
4. Start a supported game such as FiveM or Wardogs. For another game, select a running window and press Start replay, or add the executable name in Settings. Display capture records the entire default monitor, including other apps. To test without a game, select Display capture and Desktop audio, apply, then start replay.
5. Wait for BUFFERING, play for 15 seconds and press F11. Check the saved clip and its sound. F12 saves a PNG at the configured canvas dimensions. If a shortcut is busy, use the app buttons or close the competing hotkey utility. Record session writes a separate full-length video while replay is active.

## Moving from 2.13.13

This release brings the Highlight Vault sidebar, inline player and editor to Rust. If you already used a Rust beta, stop replay and choose Settings → Import v2.13 settings. Check the folder, capture mode, shortcuts and audio source before pressing Apply settings. Display capture records the default monitor and can include private windows. Settings are saved separately in %APPDATA%\GalaxyClips\rust-v3.json. Startup is opt-in. Exit the older app before starting this one.

Galaxy Clips reads the original folder, game list, replay length, frame rate, numeric canvas and output resolutions, cursor, supported hotkeys, capture source, audio mode and supported encoders from settings.json. A desktop-sized canvas defaults to 1080p. Recording quality is approximated by bitrate. The four library categories support older folders, dated filenames and nested edits without reorganising the files. The last tab and sort are saved on exit.

## Library and editor

Click a thumbnail to play. Click the game name to filter the library. Each card has Share and a three-dot menu with Show in folder and Remove. Video cards also have Edit. Ctrl-click or hold to select multiple items. Remove moves files into .Recovery in the library root. Restore by removing the numeric prefix and .bak suffix and moving the file back. Recovery files continue to use disk space. Click a screenshot, scroll to zoom, drag to pan and double-click to reset.

Click the video or press Space to play or pause. Click or drag on the timeline to seek. Use the arrow keys to skip five seconds, M to mute and F for fullscreen. Esc exits fullscreen. Preview uses a 1280 × 720 frame at up to 30 fps and a separate FFplay audio process. The preview resolution does not set export resolution.

Choose Edit on a card or Edit clip in the player. Drag the red handles on the filmstrip or use I and O to mark the start and end. Play selection previews the cut. Watch keeps the selected range. Reset trim restores the full clip. Export settings include cropping, rotation, speed, volume, caption placement, H.264, HEVC, AV1 and GIF. These effects are applied when saving. Save as copy keeps both files. Save checks the output duration and file metadata before moving the original to .Recovery. A locked source gets several retries. If those fail, both files are retained.

## Sharing

Set up Discord destinations under Share. The per-file cap is 20 MiB. For YouTube, open Settings → YouTube account, enter your Google Desktop OAuth profile with YouTube Data API v3 enabled, then sign in through your browser. A custom v2 profile is read if available. No Google credentials ship in the repository. Stored credentials use Windows DPAPI. Select a video, choose Share, set visibility and review the title before uploading. Uploads default to private. A multi-file upload can succeed for some files before a later file fails. Check the destination before retrying.

## Beta limitations

Live capture, device-specific NVENC support, global shortcuts, tray behaviour, audio synchronisation and account uploads need testing on Windows. NVIDIA HEVC and AV1 require compatible hardware. Display selection uses the default monitor. Replay is limited to 2 GB. Screenshot output is scaled to the canvas. Save alerts use Windows notifications. Fast stream-copy cut, restart-persistent replacement queue and the exact WPF overlay are not included. Add unknown game executables in Settings. Keep your media outside the installation directory.

## Rebuild

Install Rust stable for x64 MSVC, Visual Studio C++ Build Tools with Windows SDK, and NSIS 3. Run BUILD.cmd in the source directory. Install the resulting setup EXE so the Rust app runs next to the OBS Rust DLL and muxer. GitHub Actions builds the Windows MSVC target with NSIS. For Linux tests use cargo test --locked with ffmpeg and ffprobe on PATH.

## Components

- OBS Studio Rust — https://obs-rust.com/ and https://github.com/obs-rust/obs-studio/releases/tag/obs-studio-rust-v1.0.0
- FFmpeg 9.1 essentials — https://www.gyan.dev/ffmpeg/builds/ and https://ffmpeg.org/
- Rust dependencies are pinned in Cargo.lock. The included icon and sounds come from the supplied Galaxy Clips project. The new Rust source is distributed under GPL-2.0-or-later. See LICENSE. Third-party components retain their own licenses.
