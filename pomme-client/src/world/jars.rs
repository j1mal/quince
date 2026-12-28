//! What is in a jar or a cage: liquid, a fish or another caught mob
//! (`JarBlockTileRenderer` and `CageBlockTileRenderer`), Supplementaries'.
//! `jars` in `modded/compat/<mod>.json` says which blocks, and what the
//! liquids look like.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock};

use glam::{DVec3, Mat4, Vec3, vec3};
use pomme_registry::builtin::EntityKind;
use serde::Deserialize;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

use super::bell::Face;
use super::cauldrons::{self, Fluid};
use crate::entity::recorded::{self, PosedQuad, Recording, Walk};
use crate::entity::{LivingEntity, saved_int};
use crate::position::BlockPos;

/// `CageBlockTileRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 80.0;
/// The most caught mobs drawn at once; ours, as the server says how many.
pub const MOST_MOBS: usize = 128;
/// A caught mob's largest size; ours too. The mod only makes them smaller.
const LARGEST: f32 = 4.0;
/// How full a jar is that has a water animal in it.
const AQUARIUM: f32 = 0.75;
/// The ticks after which a caught mob's age starts again, for exact fractions.
const LONGEST: i64 = 1 << 16;
const SAND: &str = "sand";
const WATER: &str = "moonlight:water";

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Jars {
    blocks: HashMap<String, Jar>,
    /// The blocks that only hold mobs.
    cages: Vec<String>,
    /// The mobs a jar has water and sand for.
    in_water: Vec<String>,
    /// The mobs that move in one; the mod knows no others, which stay as they
    /// were caught.
    lively: Vec<String>,
    /// The sheet of the flat fish.
    fish: String,
    fluids: HashMap<String, Fluid>,
}

/// The room for liquid in a jar, in sixteenths, and how much fills it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Jar {
    width: f32,
    height: f32,
    bottom: f32,
    capacity: f32,
}

static JARS: LazyLock<Option<Jars>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        jars: Option<Jars>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return None;
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.jars;
    crate::compat::FILES.iter().find_map(|(_, json)| read(json))
});

/// The images of liquids and sand, for the blocks atlas.
pub fn atlas_sprites<'a>() -> impl Iterator<Item = &'a str> {
    let fluids = JARS.iter().flat_map(|jars| jars.fluids.values());
    fluids
        .map(|fluid| -> &'a str { cauldrons::atlas_name(&fluid.texture) })
        .chain(JARS.iter().map(|_| SAND))
}

/// Every other texture a jar may show.
pub fn textures() -> impl Iterator<Item = &'static str> {
    JARS.iter().map(|jars| jars.fish.as_str())
}

#[derive(Clone, Copy)]
pub enum Mob {
    Vanilla(EntityKind),
    /// A mod's, as it was recorded. What its look depends on isn't in the
    /// block's tag as it is sent for one that walks about, so it has its first.
    Recorded(&'static Recording),
}

/// A mob in a jar or a cage, from the block's own tag. Only the mob itself
/// is read: what it rides or carries along is left out.
#[derive(Clone)]
pub struct Caught {
    pub mob: Mob,
    lively: bool,
    pub data: NbtCompound,
    pub scale: f32,
    /// Where its feet are in the block.
    pub at: DVec3,
    entity: OnceLock<Arc<LivingEntity>>,
}

impl Caught {
    /// The mob that `nbt` says is in its block, unless it is a flat fish.
    pub fn held(nbt: &NbtCompound) -> Option<Self> {
        let jars = JARS.as_ref()?;
        if nbt.contains("BucketHolder") || fish(nbt).is_some() {
            return None;
        }
        let holder = nbt.compound("MobHolder")?;
        let data = holder.compound("EntityData")?;
        let scale = holder.float("Scale").unwrap_or(0.0);
        if !(scale > 0.0 && scale <= LARGEST) {
            return None;
        }
        let id = data.string("id")?.to_str();
        let mob = match recorded::of_type(&id) {
            Some(recording) => Mob::Recorded(recording),
            None => Mob::Vanilla(id.parse().ok()?),
        };
        Some(Self {
            mob,
            lively: jars.lively.iter().any(|name| **name == *id),
            data: data.clone(),
            scale,
            at: within_block(data),
            entity: OnceLock::new(),
        })
    }

    /// The mob itself, which `build` makes when it is first drawn.
    pub fn entity(&self, build: impl FnOnce() -> LivingEntity) -> &LivingEntity {
        self.entity.get_or_init(|| Arc::new(build()))
    }

