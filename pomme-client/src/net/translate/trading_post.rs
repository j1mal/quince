//! The Trading Post's channel: what every villager around it sells arrives a
//! villager at a time, then the word to show it all as one list. That list
//! goes on as a vanilla `merchant_offers`, so its items translate as any
//! villager's; who sells what goes beside it.

use std::io::Cursor;

use pomme_protocol::serverbound::GamePacket;

use super::modded::{read_bytes, read_utf};
use super::{advance, read_old_item, read_u8, var_u32, wire};
use crate::chat_component::ComponentText;

const CHANNEL: &str = "tradingpost:1";
/// The messages' numbers, in the order Trading Post 8 registers them.
const MERCHANT: u8 = 0;
const REMOVE: u8 = 1;
const BUILD: u8 = 2;
const CLEAR_SLOTS: u8 = 3;
/// What one post may hold before its list is built.
const MAX_BYTES: usize = 4 << 20;
const MAX_TRADERS: usize = 4096;

/// One villager of a post.
#[derive(Clone, Debug, PartialEq)]
pub struct Trader {
    pub id: i32,
    pub name: String,
    pub level: i32,
    pub xp: i32,
    pub show_progress: bool,
    pub can_restock: bool,
    /// How many offers of the list are this trader's, which follow those of
    /// the traders before it.
    pub offers: i32,
}

#[derive(Debug, PartialEq)]
pub enum Message {
    /// Who sells the `merchant_offers` that comes next.
    Traders(i32, Vec<Trader>),
    /// These died or walked off.
    Gone(i32, Vec<i32>),
}

/// The traders a post sent so far, with their offers as they came.
#[derive(Default)]
pub(super) struct Gathering {
    container: u32,
    traders: Vec<(Trader, Vec<u8>)>,
    bytes: usize,
}

impl Gathering {
    /// Takes in a `custom_payload` if it is a post's: what the screen should
    /// know, and the body of a 1.20.1 `merchant_offers` once the list is
    /// complete.
    pub(super) fn read(&mut self, payload: &[u8]) -> Option<(Message, Option<Vec<u8>>)> {
        let mut cur = Cursor::new(payload);
        if read_utf(&mut cur)? != CHANNEL {
            return None;
        }
        let kind = read_u8(&mut cur)?;
        let container = var_u32(&mut cur)?;
        match kind {
            MERCHANT => {
                if self.container != container {
                    *self = Self::default();
                    self.container = container;
                }
                let (trader, offers) = trader(&mut cur)?;
                self.bytes += offers.len();
                if self.bytes <= MAX_BYTES && self.traders.len() < MAX_TRADERS {
                    self.traders.retain(|(old, _)| old.id != trader.id);
                    self.traders.push((trader, offers));
                }
                None
            }
            REMOVE => {
                let count = var_u32(&mut cur)?;
                let mut gone = Vec::new();
                for _ in 0..count {
                    gone.push(int(&mut cur)?);
                }
                Some((Message::Gone(container as i32, gone), None))
            }
            BUILD => {
                let gathered = std::mem::take(self);
                if gathered.container != container {
                    return None;
                }
                gathered.build(&mut cur)
            }
            _ => None,
        }
    }

    /// `MerchantCollection.buildOffers`: the traders in the order of their
    /// ids, which is the order `select_trade` counts in.
    fn build(mut self, cur: &mut Cursor<&[u8]>) -> Option<(Message, Option<Vec<u8>>)> {
        let count = var_u32(cur)?;
        for _ in 0..count {
            let (id, offers) = (int(cur)?, var_u32(cur)?);
            // The mod shows a stand-in for an offer it was never sent. The
            // server counts what it just sent, so that doesn't come up.
            let sent = self.traders.iter().find(|(trader, _)| trader.id == id);
            if sent.is_none_or(|(trader, _)| trader.offers as u32 != offers) {
                tracing::warn!("A trading post's offers don't add up");
                return None;
            }
        }
        self.traders.sort_by_key(|(trader, _)| trader.id);
        let total: i32 = self.traders.iter().map(|(trader, _)| trader.offers).sum();
        let mut body = Vec::with_capacity(self.bytes + 16);
        wire::write_varint(&mut body, self.container);
        wire::write_varint(&mut body, total as u32);
        for (_, offers) in &self.traders {
            body.extend_from_slice(offers);
        }
        body.extend_from_slice(&[0; 4]); // level, xp, progress, restock
        let traders = self.traders.into_iter().map(|(trader, _)| trader);
        let message = Message::Traders(self.container as i32, traders.collect());
        Some((message, Some(body)))
    }
}

