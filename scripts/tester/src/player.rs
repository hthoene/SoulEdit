//! A player for tests: `player <port> <name>`. Does what the lines on stdin say and prints what the
//! server sends, each line with the time in µs since 1970.
//!
//! - `/<command>`
//! - `slot <0-8>`, `look <yaw> <pitch>`
//! - `use main|off`: a right click in the air
//! - `click main|off <dx> <dy> <dz>`: a right click on the block so far from the feet
//! - `break <dx> <dy> <dz>`: a left click on it
//! - `seen <state>`: how many blocks the client shows with this state, of those it was told one by one
//! - `message <channel> <text>`: a plugin message of a mod
//! - `respawn`: leaves the screen that a dead player sees
//! - `bytes`: how many bytes came from the server so far

use std::collections::HashMap;
use std::io::{BufRead as _, ErrorKind, Read, Result, Write};
use std::net::TcpStream;
use std::str::FromStr;
use std::sync::mpsc::{TryRecvError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use soulshale_protocol::client::{ClientError, TestClient};
use soulshale_protocol::packets::handshake::Intent;
use soulshale_protocol::packets::play::clientbound::{CustomPayload, SetActionBarText};
use soulshale_protocol::packets::play::serverbound::{self as to, DigAction, Hand, MoveFlags};
use soulshale_protocol::sets::ClientboundPlay as From;
use soulshale_protocol::types::{BlockPos, Identifier, RawBytes};
use soulshale_protocol::{Decode as _, Packet as _, Reader};

/// So long a line may wait while the server sends nothing.
const PATIENCE: Duration = Duration::from_millis(2);

/// Counts what arrives, compressed as it is.
struct Counting {
    stream: TcpStream,
    bytes: u64,
}

impl Read for Counting {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        let n = self.stream.read(into)?;
        self.bytes += n as u64;
        Ok(n)
    }
}

impl Write for Counting {
    fn write(&mut self, from: &[u8]) -> Result<usize> {
        self.stream.write(from)
    }

    fn flush(&mut self) -> Result<()> {
        self.stream.flush()
    }
}

struct Player {
    client: TestClient<Counting>,
    at: [f64; 3],
    look: [f32; 2],
    sequence: i32,
    /// The states of single blocks, until their chunk comes anew.
    told: HashMap<[i32; 3], i64>,
}

fn say(what: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    println!("{} {what}", now.as_micros());
}

fn number<T: FromStr>(word: &str) -> T {
    word.parse()
        .unwrap_or_else(|_| panic!("not a number: {word}"))
}

fn hand(word: &str) -> Hand {
    match word {
        "main" => Hand::MainHand,
        "off" => Hand::OffHand,
        _ => panic!("not a hand: {word}"),
    }
}

impl Player {
    fn block(&self, [dx, dy, dz]: [&str; 3]) -> BlockPos {
        let [x, y, z] = self.at.map(|c| c.floor() as i32);
        BlockPos {
            x: x + number::<i32>(dx),
            y: y + number::<i32>(dy),
            z: z + number::<i32>(dz),
        }
    }

    fn obey(&mut self, line: &str) -> std::result::Result<(), ClientError> {
        self.sequence += 1;
        let sequence = self.sequence;
        let [y_rot, x_rot] = self.look;
        let words: Vec<&str> = line.split(' ').collect();
        match words[..] {
            ["slot", slot] => self.client.send(&to::SetCarriedItem { slot: number(slot) }),
            ["look", yaw, pitch] => {
                self.look = [number(yaw), number(pitch)];
                let [x, y, z] = self.at;
                self.client.send(&to::MovePlayerPosRot {
                    x,
                    y,
                    z,
                    y_rot: self.look[0],
                    x_rot: self.look[1],
                    flags: MoveFlags {
                        on_ground: true,
                        horizontal_collision: false,
                    },
                })?;
                self.client.send(&to::ClientTickEnd)
            }
            ["use", side] => self.client.send(&to::UseItem {
                hand: hand(side),
                sequence,
                y_rot,
                x_rot,
            }),
            ["click", side, dx, dy, dz] => self.client.send(&to::UseItemOn {
                hand: hand(side),
                pos: self.block([dx, dy, dz]),
                face: 1,
                cursor_x: 0.5,
                cursor_y: 1.0,
                cursor_z: 0.5,
                inside: false,
                world_border_hit: false,
                sequence,
            }),
            ["break", dx, dy, dz] => self.client.send(&to::PlayerActionPacket {
                action: DigAction::StartDestroyBlock,
                pos: self.block([dx, dy, dz]),
                direction: 1,
                sequence,
            }),
            ["seen", state] => {
                let state: i64 = number(state);
                let count = self.told.values().filter(|&&told| told == state).count();
                say(&format!("seen {count}"));
                Ok(())
            }
            ["message", channel, text] => self.client.send(&to::CustomPayload {
                channel: Identifier::new(channel).expect("a channel"),
                data: RawBytes(text.as_bytes().to_vec()),
            }),
            ["respawn"] => self.client.send(&to::ClientCommand {
                action: to::ClientCommandAction::PerformRespawn,
            }),
            ["bytes"] => {
                say(&format!("bytes {}", self.client.stream_mut().bytes));
                Ok(())
            }
            _ => {
                let command = line
                    .strip_prefix('/')
                    .expect("a command begins with a slash");
                let command = command.into();
                self.client.send(&to::ChatCommand { command })
            }
        }
    }

