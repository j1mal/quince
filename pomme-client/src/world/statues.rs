//! Statues (`StatueBlockTileRenderer`): Supplementaries'. The block's model is
//! the foot alone; on it stands a player's figure, which holds what is in the
//! block its own way for a sword, a tool, a candle and the rest. `statues` in
//! `modded/compat/<mod>.json` says which blocks they are.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use glam::{EulerRot, Mat4, Vec3, vec3};
use pomme_item::ItemStackData;
use pomme_registry::Registry;
use serde::Deserialize;
use simdnbt::owned::{NbtCompound, NbtTag};

use super::bell::{Face, cube};
use super::block::PropMap;
use super::shown_items::y_rot;
use crate::recipe::ItemTags;

/// `StatueBlockTileRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 60.0;
/// What a player's model is drawn for; the texture may be smaller.
const SHEET: [f32; 2] = [64.0; 2];

#[derive(Deserialize)]
struct Statue {
    texture: String,
    /// The items, or `#tags` of them, it holds up as a sword or as a tool.
    swords: Vec<String>,
    tools: Vec<String>,
    /// The blocks of a globe, held out as one.
    globes: Vec<String>,
}

static STATUES: LazyLock<HashMap<String, Statue>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        statues: HashMap<String, Statue>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return HashMap::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.statues)
        .collect()
});

/// Every texture a statue may show, for them to load.
pub fn textures() -> impl Iterator<Item = &'static str> {
    STATUES.values().map(|statue| statue.texture.as_str())
}

/// `StatueBlockTile.StatuePose`, with a globe's among [`Self::Holding`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    Standing,
    Holding,
    Candle,
    Sword,
    Tool,
}

pub struct Shown {
    pub texture: &'static str,
    pub faces: Vec<Face>,
    /// The globe in its hands: its block, its data and where its middle is.
    pub globe: Option<(String, NbtCompound, Mat4)>,
}

fn held(nbt: &NbtCompound) -> Option<ItemStackData> {
    let items = nbt.list("Items")?.compounds()?;
    crate::net::old_items::of_tag(items.first()?)
        .as_present()
        .cloned()
}

/// The figure on `block`, from its corner, if it is a statue.
pub fn figure(
    (block, properties): (&str, &PropMap),
    nbt: &NbtCompound,
    tags: &ItemTags,
    (time, partial): (i64, f32),
) -> Option<Shown> {
    let statue = STATUES.get(block)?;
    let property = |name| properties.get(name);
    let held = held(nbt);
    let is = |names: &[String]| {
        held.as_ref().is_some_and(|stack| {
            names.iter().any(|name| match name.strip_prefix('#') {
                Some(tag) => tags
                    .get(tag)
                    .is_some_and(|tag| tag.contains(&stack.kind.to_u32())),
                None => name.parse() == Ok(stack.kind),
            })
        })
    };
    let pose = match &held {
        None => Pose::Standing,
        Some(_) if is(&statue.swords) => Pose::Sword,
        Some(_) if is(&statue.tools) => Pose::Tool,
        Some(_) if property("lit") == Some("true") => Pose::Candle,
        Some(_) => Pose::Holding,
    };
    let facing = property("facing");
    let place = Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_rotation_y((180.0 - y_rot(facing)).to_radians());
    let globe = held.as_ref().filter(|_| is(&statue.globes)).map(|stack| {
        let at = place
            * Mat4::from_translation(vec3(0.0, 0.0, -0.25))
            * Mat4::from_scale(Vec3::splat(0.5));
        (stack.kind.to_str().to_owned(), named(nbt), at)
    });
    let turns = turns(pose, matches!(facing, Some("north" | "west")), {
        let waves = property("powered") == Some("true");
        waves.then(|| (time.rem_euclid(15) as f32 + partial) / 15.0)
    });
    let place = place
        * Mat4::from_scale(vec3(-1.0, -1.0, 1.0))
        * Mat4::from_translation(vec3(0.0, -0.25, 0.0))
        * Mat4::from_scale(vec3(0.5, 0.499, 0.5) / 16.0);
    Some(Shown {
        texture: &statue.texture,
        faces: body(turns).map(|face| placed(place, face)).collect(),
        globe,
    })
}

/// The name of the stack in a statue, as a block's own data has it.
fn named(nbt: &NbtCompound) -> NbtCompound {
    let mut own = NbtCompound::new();
    let items = nbt.list("Items").and_then(|items| items.compounds());
    let tag = items.and_then(|items| items.first()?.compound("tag"));
    let name = tag.and_then(|tag| tag.compound("display")?.string("Name"));
    if let Some(name) = name {
        own.insert("CustomName", NbtTag::String(name.to_owned()));
    }
    own
}

fn placed(pose: Mat4, face: Face) -> Face {
    Face {
        corners: face.corners.map(|(at, uv)| (pose.transform_point3(at), uv)),
        normal: pose.transform_vector3(face.normal).normalize_or_zero(),
    }
}

/// Each limb's turns about x, y and z.
struct Turns {
    right_arm: Vec3,
    left_arm: Vec3,
    right_leg: f32,
    left_leg: f32,
}

