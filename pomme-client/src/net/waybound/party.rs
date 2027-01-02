//! Waybound's parties: who shares quests with whom. The server sends all of it
//! anew after each change.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::{MapAccess, Visitor};

/// `PartyScreen.receive`: no invitation is shown longer than this.
const LONGEST: u64 = 600_000;

/// A player, by the id the server gives and the name it knows.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Member {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub leader: String,
    /// The leader first, the others as they joined.
    pub members: Vec<Member>,
}

/// An invitation: to a party, or the player who got one.
#[derive(Debug, Clone, PartialEq)]
pub struct Invitation {
    pub id: String,
    pub name: String,
    ends: Instant,
}

/// What the server last told.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// The player's own id.
    pub own: String,
    /// The party's id; empty without one.
    pub id: String,
    pub group: Option<Group>,
    /// Who in it has which rank in the guild.
    pub badges: Vec<(String, i64)>,
    pub outgoing: Vec<Invitation>,
    pub invites: Vec<Invitation>,
    /// Players who could be invited.
    pub free: Vec<Member>,
    message: String,
    pub error: bool,
}

impl View {
    pub fn leads(&self) -> bool {
        (self.group.as_ref()).is_some_and(|group| group.leader == self.own)
    }
}

#[derive(Debug)]
pub enum Said {
    View(Box<View>),
    /// Someone's invitation to a party.
    Invited {
        from: String,
        text: String,
    },
    Nothing,
}

#[derive(Default)]
pub struct Parties {
    view: Option<View>,
    /// Counts the views.
    pub version: u64,
    last_notice: String,
}

impl Parties {
    pub fn view(&self) -> Option<&View> {
        self.view.as_ref()
    }

    /// The server's answer, and whether it is a complaint.
    pub fn message(&self) -> (&str, bool) {
        let Some(view) = &self.view else {
            return ("", false);
        };
        let blank = view.message.trim().is_empty();
        let text = if blank {
            &self.last_notice
        } else {
            &view.message
        };
        (text, view.error)
    }

    /// Takes in what was said; the name of a player who sent an invitation.
    pub fn hear(&mut self, said: Said) -> Option<String> {
        match said {
            Said::Nothing => None,
            Said::Invited { from, text } => {
                self.last_notice = text;
                Some(from)
            }
            Said::View(view) => {
                let before = self.view.as_ref().map_or("", |view| &view.id);
                if before != view.id && !view.id.is_empty() {
                    self.last_notice.clear();
                }
                self.view = Some(*view);
                self.version += 1;
                None
            }
        }
    }

    /// Forgets the invitations that ended.
    pub fn tidy(&mut self, now: Instant) {
        if let Some(view) = &mut self.view {
            view.invites.retain(|invite| invite.ends > now);
            view.outgoing.retain(|invite| invite.ends > now);
        }
    }

    /// The parties that wait for an answer.
    pub fn invitations(&self, now: Instant) -> usize {
        let invites = self.view.iter().flat_map(|view| &view.invites);
        invites.filter(|invite| invite.ends > now).count()
    }
}

/// A JSON object in its own order, which tells who joined first.
#[derive(Debug)]
struct Pairs<T>(Vec<(String, T)>);

impl<T> Default for Pairs<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Pairs<T> {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reader<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Reader<T> {
            type Value = Pairs<T>;

            fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
                out.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Pairs<T>, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }
        from.deserialize_map(Reader(std::marker::PhantomData))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct File {
    notification: Option<String>,
    from: String,
    text: String,
    note_target: Option<serde::de::IgnoredAny>,
    error: bool,
    message: String,
    #[serde(rename = "self")]
    own: String,
    id: String,
    party: Option<PartyFile>,
    badges: Pairs<i64>,
    outgoing: Vec<InvitationFile>,
    invites: Vec<InvitationFile>,
    online: Vec<OnlineFile>,
}

#[derive(Deserialize)]
struct PartyFile {
    name: String,
    leader: String,
    members: Pairs<String>,
}

#[derive(Deserialize)]
struct InvitationFile {
    id: String,
    name: String,
    remaining_ms: Option<i64>,
}

#[derive(Deserialize)]
struct OnlineFile {
    #[serde(flatten)]
    player: Member,
    available: bool,
}

impl PartyFile {
    /// `PickerLayout.partyRows`.
    fn read(self) -> Group {
        let members = self.members.0.into_iter();
        let mut members: Vec<Member> = members.map(|(id, name)| Member { id, name }).collect();
        // Stable, so the others stay as they are.
        members.sort_by_key(|member| member.id != self.leader);
        Group {
            name: self.name,
            leader: self.leader,
            members,
        }
    }
}

pub fn read(json: &str, now: Instant) -> Option<Said> {
    // A list would be read as the fields in order.
    if !json.trim_start().starts_with('{') {
        return None;
    }
    let file: File = serde_json::from_str(json).ok()?;
    match file.notification.as_deref() {
        Some("invite") => {
            return Some(Said::Invited {
                from: file.from,
                text: file.text,
            });
        }
        Some(_) => return Some(Said::Nothing),
        None if file.note_target.is_some() => return Some(Said::Nothing),
        None => {}
    }
    let invitations = |files: Vec<InvitationFile>| {
        let read = |file: InvitationFile| {
            let left = file.remaining_ms.map_or(LONGEST, |ms| ms.max(0) as u64);
            Invitation {
                id: file.id,
                name: file.name,
                ends: now + Duration::from_millis(left.min(LONGEST)),
            }
        };
        files.into_iter().map(read).collect()
    };
    let free = file.online.into_iter().filter(|online| online.available);
    Some(Said::View(Box::new(View {
        own: file.own,
        id: file.id,
        group: file.party.map(PartyFile::read),
        badges: file.badges.0,
        outgoing: invitations(file.outgoing),
        invites: invitations(file.invites),
        free: free.map(|online| online.player).collect(),
        message: file.message,
        error: file.error,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARTY: &str = r#"{"error":false,"message":"","self":"c","id":"p1","party":{"name":"Us",
        "leader":"b","members":{"z":"Zed","b":"Bea","c":"Cy"}},"badges":{"b":2},
        "outgoing":[{"id":"q","name":"Quin","remaining_ms":5000}],"invites":[],
        "online":[{"id":"c","name":"Cy","available":false},{"id":"q","name":"Quin","available":true}]}"#;

    fn view(json: &str, now: Instant) -> Box<View> {
        match read(json, now) {
            Some(Said::View(view)) => view,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_leader_comes_first_and_the_rest_as_they_joined() {
        let view = view(PARTY, Instant::now());
        let group = view.group.as_ref().unwrap();
        let names: Vec<_> = group.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Bea", "Zed", "Cy"]);
        assert!(!view.leads());
        assert_eq!(view.badges, [("b".to_owned(), 2)]);
        let free: Vec<_> = view.free.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(free, ["Quin"]);
    }

    #[test]
    fn invitations_end() {
        let now = Instant::now();
        let mut parties = Parties::default();
        let invited = r#"{"self":"c","message":"","invites":[
            {"id":"p1","name":"Us","remaining_ms":5000},
            {"id":"p2","name":"Them","remaining_ms":99999999999},
            {"id":"p3","name":"Late","remaining_ms":-4}]}"#;
        parties.hear(read(invited, now).unwrap());
        assert_eq!(parties.invitations(now), 2);
        let later = now + Duration::from_secs(6);
        assert_eq!(parties.invitations(later), 1);
        parties.tidy(later);
        assert_eq!(parties.view().unwrap().invites.len(), 1);
        assert_eq!(parties.invitations(now + Duration::from_secs(601)), 0);
    }

    #[test]
    fn a_notice_is_told_until_the_party_is_another() {
        let now = Instant::now();
        let mut parties = Parties::default();
        let invite = r#"{"notification":"invite","from":"Bea","text":"Us"}"#;
        let from = parties.hear(read(invite, now).unwrap());
        assert_eq!(from.as_deref(), Some("Bea"));
        parties.hear(read(r#"{"self":"c","message":" "}"#, now).unwrap());
        assert_eq!(parties.message(), ("Us", false));
        parties.hear(read(PARTY, now).unwrap());
        assert_eq!(parties.message(), ("", false));
        let refused = r#"{"self":"c","message":"No.","error":true}"#;
        parties.hear(read(refused, now).unwrap());
        assert_eq!(parties.message(), ("No.", true));
    }

    #[test]
    fn what_isnt_a_view_is_refused() {
        let now = Instant::now();
        assert!(read("[]", now).is_none());
        assert!(read(r#"{"party":{"name":1}}"#, now).is_none());
        let other = read(r#"{"notification":"later"}"#, now);
        assert!(matches!(other, Some(Said::Nothing)));
    }
}
