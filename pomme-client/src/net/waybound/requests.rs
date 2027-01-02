//! Waybound's requests: the small jobs villagers put on a Quest Board. The
//! server says what a board offers and what the player has taken on.

use std::time::{Duration, Instant};

use serde_json::Value;
use uuid::Uuid;

/// More than any board or player has.
const MAX_REQUESTS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Payment {
    pub emeralds: i64,
    pub gold: i64,
    pub silver: i64,
    pub bronze: i64,
}

impl Payment {
    fn read(from: &Value) -> Self {
        Self {
            emeralds: whole(from, "emeralds"),
            gold: whole(from, "gold_coins"),
            silver: whole(from, "silver_coins"),
            bronze: whole(from, "bronze_coins"),
        }
    }

    fn add(&mut self, other: Self) {
        self.emeralds += other.emeralds;
        self.gold += other.gold;
        self.silver += other.silver;
        self.bronze += other.bronze;
    }

    /// Each coin with its item; emeralds aren't one.
    pub fn coins(&self) -> impl Iterator<Item = (&'static str, i64)> {
        [
            ("numismaticoverhaul:gold_coin", self.gold),
            ("numismaticoverhaul:silver_coin", self.silver),
            ("numismaticoverhaul:bronze_coin", self.bronze),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
    }

    /// The item that stands for it.
    pub fn icon(&self) -> &'static str {
        match self.coins().next() {
            _ if self.emeralds > 0 => "minecraft:emerald",
            Some((coin, _)) => coin,
            None => "minecraft:experience_bottle",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: String,
    /// `deliver`, `slay`, `visit` or `counter`.
    pub kind: String,
    pub target: String,
    pub count: i64,
    pub rarity: String,
    pub pay: Payment,
    pub experience: i64,
    pub points: i64,
    pub villager: Uuid,
    pub profession: String,
    /// The villager's place in Waybound's list of names, or a name given.
    pub name: i64,
    pub custom: Option<String>,
    pub contract: bool,
    pub urgent: bool,
    /// A job another player posted.
    pub community: bool,
    /// What's done of one that was taken on.
    pub progress: Option<i64>,
    pub ready: bool,
    pub expired: bool,
    pub unavailable: bool,
    pub tracked: bool,
    /// Not delivered to the villager.
    pub board_only: bool,
    /// The guild rank it asks for.
    pub needs_rank: Option<String>,
    pub ticks_left: Option<i64>,
}

impl Request {
    fn read(from: &Value) -> Option<Self> {
        let id = text(from, "id").filter(|id| !id.is_empty())?;
        let giver = from.get("giver").unwrap_or(&Value::Null);
        let villager = text(giver, "villager").and_then(|id| Uuid::parse_str(&id).ok());
        Some(Self {
            id,
            kind: text(from, "kind").unwrap_or_default(),
            target: text(from, "target").unwrap_or_default(),
            count: whole(from, "count"),
            rarity: text(from, "rarity").unwrap_or_default(),
            pay: Payment::read(from),
            experience: whole(from, "experience"),
            points: whole(from, "points"),
            villager: villager.unwrap_or_default(),
            profession: text(giver, "profession").unwrap_or_default(),
            name: whole(giver, "name"),
            custom: text(giver, "custom"),
            contract: flag(from, "contract"),
            urgent: flag(from, "urgent"),
            community: flag(from, "community"),
            progress: from.get("progress").map(|_| whole(from, "progress")),
            ready: flag(from, "ready"),
            expired: flag(from, "expired"),
            unavailable: flag(from, "unavailable"),
            tracked: flag(from, "tracked"),
            board_only: flag(from, "board_only"),
            needs_rank: text(from, "needs_rank"),
            ticks_left: from.get("ticks_left").map(|_| whole(from, "ticks_left")),
        })
    }

    /// How much is done, for the order; the ready ones first.
    fn done(&self) -> f64 {
        match self {
            request if request.ready => 2.0,
            request if request.expired => -1.0,
            _ => self.progress.unwrap_or(0) as f64 / self.count.max(1) as f64,
        }
    }
}

fn read_all(from: &Value, name: &str) -> Vec<Request> {
    let list = from.get(name).and_then(Value::as_array);
    let list = list.into_iter().flatten().take(MAX_REQUESTS);
    list.filter_map(Request::read).collect()
}

/// A board, or the villager, that was opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// Names this visit to the server.
    pub session: Uuid,
    /// The visit this one carries on.
    pub refresh_of: Option<Uuid>,
    /// The visit to the community this comes back from.
    pub community_back: Option<Uuid>,
    /// Where it is, packed.
    pub position: i64,
    pub board: bool,
    pub community: bool,
    pub guild: bool,
    /// Whether it has the pack's own quests too.
    pub quests: bool,
    /// How well the player stands with the village.
    pub standing: Option<i64>,
    pub rerolls: Option<i64>,
    /// Ticks until there are new requests.
    pub refresh: Option<i64>,
    /// The villager that waits for what was asked of the player.
    pub thanks: Option<Uuid>,
    pub offers: Vec<Request>,
}

impl Station {
    /// `None` for a station that isn't one of requests.
    pub(super) fn read(from: &Value) -> Option<Self> {
        from.get("offers")?;
        let id = |name| text(from, name).and_then(|id| Uuid::parse_str(&id).ok());
        let has = |name| from.get(name).map(|_| whole(from, name));
        Some(Self {
            session: id("session").unwrap_or_default(),
            refresh_of: id("refresh_of"),
            community_back: id("community_back"),
            position: (from.get("position").and_then(Value::as_i64)).unwrap_or(0),
            board: flag(from, "board"),
            community: flag(from, "community"),
            guild: flag(from, "hall"),
            quests: (from.get("quests").and_then(Value::as_array)).is_some_and(|q| !q.is_empty()),
            standing: has("relation"),
            rerolls: has("rerolls"),
            refresh: has("refresh"),
            thanks: id("thanks"),
            offers: read_all(from, "offers"),
        })
    }
}

/// What the player has taken on.
#[derive(Default)]
pub struct Requests {
    /// The ready ones first, then by how much is done.
    pub active: Vec<Request>,
    pub limit: i64,
    /// Boards the server tells of, packed.
    pub boards: Vec<i64>,
}

impl Requests {
    pub(super) fn read(from: &Value) -> Self {
        let mut active = read_all(from, "requests");
        active.sort_by(|a, b| b.done().total_cmp(&a.done()));
        Self {
            active,
            limit: whole(from, "limit"),
            boards: (from.get("marks").and_then(Value::as_object).into_iter())
                .flat_map(|marks| marks.keys())
                .take(MAX_REQUESTS)
                .filter_map(|place| place.parse().ok())
                .collect(),
        }
    }

