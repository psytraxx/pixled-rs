# Changelog

All notable changes to this project should be documented in this file.

## Unreleased

- Rename the GitHub repository to `webcam-led-matrix-rs`.
- CI: `actions/upload-artifact` v7, `softprops/action-gh-release` v3. Renovate groups all GitHub Actions updates into one PR.
- Receiver: remove the mDNS responder (multicast did not reach the board over WiFi) and send `pixled` as the DHCP hostname instead, so the router's DNS resolves it (`pixled.fritz.box`). The idle screen shows the hostname.
- Receiver: WiFi credentials now come from the environment (`receiver/.env.example`) instead of `.cargo/config.toml`, loaded automatically by `build.rs`; the build fails if they are unset.
- Add `receiver/`: ESP32-S3 + 64×64 HUB75 firmware that receives the DDP stream over WiFi and shows it, with an idle screen showing its IP address.
- Move the webcam streamer into `sender/`.
- Add GitHub Actions for both crates (fmt, clippy, build, sccache; binaries as artifacts and attached to releases on `v*` tags).
- Add `--preview` flag: when enabled, saves each processed frame to `webcam_capture.png` (gitignored).
- Initial changelog created.
