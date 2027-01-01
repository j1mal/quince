//! What an open recorded screen remembers, and which of its looks fits what
//! the server says.

use std::collections::HashMap;

use pomme_item::ItemStack;
use pomme_protocol::serverbound::GamePacket;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::{RecordedScreen, choices, corner, eyes, offers, stock, tools, upgrades};
use crate::net::old_items;
use crate::position::BlockPos;

/// The most stacks shown in the places of a screen that aren't slots.
const MAX_GHOSTS: usize = 256;

/// Something the client knows by which a look can be told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fact {
    /// One of the menu's numbers.
    Number(usize),
    /// A property of the block's state.
    Block(String),
    /// A value in what the server sent of the block entity.
    Tag(Vec<String>),
    /// A value in the tag of the item in the player's hand.
    Held(Vec<String>),
    /// Whether something is in the menu's own slots.
    Filled,
}

impl Fact {
    pub fn parse(name: &str) -> Option<Self> {
        let split = |path: &str| path.split('.').map(str::to_owned).collect();
        match name.split_once('.') {
            Some(("number", at)) => Some(Self::Number(at.parse().ok()?)),
            Some(("block", property)) => Some(Self::Block(property.to_owned())),
            Some(("tag", path)) => Some(Self::Tag(split(path))),
            Some(("held", path)) => Some(Self::Held(split(path))),
            None if name == "filled" => Some(Self::Filled),
            _ => None,
        }
    }
}

/// What the world says of what a menu belongs to: a block, or the item in
/// hand.
#[derive(Default)]
pub struct Place<'a> {
    pub properties: HashMap<&'a str, &'a str>,
    pub tag: Option<&'a NbtCompound>,
    pub held: Option<NbtCompound>,
}

impl Place<'_> {
    /// The fact's value as the exporter writes it; empty if there is none.
    pub fn value(&self, fact: &Fact, numbers: &[i16], filled: bool) -> String {
        match fact {
            Fact::Number(at) => numbers.get(*at).map(i16::to_string),
            Fact::Block(property) => self.properties.get(property.as_str()).map(|v| (*v).into()),
            Fact::Tag(path) => self.tag.and_then(|tag| in_tag(tag, path)),
            Fact::Held(path) => self.held.as_ref().and_then(|tag| in_tag(tag, path)),
            Fact::Filled => Some(filled.to_string()),
        }
        .unwrap_or_default()
    }
}

fn in_tag(tag: &NbtCompound, path: &[String]) -> Option<String> {
    let (first, rest) = path.split_first()?;
    let mut value = tag.get(first)?;
    let mut rest = rest;
    loop {
        value = match (value, rest.split_first()) {
            (NbtTag::Compound(inner), Some((key, _))) => inner.get(key)?,
            (NbtTag::List(NbtList::Compound(list)), Some((at, more))) => {
                let inner = list.get(at.parse::<usize>().ok()?)?;
                return in_tag(inner, more);
            }
            (NbtTag::Byte(v), None) => return Some(v.to_string()),
            (NbtTag::Short(v), None) => return Some(v.to_string()),
            (NbtTag::Int(v), None) => return Some(v.to_string()),
            (NbtTag::Long(v), None) => return Some(v.to_string()),
            (NbtTag::String(v), None) => return Some(v.to_string()),
            _ => return None,
        };
        rest = &rest[1..];
    }
}

/// Of one open screen.
#[derive(Default)]
pub struct State {
    /// The look it has: 0 is the recording itself, then its `looks`.
    pub look: usize,
    /// The facts as they were, once known.
    facts: Option<Vec<String>>,
    /// What texts say that follow the world.
    pub said: HashMap<String, String>,
    /// Stacks put in places that only the screen knows, by the button's own
    /// place.
    pub ghosts: HashMap<[i32; 2], ItemStack>,
    /// The block's list they were last read from.
    kept: Option<Option<NbtList>>,
    /// How many rows its slots are scrolled.
    pub scroll: usize,
    pub choices: choices::State,
    /// What is around that list.
    pub tools: tools::State,
    /// The eyes beside its slots.
    pub eyes: eyes::State,
    /// The panel beside it.
    pub upgrades: upgrades::State,
    /// The list its mod's server sends, if it has one.
    pub list: Option<(&'static stock::Kind, &'static stock::Layout)>,
    pub stock: stock::State,
    /// The orders in its slots, if it lists them.
    pub offers: offers::State,
    /// What the game's own screens keep.
    pub station: super::Station,
    pub block: Option<BlockPos>,
    pub entity: Option<i32>,
    /// The recipe book it has.
    pub book: Option<crate::compat::MenuBook>,
    /// Where the player is shown.
    pub player: Option<[f32; 4]>,
    /// The same in this frame's pixels, and how large a pixel is.
    pub preview: Option<([f32; 4], f32)>,
    pub outbox: Vec<GamePacket>,
    pub closing: bool,
    /// The inventory opens in its place.
    pub back: bool,
    /// The buttons that lead between it and the inventory.
    pub links: super::links::State,
    /// A button was pressed, for its sound.
    pub pressed: bool,
}

