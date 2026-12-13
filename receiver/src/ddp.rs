//! DDP listener: assembles packets into a frame and hands it to the display.

use ddp_rs::{packet::PacketRef, protocol::ID};
use embassy_net::{
    Stack,
    udp::{PacketMetadata, UdpSocket},
};
use esp_println::println;
use static_cell::StaticCell;

use crate::{DDP_PORT, FRAME, FRAME_BYTES, FRAME_READY};

/// Packets a frame can queue before the socket drops them. A 64×64 RGB frame
/// is 9 packets.
const RX_PACKETS: usize = 32;
/// Room for a few frames' worth of packets (each ≤ 1450 bytes).
const RX_BUFFER: usize = 32 * 1024;
/// Largest DDP packet: 14-byte header + 1440 bytes of pixels, rounded up.
const MAX_PACKET: usize = 1500;

pub async fn receive_frames(stack: Stack<'static>) -> ! {
    static RX_META: StaticCell<[PacketMetadata; RX_PACKETS]> = StaticCell::new();
    static RX_BUF: StaticCell<[u8; RX_BUFFER]> = StaticCell::new();
    static TX_META: StaticCell<[PacketMetadata; 1]> = StaticCell::new();
    static TX_BUF: StaticCell<[u8; 16]> = StaticCell::new();
    static STAGING: StaticCell<[u8; FRAME_BYTES]> = StaticCell::new();
    static PACKET: StaticCell<[u8; MAX_PACKET]> = StaticCell::new();

    let mut socket = UdpSocket::new(
        stack,
        RX_META.init([PacketMetadata::EMPTY; RX_PACKETS]),
        RX_BUF.init([0; RX_BUFFER]),
        TX_META.init([PacketMetadata::EMPTY; 1]),
        TX_BUF.init([0; 16]),
    );
    socket
        .bind(DDP_PORT)
        .expect("failed to bind DDP UDP socket");

    // Packets land here until the push flag says the frame is complete, so
    // the display never shows half of one frame and half of the next.
    let staging = STAGING.init([0; FRAME_BYTES]);
    let packet = PACKET.init([0; MAX_PACKET]);

    loop {
        let len = match socket.recv_from(packet).await {
            Ok((len, _from)) => len,
            Err(e) => {
                // Truncated: larger than MAX_PACKET, not a DDP pixel packet.
                println!("DDP recv error: {:?}", e);
                continue;
            }
        };

        let Some(pkt) = PacketRef::from_bytes(&packet[..len]) else {
            continue;
        };
        let header = pkt.header;
        // Pixel data only: no query/reply/config support.
        if header.id != ID::Default || header.packet_type.query || header.packet_type.reply {
            continue;
        }

        let offset = header.offset as usize;
        let data = &pkt.data[..pkt.data.len().min(header.length as usize)];
        if offset < FRAME_BYTES {
            let n = data.len().min(FRAME_BYTES - offset);
            staging[offset..offset + n].copy_from_slice(&data[..n]);
        }

        if header.packet_type.push {
            FRAME.lock(|frame| frame.borrow_mut().copy_from_slice(staging));
            FRAME_READY.signal(());
        }
    }
}
