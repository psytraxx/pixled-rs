# Changelog

All notable changes to this project should be documented in this file.

## Unreleased

- Add `receiver/`: ESP32-S3 + 64×64 HUB75 firmware that receives the DDP stream over WiFi and shows it, with an idle screen showing its IP address.
- Move the webcam streamer into `sender/`.
- Add GitHub Actions for both crates (fmt, clippy, build; binaries as artifacts and attached to releases on `v*` tags).
- Add `--preview` flag: when enabled, saves each processed frame to `webcam_capture.png` (gitignored).
- Initial changelog created.
