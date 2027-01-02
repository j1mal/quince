//! Trader Bell: a wandering trader who comes near rings a bell, is told of in
//! a box, and stands in a blue outline for a while. Its settings are the
//! mod's own.

use std::collections::{HashMap, VecDeque};

use pomme_registry::builtin::EntityKind;
use uuid::Uuid;

use super::phases::in_game::GameState;
use crate::pack_features::Feature;
use crate::ui::messages::{Corner, Message};

const RADIUS: f64 = 64.0;
const SCAN_EVERY: u32 = 10;
/// The traders remembered as told of.
const REMEMBERED: usize = 256;
const OUTLINED_TICKS: u32 = 60 * 20;
const OUTLINE: u32 = 0x4F_A3E3;
const TITLES: u32 = 6;
const TOAST_STAYS: f32 = 7.0;
/// Seconds between one box and the next.
const PAUSE: f32 = 0.5;
const WAYS: [&str; 8] = [
    "north",
    "north_east",
    "east",
    "south_east",
    "south",
    "south_west",
    "west",
    "north_west",
];

#[derive(Default)]
pub struct TraderBell {
    ticks: u32,
    told: VecDeque<Uuid>,
    /// Until which tick each is outlined.
    outlined: HashMap<Uuid, u32>,
    messages: VecDeque<Message>,
    pause: f32,
}

impl TraderBell {
    /// The colour of `uuid`'s outline, if it has one.
    pub fn outline(&self, uuid: Uuid) -> Option<u32> {
        self.outlined.contains_key(&uuid).then_some(OUTLINE)
    }

    /// The box to draw, `dt` seconds after the last frame.
    pub fn message(&mut self, dt: f32) -> Option<&Message> {
        self.pause -= dt;
        if self.pause > 0.0 {
            return None;
        }
        if !self.messages.front_mut()?.stays(dt) {
            self.messages.pop_front();
            self.pause = PAUSE;
        }
        self.messages.front().filter(|_| self.pause <= 0.0)
    }

    fn tell(&mut self, trader: Uuid) -> bool {
        if self.told.contains(&trader) {
            return false;
        }
        self.told.push_back(trader);
        if self.told.len() > REMEMBERED {
            self.told.pop_front();
        }
        self.outlined.insert(trader, self.ticks + OUTLINED_TICKS);
        true
    }
}

/// The name of the way `x` east and `z` south of here.
fn way(x: f64, z: f64) -> &'static str {
    let eighths = (x.atan2(-z).to_degrees().rem_euclid(360.0) / 45.0).round() as usize;
    WAYS[eighths % WAYS.len()]
}

/// A game tick: looks for traders.
pub fn tick(game: &mut GameState, audio: &crate::audio::AudioEngine) {
    if !Feature::TraderBell.is_on() {
        return;
    }
    let bell = &mut game.trader_bell;
    bell.ticks = bell.ticks.wrapping_add(1);
    if !bell.ticks.is_multiple_of(SCAN_EVERY) {
        return;
    }
    let now = bell.ticks;
    bell.outlined.retain(|_, until| *until > now);
    let here = glam::DVec3::from(game.player.position);
    let traders = game.entity_store.living.values();
    let near = traders
        .filter(|e| e.entity_type == EntityKind::WanderingTrader && e.health > 0.0)
        .map(|e| (e.uuid, glam::DVec3::from(e.position) - here))
        .filter(|(_, away)| away.length() <= RADIUS);
    for (trader, away) in near {
        if !bell.tell(trader) {
            continue;
        }
        let t = |key: &str| {
            let key = format!("traderbell.{key}");
            crate::lang::translate(&key).unwrap_or_default().to_owned()
        };
        let blocks = away.x.hypot(away.z).round();
        let words = if blocks < 6.0 {
            t("toast.here")
        } else {
            let way = t(&format!("direction.{}", way(away.x, away.z)));
            let text = t("toast.direction");
            text.replacen("%s", &format!("{blocks}"), 1)
                .replacen("%s", &way, 1)
        };
        let title = t(&format!("toast.title.{}", 1 + fastrand::u32(0..TITLES)));
        let message = Message::new(title, words, TOAST_STAYS, Corner::TopLeft);
        bell.messages.push_back(message);
        audio.play_ui_sound("block.bell.use", 1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ways_are_named_from_the_player() {
        assert_eq!(way(0.0, -9.0), "north");
        assert_eq!(way(9.0, 0.0), "east");
        assert_eq!(way(0.0, 9.0), "south");
        assert_eq!(way(-9.0, -9.0), "north_west");
        assert_eq!(way(-1.0, -99.0), "north");
    }

    #[test]
    fn a_trader_is_told_of_once_and_few_are_kept() {
        let mut bell = TraderBell::default();
        assert!(bell.tell(Uuid::from_u128(1)));
        assert!(!bell.tell(Uuid::from_u128(1)));
        assert!(bell.outline(Uuid::from_u128(1)).is_some());
        for id in 2..=300 {
            bell.tell(Uuid::from_u128(id));
        }
        assert_eq!(bell.told.len(), REMEMBERED);
    }

    #[test]
    fn boxes_wait_for_each_other() {
        let mut bell = TraderBell::default();
        for _ in 0..2 {
            let message = Message::new("A".into(), "B".into(), 1.0, Corner::TopLeft);
            bell.messages.push_back(message);
        }
        assert!(bell.message(0.5).is_some());
        assert!(bell.message(0.6).is_none());
        assert!(bell.message(0.3).is_none());
        assert!(bell.message(0.3).is_some());
    }
}