    /// A mod's mob in its block, which faces `y_rot`.
    pub fn posed(&self, y_rot: f32, (time, partial): (i64, f32)) -> Vec<PosedQuad> {
        let Mob::Recorded(recording) = self.mob else {
            return Vec::new();
        };
        let age = match self.lively {
            true => time.rem_euclid(LONGEST) as f32 + partial,
            false => 0.0,
        };
        let mut quads = recording.pose(0, age, &Walk::default(), partial, y_rot, None);
        for (at, ..) in quads.iter_mut().flat_map(|quad| &mut quad.corners) {
            *at = self.at.as_vec3() + *at * self.scale;
        }
        quads
    }
}

/// `CageBlockTileRenderer.relativeOffset` of where the mob was saved.
fn within_block(data: &NbtCompound) -> DVec3 {
    match data.get("Pos") {
        Some(NbtTag::List(NbtList::Double(at))) if at.len() == 3 => {
            let at = DVec3::new(at[0], at[1], at[2]);
            if at.is_finite() {
                at.map(|part| part.rem_euclid(1.0))
            } else {
                DVec3::ZERO
            }
        }
        _ => DVec3::ZERO,
    }
}

/// Whether the block `name` shows the mob in it.
pub fn holds_mobs(name: &str) -> bool {
    JARS.as_ref().is_some_and(|jars| {
        jars.blocks.contains_key(name) || jars.cages.iter().any(|cage| cage == name)
    })
}

/// The place on the sheet of the flat fish in `nbt`'s block.
fn fish(nbt: &NbtCompound) -> Option<i32> {
    let holder = nbt
        .compound("BucketHolder")
        .or_else(|| nbt.compound("MobHolder"))?;
    saved_int(holder, "FishTexture").filter(|index| *index != 0)
}

/// Whether the mob in `nbt`'s block has water around it.
fn in_water(jars: &Jars, nbt: &NbtCompound) -> bool {
    if fish(nbt).is_some() {
        return true;
    }
    let mob = || {
        let data = nbt.compound("MobHolder")?.compound("EntityData")?;
        Some(data.string("id")?.to_str().into_owned())
    };
    mob().is_some_and(|mob| jars.in_water.contains(&mob))
}

/// A box of an image of the blocks atlas.
pub struct Filling {
    pub texture: &'static str,
    pub color: u32,
    pub light: u8,
    /// Whether it shows what is behind it, as sand doesn't.
    pub clear: bool,
    pub faces: Vec<Face>,
}

/// What the jar `block` is filled with.
pub fn fillings(block: &str, nbt: &NbtCompound) -> Vec<Filling> {
    let Some((jars, jar)) = JARS
        .as_ref()
        .and_then(|jars| Some((jars, jars.blocks.get(block)?)))
    else {
        return Vec::new();
    };
    let liquid = |fluid: &'static Fluid, color, full, light| Filling {
        texture: cauldrons::atlas_name(&fluid.texture),
        color,
        light,
        clear: true,
        faces: cuboid(
            jar.width / 16.0,
            jar.height * full / 16.0,
            jar.bottom / 16.0,
        ),
    };
    let mut all = Vec::new();
    if in_water(jars, nbt) {
        all.push(Filling {
            texture: SAND,
            color: 0xFF_FFFF,
            light: 0,
            clear: false,
            faces: cuboid(
                jar.width * 0.99 / 16.0,
                jar.height / 12.0 / 16.0,
                jar.bottom / 16.0 + 0.0015,
            ),
        });
        if let Some(water) = jars.fluids.get(WATER) {
            all.push(liquid(water, water.color(None), AQUARIUM, 0));
        }
    }
    all.extend(nbt.compound("FluidHolder").and_then(|held| {
        let fluid = jars.fluids.get(&*cauldrons::id(held)?.to_str())?;
        let count = saved_int(held, "count").or_else(|| saved_int(held, "Count"))?;
        let full = count as f32 / jar.capacity;
        (count > 0).then(|| liquid(fluid, fluid.color(Some(held)), full.min(1.0), fluid.light))
    }));
    all
}

