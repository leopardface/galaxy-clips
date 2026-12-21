# Galaxy Clips release workflow

For each new Galaxy Clips build requested in this project, work from the latest main branch and commit the completed source changes to the project's GitHub repository. Push to main unless the user requests a local build or a different destination. Preserve concurrent changes and never force-push. Keep local settings, recordings, credentials and build output out of Git.

Run the relevant checks, including cargo test --locked with FFmpeg installed. Each push to main triggers .github/workflows/release.yml. Use that run for the release, then verify the workflow result and the GalaxyClips-Rust-Setup.exe release asset. Report the release URL or the specific blocker. The version is assigned by Actions. Do not create a second release for the same push.
