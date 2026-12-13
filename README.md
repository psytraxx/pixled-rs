# pixled-rs

Captures a webcam feed and streams it live to a 64×64 LED matrix display using the [DDP protocol](http://www.3waylabs.com/ddp/).

The repository holds two independent crates:

| Crate | Runs on | What it does |
|---|---|---|
| [`sender/`](sender/) | Linux PC with a webcam | Captures, processes and sends frames over DDP |
| [`receiver/`](receiver/) | ESP32-S3 + 64×64 HUB75 panel | Receives DDP frames over WiFi and displays them |

Tested with the [HD-WF2](https://hansonelectronics.com.au/product/hd-wf2-64x64-led-matrix-controller/) 64×64 LED matrix controller.

## Sender

1. Opens the first available V4L2 webcam
2. Crops each frame to a square and scales it down to 64×64
3. Applies an unsharp mask and gamma correction
4. Sends the pixel data over UDP via DDP to the LED matrix

Edit the constants at the top of `sender/src/main.rs`:

| Constant | Default | Description |
|---|---|---|
| `DDP_HOST` | `pixled.local:4048` | Host (mDNS name or IP) and port of the DDP display |
| `OUTPUT_SIZE` | `64` | Output resolution sent to the display (pixels) |
| `GAMMA` | `2.0` | Gamma correction exponent applied to each pixel |
| `FRAME_INTERVAL_MS` | `10` | Polling interval per frame loop iteration (ms) |

```bash
cd sender
cargo run --release              # add -- --preview to save each frame to webcam_capture.png
```

Press any key to stop the stream.

- `src/main.rs` — entry point and main loop
- `src/camera.rs` — V4L2 camera discovery and frame capture
- `src/image_processing.rs` — crop, scale, sharpen, and gamma pipeline
- `src/led.rs` — DDP connection and pixel send

## Receiver

A `no_std` firmware for an ESP32-S3 driving the 64×64 HUB75 panel (same board
and pin-out as [mario-clock-rs](https://github.com/psytraxx/mario-clock-rs)).
It joins WiFi, listens for DDP on UDP port 4048, and draws each completed frame
(push flag). It answers mDNS queries for `pixled.local` (`HOSTNAME` in
`receiver/src/main.rs`), which is the sender's default `DDP_HOST`. With no
stream for 2 s it shows an idle screen with its name and IP address.

The sender resolves the name through the system resolver, so `.local` lookups
must work on the PC: systemd-resolved with mDNS enabled, or Avahi with
`nss-mdns`. Check with `resolvectl query pixled.local` or
`getent hosts pixled.local`. If that is not available, put the IP from the idle
screen into `DDP_HOST` instead.

Needs the Espressif Xtensa toolchain (`espup`) and `espflash`:

```bash
cd receiver
cp .env.example .env                               # set WIFI_SSID / WIFI_PSK
. ~/export-esp.sh
cargo run --release                                # build, flash and monitor
```

The WiFi credentials are compiled into the firmware: `build.rs` reads them from
`receiver/.env` (environment variables of the same name take precedence), and
the build fails if neither provides them.

Panel brightness, bit planes and pixel clock are constants at the top of
`receiver/src/main.rs`.

- `src/main.rs` — hardware setup, core 1 display tasks, WiFi bring-up
- `src/ddp.rs` — UDP listener, assembles packets into frames
- `src/mdns.rs` — minimal mDNS responder for `pixled.local`
- `src/display_task.rs` — draws frames or the idle screen
- `src/hub75_task.rs` — DMA-driven HUB75 refresh
- `src/wifi.rs` — WiFi station with auto-reconnect

## CI/CD

GitHub Actions run per crate, only when that crate changes:

- `.github/workflows/sender.yml` — fmt, clippy, test, release build
- `.github/workflows/receiver.yml` — fmt, clippy, firmware build on the pinned esp toolchain

Each run uploads the binary as a workflow artifact. Pushing a `v*` tag also
attaches both binaries to a GitHub release (the receiver's ELF flashes with
`espflash flash --monitor pixled-receiver`).

## Development

- Add a changelog entry to `CHANGELOG.md` after making changes.
- Run before committing, inside the crate you changed:
  ```bash
  # sender/
  cargo fmt --all
  cargo clippy --all-targets --all-features -- -D warnings
  # receiver/
  cargo fmt --all
  cargo clippy --release -- -D warnings
  ```
