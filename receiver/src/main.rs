//! DDP receiver firmware for the ESP32-S3 HUB75 board (64×64 panel).
//!
//! Core 0 runs WiFi and the DDP UDP listener; core 1 runs the HUB75 refresh
//! (high priority) and the task that draws received frames (low priority).
#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

use core::{
    cell::{Cell, RefCell},
    net::Ipv4Addr,
};

use display_task::display_task;
use embassy_executor::Spawner;
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    signal::Signal,
};
use embassy_time::{Duration, Timer};
use esp_alloc::heap_allocator;
use esp_backtrace as _;
use esp_hal::time::Rate;
use esp_hal::{
    clock::CpuClock, gpio::Pin, interrupt::Priority, rng::Rng, system::Stack,
    timer::timg::TimerGroup,
};
use esp_hub75::framebuffer::{bitplane::plain::frame::DmaFrameBuffer, compute_rows};
use esp_println::{logger::init_logger_from_env, println};
use esp_rtos::embassy::{Executor, InterruptExecutor};
use hub75_task::{Hub75Peripherals, hub75_task};

mod ddp;
mod display_task;
mod hub75_task;
mod wifi;

esp_bootloader_esp_idf::esp_app_desc!();

pub(crate) const ROWS: usize = 64;
pub(crate) const COLS: usize = 64;
/// One RGB888 frame, row-major, as `pixled-rs` sends it.
pub(crate) const FRAME_BYTES: usize = ROWS * COLS * 3;
/// Hostname sent with the DHCP request (option 12). Routers that register DHCP
/// names in their DNS, like the Fritz!Box (`pixled.fritz.box`), then resolve it.
/// At most 32 bytes.
pub(crate) const HOSTNAME: &str = "pixled";
/// Standard DDP port.
pub(crate) const DDP_PORT: u16 = 4048;
/// Bit planes per colour channel. 6 gives 64 levels at ~155 Hz refresh; each
/// extra plane halves the refresh rate.
const PLANES: usize = 6;
const NROWS: usize = compute_rows(ROWS);
/// HUB75 shift clock. If the panel shows ghosting or noise, drop to 10 MHz.
pub(crate) const PIXEL_CLOCK: Rate = Rate::from_mhz(20);
/// Panel brightness, 0 = dark, 255 = full. Applied as the OE window, so every
/// bit plane stays usable.
const BRIGHTNESS: u8 = 64;

pub(crate) type FBType = DmaFrameBuffer<NROWS, COLS, PLANES>;
pub(crate) type FrameBufferExchange = Signal<CriticalSectionRawMutex, &'static mut FBType>;

/// Latest complete frame, written by the DDP listener on core 0 and read by
/// the display task on core 1.
pub(crate) static FRAME: Mutex<CriticalSectionRawMutex, RefCell<[u8; FRAME_BYTES]>> =
    Mutex::new(RefCell::new([0; FRAME_BYTES]));
/// Raised when `FRAME` holds a new frame.
pub(crate) static FRAME_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Our DHCP address, shown on the idle screen so the sender can be pointed at it.
pub(crate) static LOCAL_IP: Mutex<CriticalSectionRawMutex, Cell<Option<Ipv4Addr>>> =
    Mutex::new(Cell::new(None));

macro_rules! mk_static {
    ($t:ty,$val:expr) => {{
        static STATIC_CELL: static_cell::StaticCell<$t> = static_cell::StaticCell::new();
        #[deny(unused_attributes)]
        let x = STATIC_CELL.uninit().write($val);
        x
    }};
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    heap_allocator!(#[unsafe(link_section = ".dram2_uninit")] size: 65552);
    init_logger_from_env();

    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    let software_interrupt = peripherals.FROM_CPU_INTR2;

    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0);

    println!(
        "display: {}x{} planes={} pclk={}MHz refresh={}Hz",
        ROWS,
        COLS,
        PLANES,
        PIXEL_CLOCK.as_mhz(),
        esp_hub75::refresh_hz::<FBType>(PIXEL_CLOCK)
    );

    static TX: FrameBufferExchange = FrameBufferExchange::new();
    static RX: FrameBufferExchange = FrameBufferExchange::new();
    let fb0 = mk_static!(FBType, FBType::new());
    let fb1 = mk_static!(FBType, FBType::new());
    fb0.set_brightness(BRIGHTNESS);
    fb1.set_brightness(BRIGHTNESS);

    let hub75_peripherals = Hub75Peripherals {
        lcd_cam: peripherals.LCD_CAM,
        dma_channel: peripherals.DMA_CH0,
        red1: peripherals.GPIO2.degrade(),
        grn1: peripherals.GPIO6.degrade(),
        blu1: peripherals.GPIO10.degrade(),
        red2: peripherals.GPIO3.degrade(),
        grn2: peripherals.GPIO7.degrade(),
        blu2: peripherals.GPIO11.degrade(),
        addr0: peripherals.GPIO39.degrade(),
        addr1: peripherals.GPIO38.degrade(),
        addr2: peripherals.GPIO37.degrade(),
        addr3: peripherals.GPIO36.degrade(),
        addr4: peripherals.GPIO21.degrade(),
        blank: peripherals.GPIO35.degrade(),
        clock: peripherals.GPIO34.degrade(),
        latch: peripherals.GPIO33.degrade(),
    };

    let cpu1_fn = move || {
        let hp_executor = mk_static!(
            InterruptExecutor<2>,
            InterruptExecutor::new(software_interrupt)
        );
        let hp_spawner = hp_executor.start(Priority::Priority3);
        hp_spawner.spawn(hub75_task(hub75_peripherals, &RX, &TX, fb1).unwrap());

        let lp_executor = mk_static!(Executor, Executor::new());
        lp_executor.run(|spawner| {
            spawner.spawn(display_task(&TX, &RX, fb0).unwrap());
        });
    };
    const DISPLAY_STACK_SIZE: usize = 8192;
    let app_core_stack = mk_static!(Stack<DISPLAY_STACK_SIZE>, Stack::new());
    esp_rtos::start_second_core(peripherals.CPU_CTRL, app_core_stack, cpu1_fn);

    let rng = Rng::new();
    let seed = (rng.random() as u64) << 32 | rng.random() as u64;

    let stack = match wifi::connect_to_wifi(peripherals.WIFI, seed, spawner).await {
        Ok(stack) => stack,
        Err(e) => {
            // The network stack is single-instance, so a reset is the retry.
            println!("WiFi connect failed: {:?} - resetting in 5s", e);
            Timer::after(Duration::from_secs(5)).await;
            esp_hal::system::software_reset();
        }
    };

    if let Some(config) = stack.config_v4() {
        let ip = config.address.address();
        println!(
            "Listening for DDP on {}:{} (hostname {})",
            ip, DDP_PORT, HOSTNAME
        );
        LOCAL_IP.lock(|cell| cell.set(Some(ip)));
    }

    ddp::receive_frames(stack).await
}
