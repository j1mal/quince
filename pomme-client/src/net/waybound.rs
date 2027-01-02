//! Waybound's quest journal over its `waybound:main` channel. Waybound is the
//! quest mod Better MC uses; the server keeps the quests and their progress
//! and sends them as JSON, in sections it replaces as they change.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::time::Instant;

use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::write_varint;
use serde_json::Value;
use uuid::Uuid;

use super::NetworkEvent;

pub mod guild;
pub mod jobs;
pub mod party;
pub mod requests;

use guild::Guild;
use jobs::Jobs;
use party::Parties;
use requests::{Notices, Requests, Station};

const CHANNEL: &str = "waybound:main";
/// `ForgePayloadRegistrar`'s two messages, each wrapping a named payload.
const TO_SERVER: u8 = 0;
const TO_CLIENT: u8 = 1;
/// `CreatorTransfer.CHUNK` and the limits of `JournalDelivery`.
const PART_BYTES: usize = 20_000;
const MAX_PARTS: usize = 1678;
const MAX_SECTIONS: usize = 4096;
const MAX_ANSWERS: usize = 64;
const MAX_JOURNAL_BYTES: usize = 32 << 20;

/// `RequestPayloads.View`'s limit, and the station's.
const MAX_JSON_BYTES: usize = 3 * 32_768;

/// What the server says about quests.
#[derive(Debug)]
pub enum Message {
    /// A piece of a JSON frame.
    Part {
        transfer: Uuid,
        index: usize,
        total: usize,
        bytes: Vec<u8>,
    },
    /// The answer to a claim: the reward's or quest's id and the outcome.
    Claimed {
        id: String,
        result: String,
    },
    /// A Quest Board or villager that was opened, or closed.
    Station(Value),
    /// The requests the player has, or a cue about one.
    Requests(Value),
    /// A request was delivered: what it paid, and the village's new opinion.
    Delivered {
        request: Value,
        standing: i64,
        points: i64,
    },
    Party(party::Said),
    /// Everything about the player's rank in the guild.
    Guild(Value),
}

/// What a message asks for besides being kept.
#[derive(Debug, PartialEq)]
pub enum Heard {
    Nothing,
    /// A station to show.
    Opened(Box<Station>),
    /// The community's jobs, or the end of the visit to them.
    Jobs(Box<Jobs>),
    /// The visit that is over.
    Closed(Uuid),
    Sound(&'static str),
    /// An invitation to a party, from this player.
    Invited(String),
    /// A new rank in the guild.
    Promoted,
}

/// The journal, put together from the server's frames.
#[derive(Default)]
pub struct Journal {
    sections: BTreeMap<String, Value>,
    /// Counts the changes, for a screen to notice them.
    pub version: u64,
    /// The server's latest answers to claims, by claim id; the reader takes
    /// them out.
    pub answers: Vec<(String, String)>,
    pub requests: Requests,
    pub notices: Notices,
    pub parties: Parties,
    pub guild: Guild,
    parts: Option<Parts>,
    update: Option<Update>,
}

struct Parts {
    transfer: Uuid,
    total: usize,
    next: usize,
    bytes: Vec<u8>,
}

/// Sections on their way; the journal changes once all have come.
struct Update {
    id: String,
    keys: BTreeSet<String>,
    pages: BTreeMap<String, Value>,
    bytes: usize,
}

impl Journal {
    pub fn sections(&self) -> &BTreeMap<String, Value> {
        &self.sections
    }

