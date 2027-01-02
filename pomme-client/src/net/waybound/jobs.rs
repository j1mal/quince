//! Waybound's community: jobs the players of a server post for each other at a
//! Quest Board. The server holds what is paid and says what one may do.

use serde_json::Value;
use uuid::Uuid;

use super::requests::{flag, text, whole};

/// More than a page has; the mod sends ten.
const MAX_JOBS: usize = 64;

/// So many of an item, by its 1.20.1 name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Goods {
    pub item: String,
    pub count: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Job {
    /// Its id and, after a slash, which state of it this is.
    pub reference: String,
    /// Who posted it, and who took it on.
    pub name: String,
    pub worker_name: String,
    pub wanted: Goods,
    pub reward: Goods,
    /// The player posted it.
    pub owner: bool,
    /// The player took it on.
    pub worker: bool,
    /// For members of the guild only.
    pub guild: bool,
    /// Ticks.
    pub left: i64,
    pub refund: bool,
    pub assigned: bool,
    /// One of the two wants to cancel it.
    pub pending: bool,
    /// What the player may do.
    pub claim: bool,
    pub accept: bool,
    pub cancel: bool,
    pub moderate: bool,
}

impl Job {
    fn read(from: &Value) -> Option<Self> {
        let goods = |item, count| Goods {
            item: text(from, item).unwrap_or_default(),
            count: whole(from, count),
        };
        Some(Self {
            reference: text(from, "ref").filter(|name| !name.is_empty())?,
            name: text(from, "name").unwrap_or_default(),
            worker_name: text(from, "worker_name").unwrap_or_default(),
            wanted: goods("wanted", "amount"),
            reward: goods("reward", "pay"),
            owner: flag(from, "owner"),
            worker: flag(from, "worker"),
            guild: flag(from, "guild"),
            left: whole(from, "left"),
            refund: flag(from, "refund"),
            assigned: flag(from, "assigned"),
            pending: flag(from, "pending"),
            claim: flag(from, "claim"),
            accept: flag(from, "accept"),
            cancel: flag(from, "cancel"),
            moderate: flag(from, "moderate"),
        })
    }

    pub fn id(&self) -> &str {
        self.reference.split('/').next().unwrap_or_default()
    }
}

/// A page of the jobs there are, with what came of the last action.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Jobs {
    /// Names the visit to the server from here on.
    pub session: Uuid,
    /// The visit this is the answer to.
    pub of: Uuid,
    /// The visit is over.
    pub closed: bool,
    /// Sent because something changed, not as an answer.
    pub live: bool,
    pub result: String,
    /// `None` when the server can't show any.
    pub jobs: Option<Vec<Job>>,
    pub page: i64,
    pub more: bool,
    /// Whether the player is in the guild.
    pub member: bool,
    /// Whether new jobs can be posted.
    pub enabled: bool,
    /// How long a job stays.
    pub days: i64,
    /// The job that was just taken on.
    pub accepted: Option<String>,
}

impl Jobs {
    /// `None` for a station that isn't the community's.
    pub(super) fn read(from: &Value) -> Option<Self> {
        let id = |name| text(from, name).and_then(|id| Uuid::parse_str(&id).ok());
        let jobs = from.get("jobs").and_then(Value::as_array);
        Some(Self {
            of: id("community_of")?,
            session: id("session").unwrap_or_default(),
            closed: flag(from, "closed"),
            live: flag(from, "live"),
            result: text(from, "result").unwrap_or_default(),
            jobs: jobs.map(|jobs| jobs.iter().take(MAX_JOBS).filter_map(Job::read).collect()),
            page: whole(from, "page"),
            more: flag(from, "more"),
            member: flag(from, "member"),
            enabled: flag(from, "enabled"),
            days: whole(from, "days"),
            accepted: text(from, "accepted_ref"),
        })
    }

    /// The same job, also when it has changed since.
    pub fn find(&self, reference: &str) -> Option<&Job> {
        let id = reference.split('/').next().filter(|id| !id.is_empty())?;
        self.jobs.iter().flatten().find(|job| job.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_job_is_found_again_after_it_changed() {
        let of = Uuid::from_u128(7).to_string();
        let jobs =
            json!([{"ref": "abc/2", "wanted": "minecraft:dirt", "amount": 3}, {"name": "x"}]);
        let page = Jobs::read(&json!({"community_of": of, "jobs": jobs})).unwrap();
        assert_eq!(page.jobs.as_ref().unwrap().len(), 1);
        assert_eq!(page.find("abc/1").unwrap().wanted.count, 3);
        assert_eq!(page.find("ab/2"), None);
        assert_eq!(page.find(""), None);
    }

    #[test]
    fn only_the_communitys_stations_are_read() {
        assert_eq!(Jobs::read(&json!({"offers": []})), None);
        let of = Uuid::from_u128(7).to_string();
        let none = Jobs::read(&json!({"community_of": of, "jobs": 3, "page": -2})).unwrap();
        assert_eq!((none.jobs, none.page), (None, 0));
    }
}
