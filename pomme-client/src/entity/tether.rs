//! Chains of boxes that mods draw from an entity to another: the lash of a
//! whip, a neck. `tethers` in `modded/compat/<mod>.json` gives their numbers
//! (docs/modded/entities.md); `app/phases/tether.rs` draws them.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde::Deserialize;

/// Where the translation puts the other entity's id, how far the chain has
/// come, and [`State::flags`]. No entity's own data gets there.
pub const FROM_INDEX: u8 = 0xF8;
pub const PROGRESS_INDEX: u8 = 0xF9;
pub const FLAGS_INDEX: u8 = 0xFA;

const CLAW: i32 = 1;
const RETRACTING: i32 = 2;

/// One type's chain. Its data is numbered as with no other mod there.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// The data entry with the id of the entity the chain comes from.
    pub from: u8,
    /// How the chain reaches out. It is always whole without.
    pub reach: Option<Reach>,
    pub link: Link,
    pub tip: Option<Tip>,
    /// A whip: who holds it, and how it leaves their hand.
    pub held: Option<Held>,
    /// A neck: how it is fixed to the body.
    pub neck: Option<Neck>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reach {
    /// The entry counting up to `ticks`, a tick at a time.
    progress: u8,
    pub ticks: f32,
    /// The entry saying it goes back, and the one for having a claw.
    retracting: u8,
    claw: u8,
}

/// A piece of the chain, a block long until it is stretched.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// By the look of the entity.
    textures: Vec<String>,
    pub sheet: f32,
    pub shape: Shape,
    #[serde(default = "whole")]
    pub thickness: f32,
    /// The longest a piece gets, in blocks.
    pub step: f64,
    /// How little a long way counts in choosing the next piece's direction.
    pub bend: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tip {
    texture: String,
    pub sheet: f32,
    /// How high its root is, in sixteenths.
    pub up: f32,
    /// How far its parts open, in degrees.
    #[serde(default)]
    pub opens: f32,
    pub parts: Vec<TipPart>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TipPart {
    pub at: [f32; 3],
    /// Around x, y and z, in radians.
    pub turn: [f32; 3],
    pub shape: Shape,
}

/// `ModelPart.Cube`, in sixteenths.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub uv: [f32; 2],
    pub from: [f32; 3],
    pub size: [f32; 3],
    #[serde(default)]
    pub mirror: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Held {
    pub item: String,
    /// The shares of the eye height the hand is lower by from behind, and
    /// higher by before the eyes.
    pub lower: f64,
    pub higher: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Neck {
    /// The body's type. Its recording was made before its first tick, when
    /// it still draws the head itself.
    body: String,
    /// How far under the body's top it begins.
    pub below: f64,
    /// The gap left at its end.
    pub gap: f64,
}

fn whole() -> f32 {
    1.0
}

static DECLARED: LazyLock<HashMap<String, Spec>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        tethers: HashMap<String, Spec>,
    }
    let read = |(id, json): &(&str, &str)| match serde_json::from_str::<File>(json) {
        Ok(file) => file.tethers,
        Err(error) => {
            tracing::warn!("The chains of {id} can't be read: {error}");
            HashMap::new()
        }
    };
    crate::compat::FILES.iter().flat_map(read).collect()
});

/// The chain of the entity type `name`.
pub fn of_type(name: &str) -> Option<&'static Spec> {
    DECLARED.get(name)
}

/// A quad by where its corners are on the sheet.
pub type Place = [[u32; 2]; 4];

pub fn place(quad: &super::recorded::PosedQuad) -> Place {
    quad.corners
        .map(|(_, uv, _)| uv.to_array().map(f32::to_bits))
}

/// The quads in the recording of the body `name` that are its head's.
pub fn head_of(name: &str) -> Option<&'static HashSet<Place>> {
    static HEADS: LazyLock<HashMap<&'static str, HashSet<Place>>> = LazyLock::new(|| {
        let heads = DECLARED.iter().filter_map(|(head, spec)| {
            let recording = super::recorded::of_type(head)?;
            let still = super::recorded::Walk::default();
            let quads = recording.pose(0, 0.0, &still, 0.0, 0.0, None);
            let body = spec.neck.as_ref()?.body.as_str();
            Some((body, quads.iter().map(place).collect()))
        });
        heads.collect()
    });
    HEADS.get(name)
}

pub fn textures() -> impl Iterator<Item = &'static str> {
    DECLARED.values().flat_map(|spec| {
        let tip = spec.tip.iter().map(|tip| tip.texture.as_str());
        spec.link.textures.iter().map(String::as_str).chain(tip)
    })
}

impl Link {
    pub fn texture(&self, look: usize) -> Option<u16> {
        let name = self.textures.get(look).or(self.textures.first())?;
        super::recorded::texture_index(name)
    }
}

impl Tip {
    pub fn texture(&self) -> Option<u16> {
        super::recorded::texture_index(&self.texture)
    }
}