    pub fn apply(&mut self, message: Message) -> Heard {
        match message {
            Message::Part {
                transfer,
                index,
                total,
                bytes,
            } => {
                if self.part(transfer, index, total, &bytes) {
                    tracing::info!("Quest journal: {} sections", self.sections.len());
                    #[cfg(feature = "test-harness")]
                    if let Ok(path) = std::env::var("QUINCE_DUMP_QUESTS") {
                        let _ = std::fs::write(
                            path,
                            serde_json::to_vec(&self.sections).unwrap_or_default(),
                        );
                    }
                }
            }
            Message::Claimed { id, result } => {
                tracing::info!("Quest claim {id}: {result}");
                self.answers.truncate(MAX_ANSWERS - 1);
                self.answers.push((id, result));
            }
            Message::Station(station) => {
                let closed = station.get("closed_board").and_then(Value::as_str);
                if let Some(closed) = closed {
                    return Uuid::parse_str(closed).map_or(Heard::Nothing, Heard::Closed);
                }
                if let Some(jobs) = Jobs::read(&station) {
                    return Heard::Jobs(Box::new(jobs));
                }
                match Station::read(&station) {
                    Some(station) => return Heard::Opened(Box::new(station)),
                    None => tracing::info!("A quest station without requests isn't shown"),
                }
            }
            Message::Requests(view) => match view.get("cue").and_then(Value::as_str) {
                Some("accepted") => return Heard::Sound("item.book.page_turn"),
                Some("ready") if self.notices.ready(Instant::now()) => {
                    return Heard::Sound("entity.experience_orb.pickup");
                }
                Some(_) => {}
                None if view.get("hint").is_some() => {}
                None => self.requests = Requests::read(&view),
            },
            Message::Delivered {
                request,
                standing,
                points,
            } => {
                let now = Instant::now();
                if self.notices.paid(&request, standing, points, now) {
                    return Heard::Sound("entity.villager.work_cartographer");
                }
            }
            Message::Party(said) => {
                if let Some(from) = self.parties.hear(said) {
                    return Heard::Invited(from);
                }
            }
            Message::Guild(view) => {
                let before = std::mem::replace(&mut self.guild, Guild::read(&view));
                if before.rank.is_some() && self.guild.rank > before.rank {
                    return Heard::Promoted;
                }
            }
        }
        Heard::Nothing
    }

    /// Adds a piece; true when the journal changed. A piece that doesn't fit
    /// ends what it belonged to.
    pub fn part(&mut self, transfer: Uuid, index: usize, total: usize, bytes: &[u8]) -> bool {
        if index == 0 {
            self.parts = Some(Parts {
                transfer,
                total,
                next: 0,
                bytes: Vec::new(),
            });
        }
        let Some(parts) = self
            .parts
            .as_mut()
            .filter(|p| p.transfer == transfer && p.total == total && p.next == index)
        else {
            self.parts = None;
            return false;
        };
        parts.bytes.extend_from_slice(bytes);
        parts.next += 1;
        if parts.next < parts.total {
            return false;
        }
        let Some(parts) = self.parts.take() else {
            return false;
        };
        let size = parts.bytes.len();
        match serde_json::from_slice(&parts.bytes) {
            Ok(frame) => self.frame(frame, size),
            Err(error) => {
                tracing::warn!("A quest journal frame can't be read: {error}");
                false
            }
        }
    }

    /// `JournalDelivery.Receiver.accept`.
    fn frame(&mut self, mut frame: Value, size: usize) -> bool {
        let text = |name: &str| frame.get(name).and_then(Value::as_str).map(str::to_owned);
        let (Some(op), Some(id)) = (text("op"), text("id")) else {
            return false;
        };
        match op.as_str() {
            "begin" => {
                let keys = frame.get("keys").and_then(Value::as_array);
                let keys: BTreeSet<String> = keys
                    .into_iter()
                    .flatten()
                    .filter_map(|key| key.as_str().map(str::to_owned))
                    .collect();
                self.update = (keys.len() <= MAX_SECTIONS).then(|| Update {
                    id,
                    keys,
                    pages: BTreeMap::new(),
                    bytes: 0,
                });
                false
            }
            // A "patch" is only sent to a client that asks for them.
            "page" => {
                let key = text("key");
                let data = frame.get_mut("data").map(Value::take);
                if let (Some(update), Some(key), Some(data)) = (self.update.as_mut(), key, data)
                    && update.id == id
                    && update.keys.contains(&key)
                    && update.bytes + size <= MAX_JOURNAL_BYTES
                {
                    update.bytes += size;
                    update.pages.insert(key, data);
                } else {
                    self.update = None;
                }
                false
            }
            "commit" => {
                let Some(mut update) = self.update.take().filter(|update| update.id == id) else {
                    return false;
                };
                // A key without a page keeps what it had.
                let mut sections = BTreeMap::new();
                for key in update.keys {
                    let section = update.pages.remove(&key);
                    let Some(section) = section.or_else(|| self.sections.remove(&key)) else {
                        tracing::warn!("The quest journal lacks its section {key}");
                        continue;
                    };
                    sections.insert(key, section);
                }
                self.sections = sections;
                self.version += 1;
                true
            }
            _ => false,
        }
    }
}

/// The event for a `custom_payload`, if it is one of Waybound's we use.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut cur = Cursor::new(payload);
    if utf(&mut cur)? != CHANNEL || bytes(&mut cur, 1)? != [TO_CLIENT] {
        return None;
    }
    let kind = utf(&mut cur)?;
    let len = varint(&mut cur)?;
    let body = bytes(&mut cur, len)?;
    let mut body = Cursor::new(body);
    let message = match kind {
        "waybound:snapshot_part" => part(&mut body),
        "waybound:reward_result" => claimed(&mut body),
        "waybound:station_view" => station(&mut body),
        "waybound:request_view" => json(&mut body).map(Message::Requests),
        "waybound:request_done" => delivered(&mut body),
        "waybound:guild_view" => json(&mut body).map(Message::Guild),
        "waybound:party_view" => party_view(&mut body),
        _ => return None,
    };
    Some(
        message
            .map(|message| NetworkEvent::Waybound(Box::new(message)))
            .ok_or_else(|| format!("{kind} can't be read")),
    )
}