/// Moonlight's `VertexUtil.addCube`, `width` wide, standing at `bottom` in the
/// middle of the block. Its images are mirrored, as seen from outside.
pub(super) fn cuboid(width: f32, height: f32, bottom: f32) -> Vec<Face> {
    let half = width / 2.0;
    let middle = Mat4::from_translation(vec3(0.5, bottom + height / 2.0, 0.5));
    let side = |turn: Mat4, out: f32, up: f32| {
        let pose = middle * turn * Mat4::from_translation(vec3(0.0, 0.0, -out));
        let top = 1.0 - up * 2.0;
        let corners = [
            (-half, up, 0.0, top),
            (half, up, width, top),
            (half, -up, width, 1.0),
            (-half, -up, 0.0, 1.0),
        ];
        Face {
            corners: corners.map(|(x, y, u, v)| (pose.transform_point3(vec3(x, y, 0.0)), [u, v])),
            normal: pose.transform_vector3(Vec3::NEG_Z),
        }
    };
    let quarter = std::f32::consts::FRAC_PI_2;
    let around = (0..4).map(|at| Mat4::from_rotation_y(quarter * at as f32));
    let ends = [quarter, -quarter].map(Mat4::from_rotation_x);
    around
        .map(|turn| side(turn, half, height / 2.0))
        .chain(ends.map(|turn| side(turn, height / 2.0, half)))
        .collect()
}

