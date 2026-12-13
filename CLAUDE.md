# Claude Workflow Notes

This file documents workflow expectations and reminders for the project.

- Always add changelog entries to `CHANGELOG.md` after completing work.
- The repo has two independent crates: `sender/` (std, host) and `receiver/` (no_std ESP32-S3 firmware, own toolchain via `rust-toolchain.toml`). Run cargo inside the crate directory.
- Always run `cargo fmt --all` and clippy before committing: in `sender/` `cargo clippy --all-targets --all-features -- -D warnings`; in `receiver/` (after `. ~/export-esp.sh`) `cargo clippy --release -- -D warnings`.
- Use this file as a reference for assistant-guided contributions and project process reminders.