fn part(cur: &mut Cursor<&[u8]>) -> Option<Message> {
    let transfer = uuid(cur)?;
    let (index, total, len) = (varint(cur)?, varint(cur)?, varint(cur)?);
    if len > PART_BYTES || total > MAX_PARTS || index >= total {
        return None;
    }
    Some(Message::Part {
        transfer,
        index,
        total,
        bytes: bytes(cur, len)?.to_vec(),
    })
}

fn claimed(cur: &mut Cursor<&[u8]>) -> Option<Message> {
    uuid(cur)?;
    Some(Message::Claimed {
        id: utf(cur)?.to_owned(),
        result: utf(cur)?.to_owned(),
    })
}

/// `StationView`: where it is, its table, its revision, whether it is being
/// edited, then what it has.
fn station(cur: &mut Cursor<&[u8]>) -> Option<Message> {
    let position = i64::from_be_bytes(bytes(cur, 8)?.try_into().ok()?);
    uuid(cur)?;
    bytes(cur, 8 + 1)?;
    let mut view = json(cur)?;
    (view.as_object_mut()?).insert("position".to_owned(), position.into());
    Some(Message::Station(view))
}

fn delivered(cur: &mut Cursor<&[u8]>) -> Option<Message> {
    Some(Message::Delivered {
        request: json(cur)?,
        standing: varint(cur)? as i64,
        points: varint(cur)? as i64,
    })
}

fn party_view(cur: &mut Cursor<&[u8]>) -> Option<Message> {
    let text = utf(cur)?;
    (text.len() <= MAX_JSON_BYTES)
        .then(|| party::read(text, Instant::now()))
        .flatten()
        .map(Message::Party)
}

fn json(cur: &mut Cursor<&[u8]>) -> Option<Value> {
    let text = utf(cur)?;
    (text.len() <= MAX_JSON_BYTES)
        .then(|| serde_json::from_str(text).ok())
        .flatten()
}

/// Does something with a request: `accept`, `remove`, `turn_in`, `track`,
/// `reroll` or `refresh`. Away from a board the `session` is nil.
pub fn request_action(session: Uuid, operation: &str, id: &str) -> GamePacket {
    let mut body = session.as_bytes().to_vec();
    write_utf(&mut body, operation);
    write_utf(&mut body, id);
    to_server("request_action", &body)
}

/// Does something about parties: `view`, `create` (with a `name`), `invite`,
/// `cancel_invite`, `accept`, `decline`, `leave`, `transfer` or `kick`.
pub fn party_action(operation: &str, target: &str, name: &str) -> GamePacket {
    let mut body = Vec::new();
    for text in [operation, target, name] {
        write_utf(&mut body, text);
    }
    to_server("party_action", &body)
}

/// Asks for the journal. Leaving out `#waybound/patches` gets whole sections.
pub fn request(language: &str) -> GamePacket {
    let mut body = Vec::new();
    write_utf(&mut body, language);
    to_server("journal_request", &body)
}

/// Ticks off a "click me" objective.
pub fn checkmark(quest: &str, objective: &str, revision: i64, cycle: i64) -> GamePacket {
    let mut body = Vec::new();
    write_utf(&mut body, quest);
    write_utf(&mut body, objective);
    body.extend(revision.to_be_bytes());
    body.extend(cycle.to_be_bytes());
    to_server("checkmark", &body)
}

/// Keeps a quest in the list on the screen, or no longer.
pub fn pin(pack: &str, quest: &str, pinned: bool) -> GamePacket {
    let mut body = Vec::new();
    write_utf(&mut body, pack);
    write_utf(&mut body, quest);
    body.push(u8::from(pinned));
    to_server("tracker_edit", &body)
}

