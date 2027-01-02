//! Waystones' channel: the server says which waystones the player knows, and
//! the player's choices in its screens go back by number. Its screens are
//! lists drawn from this, which no recording can show.

use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::serverbound::GamePacket;
use pomme_protocol::wire::{write_utf, write_varint};

use super::NetworkEvent;

const CHANNEL: &str = "waystones:network";
/// The messages' numbers, in the order Waystones 14 registers them.
const EDIT: u8 = 1;
const SELECT: u8 = 2;
const SORT: u8 = 3;
const FORGET: u8 = 4;
const REQUEST_EDIT: u8 = 5;
const UPDATE: u8 = 6;
const KNOWN: u8 = 7;
/// The kind a player collects; the others are sharestones and warp plates.
const WAYSTONE: &str = "waystones:waystone";
/// `WarpMode.WAYSTONE_TO_WAYSTONE`, the only one that names where from.
const FROM_WAYSTONE: u8 = 5;
const MAX_TEXT: usize = 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Waystone {
    pub id: u128,
    kind: String,
    pub name: String,
    pub global: bool,
    pub dimension: String,
    pub at: (i32, i32, i32),
}

#[derive(Debug)]
pub enum Message {
    /// Every waystone of a kind that the player knows.
    Known(String, Vec<Waystone>),
    Changed(Waystone),
    /// The player's own change; the server doesn't repeat it.
    Swapped(usize, usize),
    Forgotten(u128),
}

/// The waystones the player has activated, in their order.
#[derive(Debug, Default)]
pub struct Known(Vec<Waystone>);

impl Known {
    /// Where those of `dimension` stand.
    pub fn places<'a>(&'a self, dimension: &'a str) -> impl Iterator<Item = (i32, i32, i32)> + 'a {
        self.of(dimension).map(|waystone| waystone.at)
    }

    pub fn of<'a>(&'a self, dimension: &'a str) -> impl Iterator<Item = &'a Waystone> + 'a {
        self.0.iter().filter(move |w| w.dimension == dimension)
    }

    pub fn apply(&mut self, message: Message) {
        match message {
            Message::Known(kind, all) if kind == WAYSTONE => self.0 = all,
            Message::Known(..) => {}
            Message::Changed(new) => {
                if let Some(old) = self.0.iter_mut().find(|old| old.id == new.id) {
                    *old = new;
                }
            }
            Message::Swapped(a, b) if a.max(b) < self.0.len() => self.0.swap(a, b),
            Message::Swapped(..) => {}
            Message::Forgotten(id) => self.0.retain(|known| known.id != id),
        }
    }
}

/// What a menu of Waystones shows.
#[derive(Debug, PartialEq)]
pub enum Menu {
    /// Where to, `from` being the waystone used.
    Select {
        from: Option<Waystone>,
        to: Vec<Waystone>,
        /// The player's own list, which they may sort and shorten.
        own: bool,
    },
    Settings(Waystone),
}

/// Reads the menu type `name` from the data it opened with; `None` for any
/// other mod's.
pub fn menu(name: &str, data: &[u8], known: &Known) -> Option<Menu> {
    let mut data = Reader::new(data);
    match name {
        "waystones:waystone_selection" => {
            let from = (data.u8().ok()? == FROM_WAYSTONE).then(|| waystone(&mut data));
            Some(Menu::Select {
                from: from.transpose().ok()?,
                to: known.0.clone(),
                own: true,
            })
        }
        "waystones:sharestone_selection" => Some(Menu::Select {
            from: Some(waystone(&mut data).ok()?),
            to: waystones(&mut data).ok()?,
            own: false,
        }),
        "waystones:waystone_settings" => Some(Menu::Settings(waystone(&mut data).ok()?)),
        _ => None,
    }
}

/// The event for a `custom_payload`, if it is one of Waystones' we use.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_TEXT).ok()? != CHANNEL {
        return None;
    }
    let message = match data.u8().ok()? {
        KNOWN => known(&mut data),
        UPDATE => waystone(&mut data).map(Message::Changed),
        _ => return None,
    };
    Some(
        message
            .map(NetworkEvent::Waystones)
            .map_err(|error| error.to_string()),
    )
}

fn known(data: &mut Reader) -> DecodeResult<Message> {
    Ok(Message::Known(
        data.utf(MAX_TEXT)?.to_owned(),
        waystones(data)?,
    ))
}

fn waystones(data: &mut Reader) -> DecodeResult<Vec<Waystone>> {
    let count = data.i16()?;
    (0..count).map(|_| waystone(data)).collect()
}