impl State {
    /// Whether keys go to a search.
    pub fn typing(&self) -> bool {
        self.stock.typing || self.tools.typing
    }

    pub fn shown<'a>(&self, screen: &'a RecordedScreen) -> &'a RecordedScreen {
        match self.look.checked_sub(1) {
            Some(at) => screen.looks.get(at).unwrap_or(screen),
            None => screen,
        }
    }

    /// Takes the look the facts tell of, if they have changed since. A
    /// button's own look stays until then: the server may take a moment, or
    /// never say.
    pub fn follow(
        &mut self,
        screen: &RecordedScreen,
        place: &Place,
        numbers: &[i16],
        slots: &[ItemStack],
    ) {
        if let Some(path) = &screen.ghosts {
            self.read_ghosts(screen, path, place.tag);
        }
        let filled = screen
            .filled
            .iter()
            .any(|&slot| slots.get(slot).is_some_and(|stack| !stack.is_empty()));
        for (name, fact) in &screen.said {
            let value = place.value(fact, numbers, filled);
            match value.is_empty() {
                true => self.said.remove(name),
                false => self.said.insert(name.clone(), value),
            };
        }
        if screen.looks.is_empty() || screen.telling.is_empty() {
            return;
        }
        let telling = screen.telling.iter();
        let now: Vec<_> = telling
            .map(|fact| place.value(fact, numbers, filled))
            .collect();
        if self.facts.as_ref() == Some(&now) {
            return;
        }
        let fits = |look: &RecordedScreen| {
            let same = look.when.iter().zip(&now).filter(|(when, now)| when == now);
            same.count()
        };
        let looks = std::iter::once(screen).chain(&screen.looks).map(fits);
        let looks: Vec<usize> = looks.collect();
        let best = looks.iter().copied().max().unwrap_or(0);
        if looks.get(self.look) != Some(&best) {
            self.look = looks.iter().position(|&fit| fit == best).unwrap_or(0);
        }
        self.facts = Some(now);
    }

    /// Shows what the block keeps, whenever the server says something new.
    fn read_ghosts(&mut self, screen: &RecordedScreen, path: &[String], tag: Option<&NbtCompound>) {
        let Some((last, path)) = path.split_last() else {
            return;
        };
        let mut tag = tag;
        for part in path {
            tag = tag.and_then(|tag| tag.compound(part));
        }
        let kept = tag.and_then(|tag| tag.list(last));
        if tag.is_none() || self.kept.as_ref().map(Option::as_ref) == Some(kept) {
            return;
        }
        self.kept = Some(kept.cloned());
        self.ghosts.clear();
        let Some(NbtList::Compound(kept)) = kept else {
            return;
        };
        let places = screen
            .buttons
            .iter()
            .filter(|button| button.ghost.is_some())
            .skip(screen.ghosts_from);
        let places: Vec<_> = places.map(|button| corner(button.rect)).collect();
        for entry in kept.iter().take(MAX_GHOSTS) {
            let number = entry
                .int("Slot")
                .and_then(|slot| usize::try_from(slot).ok());
            let stack = old_items::of_tag(entry);
            if let Some(&at) = number.and_then(|number| places.get(number))
                && !stack.is_empty()
            {
                self.ghosts.insert(at, stack);
            }
        }
    }

    pub fn put_ghost(&mut self, at: [i32; 2], stack: ItemStack) {
        if self.ghosts.len() < MAX_GHOSTS || self.ghosts.contains_key(&at) {
            self.ghosts.insert(at, stack);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_found_in_a_tag() {
        let mut filter = NbtCompound::new();
        filter.insert("mode", 2i32);
        let mut tag = NbtCompound::new();
        tag.insert("on", true);
        tag.insert("rules", NbtList::Compound(vec![filter]));
        let value = |path: &str| match Fact::parse(path) {
            Some(Fact::Tag(path)) => in_tag(&tag, &path),
            _ => None,
        };
        assert_eq!(value("tag.on").as_deref(), Some("1"));
        assert_eq!(value("tag.rules.0.mode").as_deref(), Some("2"));
        assert_eq!(value("tag.rules.1.mode"), None);
        assert_eq!(value("tag.on.more"), None);
        assert_eq!(value("tag.rules"), None);
    }
}
