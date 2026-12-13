//! Minimal mDNS responder: answers IPv4 (A) queries for `<HOSTNAME>.local`, so
//! the sender can use a name instead of the DHCP address.
//!
//! Handles multicast queries (RFC 6762) and legacy unicast queries from plain
//! resolvers. Nothing else: no service discovery, no probing for conflicts.

use core::net::Ipv4Addr;

use embassy_net::{
    IpEndpoint, Stack,
    udp::{PacketMetadata, UdpSocket},
};
use embassy_time::{Duration, Timer};
use esp_println::println;
use heapless::Vec;
use static_cell::StaticCell;

use crate::HOSTNAME;

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
/// TTL for multicast answers; RFC 6762 recommends 120 s for address records.
const TTL: u32 = 120;
/// Legacy unicast answers must carry a short TTL (RFC 6762 §6.7).
const LEGACY_TTL: u32 = 10;

const TYPE_A: u16 = 1;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
const CACHE_FLUSH: u16 = 0x8000;
const UNICAST_RESPONSE: u16 = 0x8000;

const _: () = assert!(!HOSTNAME.is_empty() && HOSTNAME.len() <= 63);

type Packet = Vec<u8, 256>;

#[embassy_executor::task]
pub async fn mdns_task(stack: Stack<'static>) {
    static RX_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
    static RX_BUF: StaticCell<[u8; 1024]> = StaticCell::new();
    static TX_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
    static TX_BUF: StaticCell<[u8; 1024]> = StaticCell::new();

    if let Err(e) = stack.join_multicast_group(MDNS_ADDR) {
        println!("mDNS: cannot join multicast group: {:?}", e);
        return;
    }

    let mut socket = UdpSocket::new(
        stack,
        RX_META.init([PacketMetadata::EMPTY; 4]),
        RX_BUF.init([0; 1024]),
        TX_META.init([PacketMetadata::EMPTY; 4]),
        TX_BUF.init([0; 1024]),
    );
    if let Err(e) = socket.bind(MDNS_PORT) {
        println!("mDNS: cannot bind port {}: {:?}", MDNS_PORT, e);
        return;
    }
    let multicast = IpEndpoint::new(MDNS_ADDR.into(), MDNS_PORT);

    // Announce twice so caches pick up the (possibly new) address right away.
    for _ in 0..2 {
        if let Some(ip) = current_ip(stack)
            && let Some(pkt) = build_response(0, false, ip)
        {
            let _ = socket.send_to(&pkt, multicast).await;
        }
        Timer::after(Duration::from_secs(1)).await;
    }
    println!("mDNS: answering for {}.local", HOSTNAME);

    let mut buf = [0u8; 512];
    loop {
        let (len, meta) = match socket.recv_from(&mut buf).await {
            Ok(v) => v,
            Err(_) => continue, // larger than buf: not a query for us
        };
        let Some(query) = parse_query(&buf[..len]) else {
            continue;
        };
        let Some(ip) = current_ip(stack) else {
            continue;
        };

        // Queries not from port 5353 come from plain DNS resolvers, which
        // expect a regular unicast DNS reply.
        let legacy = meta.endpoint.port != MDNS_PORT;
        let id = if legacy { query.id } else { 0 };
        let dest = if legacy || query.unicast_response {
            meta.endpoint
        } else {
            multicast
        };
        if let Some(pkt) = build_response(id, legacy, ip) {
            let _ = socket.send_to(&pkt, dest).await;
        }
    }
}

fn current_ip(stack: Stack<'static>) -> Option<Ipv4Addr> {
    stack.config_v4().map(|c| c.address.address())
}

struct Query {
    id: u16,
    unicast_response: bool,
}

