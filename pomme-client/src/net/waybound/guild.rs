//! Waybound's Adventurers' Guild: the player's rank, and what each rank gives.
//! The server sends all of it anew after each change.

use pomme_protocol::serverbound::GamePacket;
use serde_json::Value;

use super::requests::{flag, text, whole};
use super::{to_server, write_utf};

/// Bounds what a server can make the window draw.
const MAX_RANKS: usize = 32;
const MAX_SPECIALITIES: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rank {
    pub id: String,
    pub icon: Option<String>,
    /// What it takes to get there.
    pub points: i64,
    pub contracts: i64,
    /// What one has then.
    pub active_requests: i64,
    pub rerolls: i64,
    pub rarity: i64,
    pub specialities: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guild {
    pub joined: bool,
    /// The place in `ranks`, if there are any.
    pub rank: Option<usize>,
    pub points: i64,
    pub contracts: i64,
    /// The percentage a speciality adds.
    pub bonus: i64,
    pub trial_ready: bool,
    pub ranks: Vec<Rank>,
    pub specialities: Vec<String>,
}

impl Guild {
    pub(super) fn read(from: &Value) -> Self {
        let list = |name: &str| {
            from.get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        let ranks: Vec<Rank> = list("ranks").take(MAX_RANKS).map(Rank::read).collect();
        let rank = usize::try_from(whole(from, "rank")).unwrap_or(0);
        Self {
            joined: flag(from, "joined"),
            rank: ranks.len().checked_sub(1).map(|last| rank.min(last)),
            points: whole(from, "points"),
            contracts: whole(from, "contracts"),
            bonus: whole(from, "bonus"),
            trial_ready: flag(from, "trial_ready"),
            ranks,
            specialities: list("specialities")
                .filter_map(|name| name.as_str().map(str::to_owned))
                .take(MAX_SPECIALITIES)
                .collect(),
        }
    }

    pub fn own(&self) -> Option<&Rank> {
        self.ranks.get(self.rank?)
    }

    pub fn next(&self) -> Option<&Rank> {
        self.ranks.get(self.rank? + 1)
    }
}

impl Rank {
    fn read(from: &Value) -> Self {
        Self {
            id: text(from, "id").unwrap_or_default(),
            icon: text(from, "icon").filter(|icon| !icon.trim().is_empty()),
            points: whole(from, "points"),
            contracts: whole(from, "contracts"),
            active_requests: whole(from, "active_requests"),
            rerolls: whole(from, "rerolls"),
            rarity: whole(from, "rarity"),
            specialities: whole(from, "specialities"),
        }
    }
}

/// Does something about the guild: `view`, `join`, `choose` or
/// `leave_speciality`. All but the first only count at the board `hall`, a
/// packed position, near a village's bell.
pub fn guild_action(operation: &str, target: &str, hall: i64) -> GamePacket {
    let mut body = Vec::new();
    write_utf(&mut body, operation);
    write_utf(&mut body, target);
    body.extend(hall.to_be_bytes());
    to_server("guild_action", &body)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_rank_is_one_of_those_there_are() {
        let ranks = json!([{"id": "novice", "icon": " "}, {"id": "apprentice", "points": 50}]);
        let guild = Guild::read(&json!({"joined": true, "rank": 0, "ranks": ranks}));
        assert_eq!(guild.own().unwrap().id, "novice");
        assert_eq!(guild.own().unwrap().icon, None);
        assert_eq!(guild.next().unwrap().points, 50);
        let high = Guild::read(&json!({"rank": 99, "ranks": ranks}));
        assert_eq!(high.own().unwrap().id, "apprentice");
        assert_eq!(high.next(), None);
        // A server may say anything.
        let none = Guild::read(&json!({"rank": -4, "ranks": "x", "specialities": [1]}));
        assert_eq!((none.own(), none.next()), (None, None));
    }
}