/// The flat fish in the jar `block` and its glow, which has the light of a
/// lamp, on the fish's sheet. Of `millis`, the time, and where the block is
/// comes where the fish swims.
pub fn swimming(
    block: &str,
    nbt: &NbtCompound,
    (millis, pos): (i64, BlockPos),
) -> Option<(&'static str, [Face; 2])> {
    let jars = JARS.as_ref()?;
    let jar = jars.blocks.get(block)?;
    let index = fish(nbt)?;
    // `BlockPos.asLong`.
    let place = (i64::from(pos.x) << 38) | ((i64::from(pos.z) << 38) as u64 >> 26) as i64;
    let time = millis.wrapping_add(place | i64::from(pos.y & 0xFFF));
    let turned = |lap: i64, per_degree: f32| ((time % lap) as f32 / per_degree).to_radians();
    let wiggle = 0.015 * turned(1080, 3.0).sin();
    let bob = 0.1 * turned(126_000, 350.0).sin();
    let pose = Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_rotation_y(-turned(28_800, 80.0))
        * Mat4::from_scale(Vec3::splat(0.625))
        * Mat4::from_translation(vec3(0.0, -0.2, -0.335 * (jar.width / 16.0) / 0.5));
    // Eight fish of 5 by 4 texels in each column of a sheet of 64 by 32.
    let (wide, high) = (5.0 / 64.0, 4.0 / 32.0);
    let (u, v) = ((index / 8) as f32 * wide, (index % 8) as f32 * high);
    let (half, up) = (wide * 2.0 - (wiggle / 2.0).abs(), high);
    let face = |glow: f32| Face {
        corners: [
            (half, -up, wiggle, u, v + high),
            (-half, -up, -wiggle, u + wide, v + high),
            (-half, up, -wiggle, u + wide, v),
            (half, up, wiggle, u, v),
        ]
        .map(|(x, y, z, u, v)| (pose.transform_point3(vec3(x, y + bob, z)), [u + glow, v])),
        normal: Vec3::Y,
    };
    Some((&jars.fish, [face(0.0), face(0.5)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(values: Vec<(&str, NbtTag)>) -> NbtCompound {
        let values = values.into_iter();
        NbtCompound::from_values(values.map(|(key, tag)| (key.into(), tag)).collect())
    }

    fn mob(id: &str, scale: f32, at: Vec<f64>) -> NbtCompound {
        let data = compound(vec![
            ("id", NbtTag::String(id.into())),
            ("Pos", NbtTag::List(NbtList::Double(at))),
        ]);
        let holder = compound(vec![
            ("EntityData", NbtTag::Compound(data)),
            ("Scale", NbtTag::Float(scale)),
        ]);
        compound(vec![("MobHolder", NbtTag::Compound(holder))])
    }

    fn liquid(id: &str, count: i8) -> NbtCompound {
        let held = compound(vec![
            ("id", NbtTag::String(id.into())),
            ("count", NbtTag::Byte(count)),
        ]);
        compound(vec![("FluidHolder", NbtTag::Compound(held))])
    }

    fn top(filling: &Filling) -> f32 {
        let corners = filling.faces.iter().flat_map(|face| face.corners);
        corners.map(|(at, _)| at.y).fold(0.0, f32::max)
    }

    const HERE: BlockPos = BlockPos { x: 5, y: 64, z: -9 };
    const JAR: &str = "supplementaries:jar";

    #[test]
    fn liquid_rises_with_how_much_there_is() {
        let half = fillings(JAR, &liquid("moonlight:lava", 6));
        assert_eq!((half.len(), half[0].light), (1, 15));
        assert!((top(&half[0]) - 7.0 / 16.0).abs() < 1e-5);
        let too_much = fillings(JAR, &liquid("moonlight:lava", 100));
        assert!((top(&too_much[0]) - 13.0 / 16.0).abs() < 1e-5);
        for nothing in [
            liquid("moonlight:lava", 0),
            liquid("moonlight:lava", -5),
            liquid("no:such", 4),
            NbtCompound::new(),
        ] {
            assert!(fillings(JAR, &nothing).is_empty());
        }
        assert!(fillings("minecraft:stone", &liquid("moonlight:lava", 6)).is_empty());
    }

    #[test]
    fn faces_look_away_from_the_middle() {
        for face in cuboid(0.5, 0.75, 0.0625) {
            let sum: Vec3 = face.corners.iter().map(|(at, _)| *at).sum();
            let out = sum / 4.0 - vec3(0.5, 0.0625 + 0.375, 0.5);
            assert!((out.normalize() - face.normal).length() < 1e-4);
        }
    }

    #[test]
    fn a_caught_mob_stands_where_it_was_saved() {
        let pig = Caught::held(&mob("minecraft:pig", 0.5, vec![-3.25, 64.1, 7.5])).unwrap();
        assert!(matches!(pig.mob, Mob::Vanilla(EntityKind::Pig)) && pig.scale == 0.5);
        assert!((pig.at - DVec3::new(0.75, 0.1, 0.5)).length() < 1e-9);
        let odd = Caught::held(&mob("minecraft:pig", 1.0, vec![f64::NAN, 0.0, 0.0])).unwrap();
        assert_eq!(odd.at, DVec3::ZERO);
        for scale in [f32::NAN, f32::INFINITY, 0.0, -1.0, 1000.0] {
            assert!(Caught::held(&mob("minecraft:pig", scale, vec![])).is_none());
        }
        assert!(Caught::held(&mob("no:such", 1.0, vec![])).is_none());
    }

    #[test]
    fn a_mods_mob_only_moves_if_its_mod_makes_it() {
        let recording: &'static Recording =
            Box::leak(Box::new(recorded::tests::recording(0).unwrap()));
        let mut caught = Caught::held(&mob("minecraft:pig", 0.5, vec![0.5, 0.0, 0.5])).unwrap();
        assert!(caught.posed(0.0, (0, 0.0)).is_empty());
        caught.mob = Mob::Recorded(recording);
        let corner = |caught: &Caught, time| caught.posed(0.0, (time, 0.0))[0].corners[0].0;
        let still = corner(&caught, 0);
        assert_eq!(still, corner(&caught, 7));
        caught.lively = true;
        assert_ne!(still, corner(&caught, 7));
        assert!(corner(&caught, i64::MIN).is_finite());
    }

    #[test]
    fn water_animals_have_water_and_sand() {
        let textures = |nbt| {
            let all = fillings(JAR, &nbt).into_iter();
            all.map(|filling| filling.texture).collect::<Vec<_>>()
        };
        let axolotl = mob("minecraft:axolotl", 1.0, vec![]);
        assert_eq!(textures(axolotl), [SAND, "water_still"]);
        assert!(textures(mob("minecraft:pig", 1.0, vec![])).is_empty());
    }

    #[test]
    fn a_flat_fish_swims_around_the_jar() {
        let bucket = |index| {
            let holder = compound(vec![("FishTexture", NbtTag::Int(index))]);
            compound(vec![("BucketHolder", NbtTag::Compound(holder))])
        };
        let at = |millis| swimming(JAR, &bucket(2), (millis, HERE)).unwrap().1[0].corners[0].0;
        assert!(at(0).distance(at(14_400)) > 0.3);
        assert!(swimming(JAR, &bucket(0), (0, HERE)).is_none());
        assert!(Caught::held(&bucket(2)).is_none());
        for (index, millis) in [(i32::MIN, i64::MAX), (i32::MAX, i64::MIN)] {
            let (_, faces) = swimming(JAR, &bucket(index), (millis, HERE)).unwrap();
            let corners = faces.iter().flat_map(|face| face.corners);
            assert!(corners.into_iter().all(|(at, _)| at.is_finite()));
        }
    }
}
