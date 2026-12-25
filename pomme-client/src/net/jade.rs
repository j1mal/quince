//! Jade's channel: the client names the block or entity it looks at, and the
//! server answers with what only it knows, such as a chest's contents.

use std::io::Cursor;

use glam::DVec3;
use pomme_block::BlockState;
use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::write_varint;
use simdnbt::owned::{Nbt, NbtCompound};

use super::NetworkEvent;
use crate::player::interaction::{BlockHitResult, EntityHitResult, HitResult};

const CHANNEL: &str = "jade:networking";
/// The messages' numbers, in the order Jade 11 registers them.
const DATA: u8 = 0;
const REQUEST_ENTITY: u8 = 2;
const REQUEST_BLOCK: u8 = 3;
const MAX_CHANNEL: usize = 256;

/// What a [`Data`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Block(i32, i32, i32),
    Entity(i32),
}

impl Subject {
    pub fn of(target: &HitResult) -> Self {
        match target {
            HitResult::Block(hit) => Self::Block(hit.block_pos.x, hit.block_pos.y, hit.block_pos.z),
            HitResult::Entity(hit) => Self::Entity(hit.entity_id),
        }
    }
}

#[derive(Debug)]
pub struct Data {
    pub subject: Subject,
    pub tag: NbtCompound,
}

/// The event for a `custom_payload`, if it is Jade's answer.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_CHANNEL).ok()? != CHANNEL || data.u8().ok()? != DATA {
        return None;
    }
    let tag = match simdnbt::owned::read(&mut Cursor::new(rest(&mut data).ok()?)) {
        Ok(Nbt::Some(root)) => root.as_compound(),
        Ok(Nbt::None) => return Some(Err("no data".to_owned())),
        Err(error) => return Some(Err(error.to_string())),
    };
    let subject = match tag.int("WailaEntityID") {
        Some(id) => Some(Subject::Entity(id)),
        None => (|| Some(Subject::Block(tag.int("x")?, tag.int("y")?, tag.int("z")?)))(),
    };
    Some(
        subject
            .map(|subject| NetworkEvent::Jade(Box::new(Data { subject, tag })))
            .ok_or_else(|| "data about nothing".to_owned()),
    )
}

fn rest<'a>(data: &mut Reader<'a>) -> DecodeResult<&'a [u8]> {
    data.bytes(data.remaining())
}

/// Asks about `target`; `state` is the block's.
pub fn request(target: &HitResult, state: BlockState) -> GamePacket {
    // Without the key for more details.
    let mut body = vec![0];
    let kind = match target {
        HitResult::Block(hit) => {
            block(&mut body, hit, state);
            REQUEST_BLOCK
        }
        HitResult::Entity(hit) => {
            entity(&mut body, hit);
            REQUEST_ENTITY
        }
    };
    body.insert(0, kind);
    GamePacket::CustomPayload {
        id: CHANNEL.to_owned(),
        data: body,
    }
}

fn block(body: &mut Vec<u8>, hit: &BlockHitResult, state: BlockState) {
    let at = hit.block_pos;
    let packed = (i64::from(at.x) & 0x3FF_FFFF) << 38
        | (i64::from(at.z) & 0x3FF_FFFF) << 12
        | i64::from(at.y) & 0xFFF;
    body.extend(packed.to_be_bytes());
    write_varint(body, hit.face as u32);
    let corner = DVec3::new(at.x.into(), at.y.into(), at.z.into());
    floats(body, hit.hit_point - corner);
    body.push(0); // not from inside
    write_varint(body, state.id());
    body.push(0); // no other block it passes for
}

fn entity(body: &mut Vec<u8>, hit: &EntityHitResult) {
    write_varint(body, hit.entity_id as u32);
    write_varint(body, -1i32 as u32); // no part of a larger one
    floats(body, hit.location);
}

fn floats(body: &mut Vec<u8>, at: DVec3) {
    for value in at.as_vec3().to_array() {
        body.extend(value.to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(tag: &[(&str, i32)]) -> Vec<u8> {
        let mut out = Vec::new();
        pomme_protocol::wire::write_utf(&mut out, CHANNEL);
        out.extend([DATA, 10, 0, 0]);
        for (key, value) in tag {
            out.extend([3, 0, key.len() as u8]);
            out.extend(key.as_bytes());
            out.extend(value.to_be_bytes());
        }
        out.push(0);
        out
    }

    #[test]
    fn an_answer_names_what_it_is_about() {
        let subject = |tag: &[(&str, i32)]| match event(&answer(tag)) {
            Some(Ok(NetworkEvent::Jade(data))) => Some(data.subject),
            _ => None,
        };
        assert_eq!(
            subject(&[("x", 1), ("y", -2), ("z", 3)]),
            Some(Subject::Block(1, -2, 3))
        );
        assert_eq!(subject(&[("WailaEntityID", 7)]), Some(Subject::Entity(7)));
        assert_eq!(subject(&[("x", 1)]), None);
    }

    #[test]
    fn cut_answers_are_refused() {
        let whole = answer(&[("WailaEntityID", 7)]);
        for len in 0..whole.len() {
            assert!(event(&whole[..len]).is_none_or(|read| read.is_err()));
        }
    }
}