/// Claims a quest's rewards; `choices` is a JSON object, `{}` for none.
pub fn claim(id: &str, revision: i64, choices: &str) -> GamePacket {
    let mut body = Vec::new();
    write_utf(&mut body, id);
    body.extend(revision.to_be_bytes());
    body.extend(Uuid::new_v4().as_bytes());
    write_utf(&mut body, choices);
    to_server("reward_claim", &body)
}

fn to_server(kind: &str, body: &[u8]) -> GamePacket {
    let mut data = vec![TO_SERVER];
    write_utf(&mut data, &format!("waybound:{kind}"));
    write_varint(&mut data, body.len() as u32);
    data.extend(body);
    GamePacket::CustomPayload {
        id: CHANNEL.to_owned(),
        data,
    }
}

fn write_utf(out: &mut Vec<u8>, text: &str) {
    write_varint(out, text.len() as u32);
    out.extend(text.as_bytes());
}

fn bytes<'a>(cur: &mut Cursor<&'a [u8]>, len: usize) -> Option<&'a [u8]> {
    let at = usize::try_from(cur.position()).ok()?;
    let bytes = cur.get_ref().get(at..at.checked_add(len)?)?;
    cur.set_position((at + len) as u64);
    Some(bytes)
}

fn uuid(cur: &mut Cursor<&[u8]>) -> Option<Uuid> {
    Uuid::from_slice(bytes(cur, 16)?).ok()
}

fn varint(cur: &mut Cursor<&[u8]>) -> Option<usize> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let next = bytes(cur, 1)?[0];
        value |= u32::from(next & 0x7F) << shift;
        if next & 0x80 == 0 {
            return usize::try_from(value).ok();
        }
    }
    None
}

fn utf<'a>(cur: &mut Cursor<&'a [u8]>) -> Option<&'a str> {
    let len = varint(cur)?;
    std::str::from_utf8(bytes(cur, len)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(journal: &mut Journal, frame: &str) -> bool {
        let id = Uuid::new_v4();
        let (a, b) = frame.as_bytes().split_at(frame.len() / 2);
        !journal.part(id, 0, 2, a) && journal.part(id, 1, 2, b)
    }

    #[test]
    fn sections_change_together_and_stay_until_replaced() {
        let mut journal = Journal::default();
        assert!(!send(
            &mut journal,
            r#"{"op":"begin","id":"a","keys":["header","quests/1"]}"#
        ));
        send(
            &mut journal,
            r#"{"op":"page","id":"a","key":"header","data":{"n":1}}"#,
        );
        send(
            &mut journal,
            r#"{"op":"page","id":"a","key":"quests/1","data":{"n":2}}"#,
        );
        assert!(journal.sections().is_empty());
        assert!(send(&mut journal, r#"{"op":"commit","id":"a"}"#));

        send(
            &mut journal,
            r#"{"op":"begin","id":"b","keys":["header","quests/1"]}"#,
        );
        send(
            &mut journal,
            r#"{"op":"page","id":"b","key":"header","data":{"n":3}}"#,
        );
        assert!(send(&mut journal, r#"{"op":"commit","id":"b"}"#));
        let n = |key: &str| journal.sections()[key]["n"].as_i64();
        assert_eq!((n("header"), n("quests/1")), (Some(3), Some(2)));
        assert_eq!(journal.version, 2);
    }

    #[test]
    fn a_missing_piece_or_foreign_page_changes_nothing() {
        let mut journal = Journal::default();
        let id = Uuid::new_v4();
        assert!(!journal.part(id, 1, 2, b"{}"));
        assert!(!journal.part(id, 0, 3, b"{"));
        assert!(!journal.part(id, 2, 3, b"}"));
        send(&mut journal, r#"{"op":"begin","id":"a","keys":["header"]}"#);
        send(
            &mut journal,
            r#"{"op":"page","id":"a","key":"other","data":{}}"#,
        );
        assert!(!send(&mut journal, r#"{"op":"commit","id":"a"}"#));
        assert!(journal.sections().is_empty());
    }

    #[test]
    fn a_part_is_read_from_its_payload_and_cut_ones_are_refused() {
        let mut body = Uuid::nil().as_bytes().to_vec();
        body.extend([0, 1, 2, b'{', b'}']);
        let mut payload = Vec::new();
        write_utf(&mut payload, CHANNEL);
        payload.push(TO_CLIENT);
        write_utf(&mut payload, "waybound:snapshot_part");
        write_varint(&mut payload, body.len() as u32);
        payload.extend(&body);
        assert!(matches!(
            event(&payload),
            Some(Ok(NetworkEvent::Waybound(_)))
        ));
        for len in 0..payload.len() {
            assert!(event(&payload[..len]).is_none());
        }
    }
}
