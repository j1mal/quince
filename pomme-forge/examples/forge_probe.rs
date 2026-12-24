//! Logs in to a Forge 1.20.1 server under an offline name, stays in play for a
//! few seconds and prints what it saw. No window or GPU needed.
//!
//! `cargo run -p pomme-forge --example forge_probe -- <pack dir> [host:port]
//! [seconds]`

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use flate2::read::{ZlibDecoder, ZlibEncoder};
use pomme_forge::{Answer, Handshake, mark_address};
use pomme_modpack::Pack;
use pomme_protocol::codec::Reader;
use pomme_protocol::wire::{write_utf, write_varint};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const MAX_FRAME: usize = 1 << 21;
const MAX_PACKET: u64 = 1 << 23;

/// 1.20.1's packet ids.
mod id {
    pub const LOGIN_DISCONNECT: u32 = 0x00;
    pub const LOGIN_SUCCESS: u32 = 0x02;
    pub const LOGIN_COMPRESSION: u32 = 0x03;
    pub const LOGIN_QUERY: u32 = 0x04;
    pub const LOGIN_ANSWER: u32 = 0x02;
    pub const PLAY_PAYLOAD: u32 = 0x17;
    pub const PLAY_DISCONNECT: u32 = 0x1A;
    pub const PLAY_KEEP_ALIVE: u32 = 0x23;
    pub const PLAY_CHUNK: u32 = 0x24;
    pub const PLAY_LOGIN: u32 = 0x28;
    pub const PLAY_POSITION: u32 = 0x3C;
    pub const CONFIRM_TELEPORT: u32 = 0x00;
    pub const ANSWER_KEEP_ALIVE: u32 = 0x12;
}

struct Conn {
    stream: TcpStream,
    compression: Option<usize>,
}

impl Conn {
    fn send(&mut self, id: u32, body: &[u8]) -> Result<()> {
        let mut packet = Vec::new();
        write_varint(&mut packet, id);
        packet.extend_from_slice(body);
        let mut data = Vec::new();
        match self.compression {
            Some(threshold) if packet.len() >= threshold => {
                write_varint(&mut data, packet.len() as u32);
                ZlibEncoder::new(&packet[..], flate2::Compression::fast())
                    .read_to_end(&mut data)?;
            }
            Some(_) => {
                data.push(0);
                data.extend_from_slice(&packet);
            }
            None => data = packet,
        }
        let mut frame = Vec::new();
        write_varint(&mut frame, data.len() as u32);
        frame.extend_from_slice(&data);
        Ok(self.stream.write_all(&frame)?)
    }

    fn read(&mut self) -> Result<(u32, Vec<u8>)> {
        let mut length = 0usize;
        for shift in [0, 7, 14] {
            let mut byte = [0];
            self.stream.read_exact(&mut byte)?;
            length |= usize::from(byte[0] & 0x7F) << shift;
            if byte[0] & 0x80 == 0 {
                break;
            }
        }
        if length > MAX_FRAME {
            return Err("frame too long".into());
        }
        let mut frame = vec![0; length];
        self.stream.read_exact(&mut frame)?;
        if self.compression.is_some() {
            let mut r = Reader::new(&frame);
            let size = r.varint()?;
            let rest = r.bytes(r.remaining())?;
            let mut packet = Vec::new();
            if size == 0 {
                packet.extend_from_slice(rest);
            } else {
                ZlibDecoder::new(rest)
                    .take(MAX_PACKET)
                    .read_to_end(&mut packet)?;
            }
            frame = packet;
        }
        let mut r = Reader::new(&frame);
        let id = r.varint()?;
        Ok((id, r.bytes(r.remaining())?.to_vec()))
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt().init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let pack = Pack::load(
        args.first()
            .ok_or("usage: forge_probe <pack dir> [host:port] [s]")?,
    )?;
    let address = args.get(1).map_or("localhost:25570", String::as_str);
    let seconds = args.get(2).map_or(Ok(8), |s| s.parse())?;
    let (host, port) = address.rsplit_once(':').ok_or("address needs a port")?;

    let mut conn = Conn {
        stream: TcpStream::connect(address)?,
        compression: None,
    };
    conn.stream
        .set_read_timeout(Some(Duration::from_secs(30)))?;

    let mut intention = Vec::new();
    write_varint(&mut intention, 763);
    write_utf(&mut intention, &mark_address(host));
    intention.extend(port.parse::<u16>()?.to_be_bytes());
    write_varint(&mut intention, 2);
    conn.send(0, &intention)?;
    let mut hello = Vec::new();
    write_utf(&mut hello, "PommeProbe");
    hello.push(0); // no profile id
    conn.send(0, &hello)?;

    login(&mut conn, &pack)?;
    println!("LOGIN OK");
    play(&mut conn, Duration::from_secs(seconds))
}

fn login(conn: &mut Conn, pack: &Pack) -> Result<()> {
    let mut handshake = Handshake::new(pack);
    loop {
        let (id, body) = conn.read()?;
        let mut r = Reader::new(&body);
        match id {
            id::LOGIN_DISCONNECT => return Err(format!("refused: {}", r.identifier()?).into()),
            id::LOGIN_SUCCESS => return Ok(handshake.finish()?),
            id::LOGIN_COMPRESSION => conn.compression = usize::try_from(r.var_i32()?).ok(),
            id::LOGIN_QUERY => {
                let query = r.varint()?;
                let channel = r.identifier()?;
                let payload = match handshake.answer(channel, r.bytes(r.remaining())?)? {
                    Answer::Payload(payload) => Some(payload),
                    Answer::NotUnderstood => None,
                    Answer::Silent => continue,
                };
                let mut answer = Vec::new();
                write_varint(&mut answer, query);
                answer.push(u8::from(payload.is_some()));
                answer.extend(payload.unwrap_or_default());
                conn.send(id::LOGIN_ANSWER, &answer)?;
            }
            id => return Err(format!("unexpected login packet {id:#x}").into()),
        }
    }
}

fn play(conn: &mut Conn, duration: Duration) -> Result<()> {
    let end = Instant::now() + duration;
    let mut packets: BTreeMap<u32, usize> = BTreeMap::new();
    let mut channels: BTreeMap<String, usize> = BTreeMap::new();
    while Instant::now() < end {
        let (id, body) = conn.read()?;
        *packets.entry(id).or_default() += 1;
        let mut r = Reader::new(&body);
        match id {
            id::PLAY_DISCONNECT => return Err(format!("kicked: {}", r.identifier()?).into()),
            id::PLAY_KEEP_ALIVE => conn.send(id::ANSWER_KEEP_ALIVE, &body)?,
            id::PLAY_PAYLOAD => *channels.entry(r.identifier()?.to_owned()).or_default() += 1,
            id::PLAY_POSITION => {
                // Position, rotation and flags come before the teleport id.
                r.bytes(24 + 8 + 1)?;
                let mut confirm = Vec::new();
                write_varint(&mut confirm, r.varint()?);
                conn.send(id::CONFIRM_TELEPORT, &confirm)?;
            }
            _ => {}
        }
    }
    let count = |id| packets.get(&id).copied().unwrap_or(0);
    println!(
        "PLAY OK: login packets {}, chunks {}, positions {}, {} kinds of packet",
        count(id::PLAY_LOGIN),
        count(id::PLAY_CHUNK),
        count(id::PLAY_POSITION),
        packets.len()
    );
    println!("payload channels: {channels:?}");
    Ok(())
}