    /// Those that take up one of the player's places.
    pub fn count(&self) -> i64 {
        let taken = |request: &&Request| !request.expired && !request.community;
        self.active.iter().filter(taken).count() as i64
    }
}

/// Something to tell the player, which waits a little for more of its kind.
#[derive(Default)]
pub struct Notices {
    ready: usize,
    paid: usize,
    first: Option<Box<Request>>,
    pay: Payment,
    experience: i64,
    points: i64,
    /// The village got to know the player.
    known: Option<i64>,
    since: Option<Instant>,
}

/// What there is to tell.
#[derive(Debug, PartialEq)]
pub enum Notice {
    Ready(usize),
    Paid {
        count: usize,
        first: Option<Box<Request>>,
        pay: Payment,
        experience: i64,
        points: i64,
        known: Option<i64>,
    },
}

/// `RequestNotices.ticks`.
const WAIT: Duration = Duration::from_secs(2);

impl Notices {
    /// True for the first of a kind, which makes a sound.
    pub(super) fn ready(&mut self, now: Instant) -> bool {
        self.ready += 1;
        self.since.get_or_insert(now);
        self.ready == 1
    }

    pub(super) fn paid(&mut self, paid: &Value, standing: i64, points: i64, now: Instant) -> bool {
        self.paid += 1;
        self.since.get_or_insert(now);
        if self.first.is_none() {
            self.first = Request::read(paid).map(Box::new);
        }
        self.pay.add(Payment::read(paid));
        self.experience = self.experience.saturating_add(whole(paid, "experience"));
        self.points = self.points.saturating_add(points);
        if flag(paid, "known") {
            self.known = Some(standing);
        }
        self.paid == 1
    }