/// What an entity's data says of its chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub from: i32,
    pub progress: f32,
    flags: i32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            from: -1,
            progress: 0.0,
            flags: CLAW,
        }
    }
}

impl State {
    /// From the entity data `data` gives, by its number with no other mod.
    pub fn read<'a>(spec: &Spec, data: impl Fn(u8) -> Option<&'a [u8]>) -> Self {
        let mut state = Self::default();
        if let Some(from) = data(spec.from).and_then(varint) {
            state.from = from;
        }
        let Some(reach) = &spec.reach else {
            return state;
        };
        let progress = data(reach.progress).and_then(|value| value.try_into().ok());
        if let Some(progress) = progress.map(f32::from_be_bytes).filter(|p| p.is_finite()) {
            state.progress = progress;
        }
        let flag = |index, default| data(index).map_or(default, |value| value == [1]);
        state.flags = 0;
        if flag(reach.claw, true) {
            state.flags |= CLAW;
        }
        if flag(reach.retracting, false) {
            state.flags |= RETRACTING;
        }
        state
    }

    pub fn flags(&self) -> i32 {
        self.flags
    }
}

fn varint(value: &[u8]) -> Option<i32> {
    let mut read = 0u32;
    for (at, byte) in value.iter().take(5).enumerate() {
        read |= u32::from(byte & 0x7F) << (7 * at);
        if byte & 0x80 == 0 {
            return Some(read as i32);
        }
    }
    None
}

/// An entity's chain.
#[derive(Clone, Copy)]
pub struct Tether {
    pub spec: &'static Spec,
    state: State,
    prev_progress: f32,
}

impl Tether {
    pub fn new(spec: &'static Spec) -> Self {
        Self {
            spec,
            state: State::default(),
            prev_progress: 0.0,
        }
    }

    pub fn from(&self) -> i32 {
        self.state.from
    }

    pub fn set_from(&mut self, from: i32) {
        self.state.from = from;
    }

    pub fn set_progress(&mut self, progress: f32) {
        self.state.progress = progress;
    }

    pub fn set_flags(&mut self, flags: i32) {
        self.state.flags = flags;
    }

    pub fn has_tip(&self) -> bool {
        self.state.flags & (CLAW | RETRACTING) != 0
    }

    /// The client counts too, and doesn't wait for the server's number.
    pub fn tick(&mut self) {
        let Some(reach) = &self.spec.reach else {
            return;
        };
        self.prev_progress = self.state.progress;
        if self.state.flags & RETRACTING == 0 {
            if self.state.progress < reach.ticks {
                self.state.progress += 1.0;
            }
        } else if self.state.progress > 0.0 {
            self.state.progress -= 1.0;
        }
    }

    /// How much of the way the chain has come, up to 1.
    pub fn reached(&self, partial: f32) -> f32 {
        let Some(reach) = &self.spec.reach else {
            return 1.0;
        };
        let progress = self.prev_progress + (self.state.progress - self.prev_progress) * partial;
        (progress / reach.ticks).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whip() -> &'static Spec {
        of_type("alexsmobs:tendon_segment").unwrap()
    }

    #[test]
    fn a_whip_reads_its_data() {
        assert_eq!(State::read(whip(), |_| None), State::default());
        let three = 3.0f32.to_be_bytes();
        let data = |index| match index {
            9 => Some(&[0xAC, 0x02][..]),
            12 => Some(&three[..]),
            14 => Some(&[1][..]),
            15 => Some(&[0][..]),
            _ => None,
        };
        let state = State::read(whip(), data);
        assert_eq!(
            (state.from, state.progress, state.flags()),
            (300, 3.0, RETRACTING)
        );
        // Nobody, as the server writes it.
        let nobody = [0xFF, 0xFF, 0xFF, 0xFF, 0x0F];
        assert_eq!(State::read(whip(), |_| Some(&nobody)).from, -1);
    }

    #[test]
    fn a_whip_reaches_out_and_back() {
        let mut whip = Tether::new(whip());
        whip.tick();
        assert!((whip.reached(0.5) - 0.5 / 3.0).abs() < 1e-6);
        (0..5).for_each(|_| whip.tick());
        assert_eq!(whip.reached(1.0), 1.0);
        whip.set_flags(RETRACTING);
        assert!(whip.has_tip());
        (0..5).for_each(|_| whip.tick());
        assert_eq!(whip.reached(1.0), 0.0);
    }

    /// A misspelt key would leave out every chain of the mod.
    #[test]
    fn every_declared_chain_is_read() {
        for (_, json) in crate::compat::FILES {
            let file: serde_json::Value = serde_json::from_str(json).unwrap();
            let Some(tethers) = file.get("tethers").and_then(|t| t.as_object()) else {
                continue;
            };
            for name in tethers.keys() {
                assert!(of_type(name).is_some(), "{name}");
            }
        }
    }
}