/// Returns the query if any of its questions asks for our A record.
fn parse_query(msg: &[u8]) -> Option<Query> {
    let id = be16(msg, 0)?;
    let flags = be16(msg, 2)?;
    // Responses (QR bit) and anything but a standard query (opcode 0).
    if flags & 0xF800 != 0 {
        return None;
    }
    let questions = be16(msg, 4)?;

    let mut pos = 12;
    for _ in 0..questions {
        let ours = name_is_ours(msg, &mut pos)?;
        let qtype = be16(msg, pos)?;
        let qclass = be16(msg, pos + 2)?;
        pos += 4;
        if ours && (qtype == TYPE_A || qtype == TYPE_ANY) && qclass & !UNICAST_RESPONSE == CLASS_IN
        {
            return Some(Query {
                id,
                unicast_response: qclass & UNICAST_RESPONSE != 0,
            });
        }
    }
    None
}

/// Reads the name at `*pos`, advancing `*pos` past it, and reports whether it
/// is `<HOSTNAME>.local` (case-insensitive). Follows compression pointers.
fn name_is_ours(msg: &[u8], pos: &mut usize) -> Option<bool> {
    let expected: [&[u8]; 2] = [HOSTNAME.as_bytes(), b"local"];
    let mut matches = true;
    let mut label_index = 0;
    let mut p = *pos;
    let mut jumped = false;
    let mut hops = 0;

    loop {
        let len = *msg.get(p)? as usize;
        match len & 0xC0 {
            0xC0 => {
                let target = ((len & 0x3F) << 8) | *msg.get(p + 1)? as usize;
                if !jumped {
                    *pos = p + 2;
                    jumped = true;
                }
                hops += 1;
                if hops > 16 {
                    return None; // pointer loop
                }
                p = target;
            }
            0 if len == 0 => {
                if !jumped {
                    *pos = p + 1;
                }
                return Some(matches && label_index == expected.len());
            }
            0 => {
                let label = msg.get(p + 1..p + 1 + len)?;
                matches &= expected
                    .get(label_index)
                    .is_some_and(|e| e.eq_ignore_ascii_case(label));
                label_index += 1;
                p += 1 + len;
            }
            _ => return None, // reserved label types
        }
    }
}

/// Builds an answer with our A record. `legacy` adds the question section and
/// uses unicast-DNS rules (short TTL, no cache-flush bit).
fn build_response(id: u16, legacy: bool, ip: Ipv4Addr) -> Option<Packet> {
    let mut pkt = Packet::new();
    put16(&mut pkt, id)?;
    put16(&mut pkt, 0x8400)?; // response, authoritative
    put16(&mut pkt, legacy as u16)?; // questions
    put16(&mut pkt, 1)?; // answers
    put16(&mut pkt, 0)?; // authority
    put16(&mut pkt, 0)?; // additional

    if legacy {
        put_name(&mut pkt)?;
        put16(&mut pkt, TYPE_A)?;
        put16(&mut pkt, CLASS_IN)?;
    }

    put_name(&mut pkt)?;
    put16(&mut pkt, TYPE_A)?;
    put16(
        &mut pkt,
        if legacy {
            CLASS_IN
        } else {
            CLASS_IN | CACHE_FLUSH
        },
    )?;
    let ttl = if legacy { LEGACY_TTL } else { TTL };
    pkt.extend_from_slice(&ttl.to_be_bytes()).ok()?;
    put16(&mut pkt, 4)?;
    pkt.extend_from_slice(&ip.octets()).ok()?;
    Some(pkt)
}

fn put_name(pkt: &mut Packet) -> Option<()> {
    for label in [HOSTNAME, "local"] {
        pkt.push(label.len() as u8).ok()?;
        pkt.extend_from_slice(label.as_bytes()).ok()?;
    }
    pkt.push(0).ok()
}

fn put16(pkt: &mut Packet, v: u16) -> Option<()> {
    pkt.extend_from_slice(&v.to_be_bytes()).ok()
}

fn be16(msg: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*msg.get(at)?, *msg.get(at + 1)?]))
}