/// `StatueEntityModel.setupAnim`; `wave` is how far it is in a wave.
fn turns(pose: Pose, backwards: bool, wave: Option<f32>) -> Turns {
    // Arms, as shares of a half turn: raised, and brought together.
    let (raised, together) = match pose {
        Pose::Sword => (0.4, 0.15),
        Pose::Tool => (0.3, 0.15),
        Pose::Holding => (0.25, 0.0),
        Pose::Candle => (0.125, 0.0),
        Pose::Standing => (0.0, 0.0),
    };
    let mut turns = Turns {
        right_arm: vec3(-raised, -together, 0.0) * PI,
        left_arm: vec3(-raised, together, 0.0) * PI,
        right_leg: 0.0,
        left_leg: 0.0,
    };
    if pose == Pose::Standing {
        let step = if backwards { -PI / 8.0 } else { PI / 8.0 };
        (turns.left_leg, turns.right_leg) = (step, -step);
        (turns.left_arm.x, turns.right_arm.x) = (-step, step);
    }
    if let Some(wave) = wave {
        turns.right_arm = vec3(PI, 0.0, -0.5 - 0.5 * (TAU * wave).sin());
    }
    turns
}

/// `PlayerModel`'s boxes with their second layer, in its own space.
fn body(turns: Turns) -> impl Iterator<Item = Face> {
    let still = Vec3::ZERO;
    let leg = |turn| vec3(turn, 0.0, 0.0);
    let limb = [4.0, 12.0, 4.0];
    // Each: where it turns, how, its box, its and its layer's place on the
    // sheet, and how much larger the layer is.
    let parts = [
        (
            still,
            still,
            vec3(-4.0, -8.0, -4.0),
            [8.0; 3],
            [0.0, 0.0],
            [32.0, 0.0],
            0.5,
        ),
        (
            still,
            still,
            vec3(-4.0, 0.0, -2.0),
            [8.0, 12.0, 4.0],
            [16.0, 16.0],
            [16.0, 32.0],
            0.25,
        ),
        (
            vec3(-5.0, 2.0, 0.0),
            turns.right_arm,
            vec3(-3.0, -2.0, -2.0),
            limb,
            [40.0, 16.0],
            [40.0, 32.0],
            0.25,
        ),
        (
            vec3(5.0, 2.0, 0.0),
            turns.left_arm,
            vec3(-1.0, -2.0, -2.0),
            limb,
            [32.0, 48.0],
            [48.0, 48.0],
            0.25,
        ),
        (
            vec3(-1.9, 12.0, 0.0),
            leg(turns.right_leg),
            vec3(-2.0, 0.0, -2.0),
            limb,
            [0.0, 16.0],
            [0.0, 32.0],
            0.25,
        ),
        (
            vec3(1.9, 12.0, 0.0),
            leg(turns.left_leg),
            vec3(-2.0, 0.0, -2.0),
            limb,
            [16.0, 48.0],
            [0.0, 48.0],
            0.25,
        ),
    ];
    parts
        .into_iter()
        .flat_map(|(at, turn, from, size, own, layer, more)| {
            let pose = Mat4::from_translation(at)
                * Mat4::from_euler(EulerRot::ZYX, turn.z, turn.y, turn.x);
            let inner = cube(SHEET, own, from, size);
            // The layer's faces are larger, not what they show.
            let grown = cube(SHEET, layer, from, size).map(|mut face| {
                let middle = from + Vec3::from(size) / 2.0;
                for (corner, _) in &mut face.corners {
                    *corner += (*corner - middle).signum() * more;
                }
                face
            });
            inner
                .into_iter()
                .chain(grown)
                .map(move |face| placed(pose, face))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figure_stands_in_its_block() {
        let props = [("facing", "south"), ("lit", "false"), ("powered", "false")];
        let props = PropMap::from_pairs(props.to_vec());
        let shown = figure(
            ("supplementaries:statue", &props),
            &NbtCompound::new(),
            &ItemTags::from_entries([]),
            (0, 0.0),
        );
        let shown = shown.unwrap();
        assert!(shown.globe.is_none());
        assert_eq!(shown.faces.len(), 6 * 6 * 2);
        for face in &shown.faces {
            let [a, b, c, _] = face.corners.map(|(at, _)| at);
            assert!((b - a).cross(c - b).normalize().dot(face.normal) > 0.99);
            for (at, _) in face.corners {
                assert!((-0.02..1.05).contains(&at.y), "{at}");
                assert!((0.0..1.0).contains(&at.x) && (0.0..1.0).contains(&at.z));
            }
        }
    }

    #[test]
    fn it_waves_only_while_powered() {
        let still = turns(Pose::Standing, false, None);
        assert_eq!(still.right_arm.x, PI / 8.0);
        assert_eq!(turns(Pose::Standing, true, None).right_arm.x, -PI / 8.0);
        assert_eq!(turns(Pose::Sword, false, Some(0.25)).right_arm.x, PI);
    }
}