    fn hear(&mut self, packet: &[u8]) -> std::result::Result<(), ClientError> {
        // Not among the packets the client knows by itself.
        let mut reader = Reader::new(packet);
        match reader.varint() {
            Ok(CustomPayload::ID) => {
                if let Ok(message) = CustomPayload::decode(&mut reader) {
                    let text = String::from_utf8_lossy(&message.data.0);
                    say(&format!("message {} {text}", message.channel));
                    return Ok(());
                }
            }
            Ok(SetActionBarText::ID) => {
                if let Ok(message) = SetActionBarText::decode(&mut reader) {
                    say(&format!("bar {}", message.text.plain()));
                    return Ok(());
                }
            }
            _ => {}
        }
        match From::decode(packet) {
            // The server sends the next chunks only after this answer.
            Ok(From::ChunkBatchFinished(_)) => self.client.send(&to::ChunkBatchReceived {
                desired_chunks_per_tick: 64.0,
            })?,
            Ok(From::KeepAlive(alive)) => self.client.send(&to::KeepAlive { id: alive.id })?,
            Ok(From::PlayerPosition(new)) => {
                let position = &new.change.position;
                let (x, y, z) = (position.x, position.y, position.z);
                self.at = [x, y, z];
                let [y_rot, x_rot] = self.look;
                self.client.send(&to::AcceptTeleportation {
                    id: new.teleport_id,
                    x,
                    y,
                    z,
                    y_rot,
                    x_rot,
                })?;
                // Without it the server ignores clicks for the first seconds.
                self.client.send(&to::PlayerLoaded {})?;
                say(&format!("at {x} {y} {z}"));
            }
            Ok(From::SystemChat(message)) => {
                for line in message.content.plain().lines() {
                    say(&format!("chat {line}"));
                }
            }
            Ok(From::BlockUpdate(one)) => {
                let BlockPos { x, y, z } = one.pos;
                self.told.insert([x, y, z], i64::from(one.state));
                say(&format!("block {x} {y} {z} {}", one.state));
            }
            Ok(From::SectionBlocksUpdate(many)) => {
                let section = many.section;
                // x and z have 22 bits, y the lowest 20.
                let corner = [section >> 42, section << 44 >> 44, section << 22 >> 42];
                let [x, y, z] = corner.map(|c| c as i32 * 16);
                for change in &many.changes {
                    let [dx, dz, dy] = [8, 4, 0].map(|bits| (change >> bits & 15) as i32);
                    self.told.insert([x + dx, y + dy, z + dz], change >> 12);
                }
                let mut states: Vec<_> = many.changes.iter().map(|change| change >> 12).collect();
                states.sort_unstable();
                for same in states.chunk_by(|a, b| a == b) {
                    say(&format!("blocks {} {}", same.len(), same[0]));
                }
            }
            Ok(From::AddEntity(new)) => say(&format!("entity {}", new.entity_type)),
            Ok(From::LevelChunkWithLight(chunk)) => {
                let is_there = |at: &[i32; 3]| [at[0] >> 4, at[2] >> 4] == [chunk.x, chunk.z];
                self.told.retain(|at, _| !is_there(at));
                say(&format!("chunk {} {}", chunk.x, chunk.z));
            }
            Ok(From::Respawn(_)) => self.told.clear(),
            Ok(From::Disconnect(why)) => {
                say(&format!("kicked {why:?}"));
                std::process::exit(1);
            }
            _ => {}
        }
        Ok(())
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, port, name] = &arguments[..] else {
        panic!("usage: player <port> <name>");
    };
    let port = number(port);
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_nodelay(true).unwrap();
    let mut client = TestClient::new(Counting { stream, bytes: 0 });
    client.handshake("localhost", port, Intent::Login).unwrap();
    client.login(name, None).unwrap();
    client.configure().unwrap();
    let stream = &client.stream_mut().stream;
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut player = Player {
        client,
        at: [0.0; 3],
        look: [0.0; 2],
        sequence: 0,
        told: HashMap::new(),
    };

    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            sender.send(line.unwrap()).unwrap();
        }
    });
    loop {
        match lines.try_recv() {
            Ok(line) => {
                say(&format!("sent {line}"));
                player.obey(&line).unwrap();
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return,
        }
        match player.client.recv_raw() {
            Ok(packet) => player.hear(&packet).unwrap(),
            Err(ClientError::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return say(&format!("lost {e}")),
        }
    }
}