fn waystone(data: &mut Reader) -> DecodeResult<Waystone> {
    let read = Waystone {
        id: data.uuid()?,
        kind: data.utf(MAX_TEXT)?.to_owned(),
        name: data.utf(MAX_TEXT)?.to_owned(),
        global: data.bool()?,
        dimension: data.utf(MAX_TEXT)?.to_owned(),
        at: data.block_pos()?,
    };
    data.varint()?; // how it came to be
    Ok(read)
}

impl Waystone {
    /// Whether it can be made global.
    pub fn is_waystone(&self) -> bool {
        self.kind == WAYSTONE
    }

    fn message(&self, kind: u8) -> GamePacket {
        to_server(kind, &self.id.to_be_bytes())
    }

    /// Travels here.
    pub fn select(&self) -> GamePacket {
        self.message(SELECT)
    }

    /// Takes it off the player's list.
    pub fn forget(&self) -> GamePacket {
        self.message(FORGET)
    }

    /// Asks for its settings, which the server opens as a menu.
    pub fn request_edit(&self) -> GamePacket {
        self.message(REQUEST_EDIT)
    }

    pub fn edit(&self, name: &str, global: bool) -> GamePacket {
        let mut body = self.id.to_be_bytes().to_vec();
        write_utf(&mut body, name);
        body.push(global.into());
        to_server(EDIT, &body)
    }
}

/// Swaps two places of the player's list.
pub fn sort(a: usize, b: usize) -> GamePacket {
    let mut body = Vec::new();
    write_varint(&mut body, a as u32);
    write_varint(&mut body, b as u32);
    to_server(SORT, &body)
}

fn to_server(kind: u8, body: &[u8]) -> GamePacket {
    let mut data = vec![kind];
    data.extend(body);
    GamePacket::CustomPayload {
        id: CHANNEL.to_owned(),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(id: u8, name: &str) -> Vec<u8> {
        let mut out = vec![0; 15];
        out.push(id);
        write_utf(&mut out, WAYSTONE);
        write_utf(&mut out, name);
        out.push(0);
        write_utf(&mut out, "minecraft:overworld");
        out.extend([0; 8]);
        out.push(2);
        out
    }

    fn payload(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        write_utf(&mut out, CHANNEL);
        out.push(kind);
        out.extend(body);
        out
    }

    fn known_message() -> Vec<u8> {
        let mut body = Vec::new();
        write_utf(&mut body, WAYSTONE);
        body.extend([0, 2]);
        body.extend(bytes(1, "Home"));
        body.extend(bytes(2, "Mine"));
        payload(KNOWN, &body)
    }

    fn apply(known: &mut Known, payload: &[u8]) {
        let Some(Ok(NetworkEvent::Waystones(message))) = event(payload) else {
            panic!("no message");
        };
        known.apply(message);
    }

    #[test]
    fn the_list_is_shown_when_the_menu_opens() {
        let mut known = Known::default();
        apply(&mut known, &known_message());
        apply(&mut known, &payload(UPDATE, &bytes(2, "Deep mine")));
        known.apply(Message::Swapped(0, 1));
        known.apply(Message::Swapped(0, 9));
        known.apply(Message::Swapped(1, 0));
        known.apply(Message::Forgotten(3));

        let mut data = vec![FROM_WAYSTONE];
        data.extend(bytes(1, "Home"));
        let menu = menu("waystones:waystone_selection", &data, &known);
        let Some(Menu::Select { from, to, own }) = menu else {
            panic!("no list");
        };
        assert_eq!(from.unwrap().name, "Home");
        assert_eq!((to.len(), to[1].name.as_str(), own), (2, "Deep mine", true));
    }

    #[test]
    fn cut_messages_are_refused() {
        let whole = known_message();
        for len in CHANNEL.len() + 2..whole.len() {
            assert!(event(&whole[..len]).is_none_or(|read| read.is_err()));
        }
        assert!(menu("waystones:waystone_settings", &[1, 2], &Known::default()).is_none());
        assert!(menu("other:menu", &[], &Known::default()).is_none());
    }

    #[test]
    fn a_choice_names_the_waystone() {
        let home = waystone(&mut Reader::new(&bytes(7, "Home"))).unwrap();
        let GamePacket::CustomPayload { id, data } = home.edit("Hut", true) else {
            panic!("no packet");
        };
        assert_eq!(id, CHANNEL);
        assert_eq!((data[0], data[16]), (EDIT, 7));
        assert_eq!(&data[17..], [3, b'H', b'u', b't', 1]);
    }
}
