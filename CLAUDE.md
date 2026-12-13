# webcam-led-matrix-rs

Two independent crates (run cargo inside each): `sender/` (std, host) and `receiver/` (no_std ESP32-S3, own toolchain via `rust-toolchain.toml`).
- `sender/`: `cargo clippy --all-targets --all-features -- -D warnings`
- `receiver/`: `. ~/export-esp.sh && cargo clippy --release -- -D warnings`