/// `S2CMerchantDataMessage` past its container.
fn trader(cur: &mut Cursor<&[u8]>) -> Option<(Trader, Vec<u8>)> {
    let id = int(cur)?;
    let name = serde_json::from_str(read_utf(cur)?)
        .map(|json| crate::ui::text::component_from_json(&json).plain_text())
        .unwrap_or_default();
    let offers = var_u32(cur)?;
    let from = cur.position() as usize;
    for _ in 0..offers {
        for _ in 0..3 {
            read_old_item(cur, true)?;
        }
        advance(cur, 25)?; // outOfStock, 4 ints, multiplier, demand
    }
    let sent = cur.get_ref()[from..cur.position() as usize].to_vec();
    let trader = Trader {
        id,
        name,
        level: var_u32(cur)? as i32,
        xp: var_u32(cur)? as i32,
        show_progress: read_u8(cur)? != 0,
        can_restock: read_u8(cur)? != 0,
        offers: offers as i32,
    };
    Some((trader, sent))
}

fn int(cur: &mut Cursor<&[u8]>) -> Option<i32> {
    Some(i32::from_be_bytes(read_bytes(cur, 4)?.try_into().ok()?))
}

/// Has the server hand the payment back, as a search does.
pub fn clear_slots() -> GamePacket {
    GamePacket::CustomPayload {
        id: CHANNEL.to_owned(),
        data: vec![CLEAR_SLOTS],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        wire::write_utf(&mut out, CHANNEL);
        out.extend([kind, 7]);
        out.extend(body);
        out
    }

    fn merchant(id: u8, name: &str, offers: u8) -> Vec<u8> {
        let mut body = vec![0, 0, 0, id];
        wire::write_utf(&mut body, &format!(r#"{{"text":"{name}"}}"#));
        body.push(offers);
        for _ in 0..offers {
            body.extend([1, id, 1, 0]); // the cost, with no tag
            body.extend([1, id, 2, 0]);
            body.push(0);
            body.extend([0; 25]);
        }
        body.extend([2, 15, 1, 1]);
        message(MERCHANT, &body)
    }

    #[test]
    fn the_list_is_every_traders_by_id() {
        let mut post = Gathering::default();
        assert!(post.read(&merchant(9, "Smith", 1)).is_none());
        assert!(post.read(&merchant(3, "Farmer", 2)).is_none());
        let build = message(BUILD, &[2, 0, 0, 0, 9, 1, 0, 0, 0, 3, 2]);
        let Some((Message::Traders(7, traders), Some(body))) = post.read(&build) else {
            panic!("a list");
        };
        let names: Vec<_> = traders.iter().map(|t| (&*t.name, t.offers)).collect();
        assert_eq!(names, [("Farmer", 2), ("Smith", 1)]);
        assert_eq!((traders[0].level, traders[0].xp), (2, 15));
        assert_eq!(body[..6], [7, 3, 1, 3, 1, 0]);
        // The last offer is the smith's.
        assert_eq!(body[2 + 2 * 34..][..4], [1, 9, 1, 0]);
        // Nothing is kept for the next post.
        assert!(post.read(&build).is_none());
    }

    #[test]
    fn lost_and_broken_messages_are_no_list() {
        let mut post = Gathering::default();
        let gone = message(REMOVE, &[1, 0, 0, 0, 3]);
        assert_eq!(post.read(&gone), Some((Message::Gone(7, vec![3]), None)));
        assert!(post.read(&message(REMOVE, &[0xFF, 0xFF, 0x7F])).is_none());
        let whole = merchant(3, "Farmer", 2);
        for len in 0..whole.len() {
            assert!(post.read(&whole[..len]).is_none());
        }
        assert!(post.read(&whole).is_none());
        // Three offers were never sent.
        assert!(post.read(&message(BUILD, &[1, 0, 0, 0, 3, 3])).is_none());
    }
}
