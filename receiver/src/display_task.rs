//! Draws received frames, or an idle screen with our IP when no stream runs.

use core::fmt::Write;

use embassy_executor::task;
use embassy_time::{Duration, with_timeout};
use embedded_graphics::{
    mono_font::{MonoTextStyle, ascii::FONT_4X6},
    pixelcolor::Rgb888,
    prelude::*,
    text::{Baseline, Text},
};
use esp_hal::system::Cpu;
use esp_println::println;
use static_cell::StaticCell;

use crate::{
    COLS, FBType, FRAME, FRAME_BYTES, FRAME_READY, FrameBufferExchange, HOSTNAME, LOCAL_IP, ROWS,
};

/// With no frame for this long, switch to the idle screen.
const IDLE_TIMEOUT: Duration = Duration::from_secs(2);

#[task]
pub(crate) async fn display_task(
    rx: &'static FrameBufferExchange,
    tx: &'static FrameBufferExchange,
    mut fb: &'static mut FBType,
) {
    println!(
        "Starting display_task() on core {}",
        Cpu::current() as usize
    );

    // Local copy so the cross-core lock is held only for a memcpy.
    static PIXELS: StaticCell<[u8; FRAME_BYTES]> = StaticCell::new();
    let pixels = PIXELS.init([0; FRAME_BYTES]);

    draw_idle(fb);
    loop {
        tx.signal(fb);
        fb = rx.wait().await;

        // Both buffers are redrawn in full, so a swapped-back stale buffer
        // never shows.
        if with_timeout(IDLE_TIMEOUT, FRAME_READY.wait()).await.is_ok() {
            FRAME.lock(|frame| pixels.copy_from_slice(&*frame.borrow()));
            draw_frame(fb, pixels);
        } else {
            draw_idle(fb);
        }
    }
}

fn draw_frame(fb: &mut FBType, pixels: &[u8; FRAME_BYTES]) {
    for (i, &[r, g, b]) in pixels.as_chunks::<3>().0.iter().enumerate() {
        let (x, y) = ((i % COLS) as i32, (i / COLS) as i32);
        fb.set_pixel(Point::new(x, y), Rgb888::new(r, g, b));
    }
}

fn draw_idle(fb: &mut FBType) {
    fb.erase();
    let style = MonoTextStyle::new(&FONT_4X6, Rgb888::new(0, 160, 255));

    let mut ip: heapless::String<16> = heapless::String::new();
    match LOCAL_IP.lock(|cell| cell.get()) {
        Some(addr) => {
            let _ = write!(ip, "{}", addr);
        }
        None => {
            let _ = ip.write_str("connecting...");
        }
    }

    let mut name: heapless::String<16> = heapless::String::new();
    let _ = write!(name, "{}.local", HOSTNAME);

    let center = (ROWS / 2) as i32;
    for (line, text) in [(-12, "DDP"), (-4, name.as_str()), (4, ip.as_str())] {
        let x = (COLS as i32 - text.len() as i32 * 4) / 2;
        let _ =
            Text::with_baseline(text, Point::new(x, center + line), style, Baseline::Top).draw(fb);
    }
}