    /// What to say by now. An open board shows deliveries itself.
    pub fn due(&mut self, now: Instant, at_board: bool, any_ready: bool) -> Vec<Notice> {
        if self
            .since
            .is_none_or(|since| now.duration_since(since) < WAIT)
        {
            return Vec::new();
        }
        let told = std::mem::take(self);
        let mut due = Vec::new();
        if told.paid > 0 && !at_board {
            due.push(Notice::Paid {
                count: told.paid,
                first: told.first,
                pay: told.pay,
                experience: told.experience,
                points: told.points,
                known: told.known,
            });
        }
        if told.ready > told.paid && any_ready && !at_board {
            due.push(Notice::Ready(told.ready - told.paid));
        }
        due
    }
}

pub(super) fn text(from: &Value, name: &str) -> Option<String> {
    Some(from.get(name)?.as_str()?.to_owned())
}

pub(super) fn flag(from: &Value, name: &str) -> bool {
    from.get(name).and_then(Value::as_bool).unwrap_or(false)
}

/// Java's `int`, and never below nothing.
pub(super) fn whole(from: &Value, name: &str) -> i64 {
    let number = from.get(name).and_then(Value::as_i64).unwrap_or(0);
    number.clamp(0, i64::from(i32::MAX))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn taken_requests_come_ready_first_and_expired_last() {
        let request = |id: &str, more: Value| {
            let mut request = json!({"id": id, "kind": "deliver", "count": 10});
            let fields = request.as_object_mut().unwrap();
            fields.extend(more.as_object().unwrap().clone());
            request
        };
        let view = json!({"limit": 4, "requests": [
            request("late", json!({"progress": 9, "expired": true})),
            request("begun", json!({"progress": 2})),
            request("half", json!({"progress": 5})),
            request("posted", json!({"progress": 1, "community": true})),
            request("full", json!({"progress": 10, "ready": true})),
            {"kind": "deliver"},
        ]});
        let requests = Requests::read(&view);
        let ids: Vec<&str> = requests.active.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["full", "half", "begun", "posted", "late"]);
        assert_eq!((requests.count(), requests.limit), (3, 4));
    }

    #[test]
    fn a_station_without_offers_is_not_a_board_of_requests() {
        assert_eq!(Station::read(&json!({"quests": [], "board": true})), None);
        let station = Station::read(&json!({
            "offers": [{"id": "a", "emeralds": -3, "experience": 9_000_000_000_i64}],
            "board": true, "session": "not an id", "relation": 80,
        }))
        .unwrap();
        assert_eq!((station.session, station.standing), (Uuid::nil(), Some(80)));
        let offer = &station.offers[0];
        assert_eq!((offer.pay.emeralds, offer.progress), (0, None));
        assert_eq!(offer.experience, i64::from(i32::MAX));
        assert_eq!(offer.pay.icon(), "minecraft:experience_bottle");
    }

    #[test]
    fn notices_wait_for_each_other_and_an_open_board_needs_none() {
        let start = Instant::now();
        let mut notices = Notices::default();
        assert!(notices.ready(start));
        assert!(!notices.ready(start));
        assert!(notices.due(start, false, true).is_empty());
        let later = start + WAIT;
        assert_eq!(notices.due(later, false, true), [Notice::Ready(2)]);
        assert!(notices.due(later + WAIT, false, true).is_empty());

        notices.ready(later);
        assert!(notices.paid(&json!({"id": "a", "emeralds": 2}), 30, 5, later));
        assert!(!notices.paid(&json!({"id": "b", "emeralds": 3}), 30, 5, later));
        let due = notices.due(later + WAIT, false, true);
        let [
            Notice::Paid {
                count,
                pay,
                points,
                known,
                ..
            },
        ] = due.as_slice()
        else {
            panic!("{due:?}");
        };
        assert_eq!((*count, pay.emeralds, *points, *known), (2, 5, 10, None));

        notices.ready(later);
        assert!(notices.due(later + WAIT, true, true).is_empty());
    }
}
