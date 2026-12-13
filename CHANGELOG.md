# Changelog

All notable changes to this project should be documented in this file.

## Unreleased

- Receiver answers mDNS for `pixled.local`; the sender's `DDP_HOST` defaults to `pixled.fritz.box:4048` (router DNS), since multicast does not reach the board on every WiFi. The idle screen shows the name as well as the IP.
- Receiver: WiFi credentials now come from the environment (`receiver/.env.example`) instead of `.cargo/config.toml`, loaded automatically by `build.rs`; the build fails if they are unset.
- Add `receiver/`: ESP32-S3 + 64×64 HUB75 firmware that receives the DDP stream over WiFi and shows it, with an idle screen showing its IP address.
- Move the webcam streamer into `sender/`.
- Add GitHub Actions for both crates (fmt, clippy, build, sccache; binaries as artifacts and attached to releases on `v*` tags).
- Add `--preview` flag: when enabled, saves each processed frame to `webcam_capture.png` (gitignored).
- Initial changelog created.
