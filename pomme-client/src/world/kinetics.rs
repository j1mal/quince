//! The turning parts of machines driven by shafts: Create's
//! (`KineticBlockEntityRenderer` and those built on it). `kinetics` in
//! `modded/compat/<mod>.json` says which models a block adds, where they
//! point and what turns them. The server sends each machine's speed.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{IVec3, Mat4, Vec3};
use serde::Deserialize;
use simdnbt::owned::NbtCompound;

use super::block::model::{BakedModel, BakedQuad};
use super::block::render_assets::BlockRenderAssets;
use super::block::{BlockStateData, PropMap};
use crate::position::BlockPos;
use crate::renderer::chunk::atlas::AtlasUVMap;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};

/// `SafeBlockEntityRenderer` keeps `BlockEntityRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 64.0;
/// Faster than any machine goes, so that no angle overflows.
const MOST_SPEED: f32 = 1024.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Machine {
    axis: Axis,
    /// The block's own model is one of the parts, and not in the chunk.
    #[serde(default)]
    hidden: bool,
    /// A property and its value without which nothing is added.
    only: Option<(String, String)>,
    parts: Vec<Part>,
}

/// What the block turns about (`IRotate.getRotationAxis`).
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Axis {
    Y,
    /// Its `axis`.
    Own,
    /// That of its `facing`.
    Facing,
    /// `DirectionalAxisKineticBlock`'s, across its `facing`.
    Across,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    model: String,
    at: At,
    #[serde(default)]
    turn: Turn,
    #[serde(default)]
    moves: Option<Moves>,
}

/// Where a model points. One named for an upright block points up, the others
/// south.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum At {
    /// As it is.
    Still,
    /// Upright, along the axis.
    Along,
    /// Upright, to the `facing`.
    Upright,
    Front,
    Back,
    /// One to each end of the axis.
    Ends,
    /// As `Ends`, for those whose `top_shaft` or `bottom_shaft` is there.
    OpenEnds,
    /// One to each side off the axis.
    Sides,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Turn {
    #[default]
    Speed,
    /// With the offset of a large cogwheel.
    LargeCog,
    /// `SplitShaftRenderer`, whose far side stops when it has a signal.
    Clutch,
    /// The same, turning the other way.
    Gearshift,
    /// `EncasedFanRenderer`'s blades.
    Fan,
    /// `MechanicalMixerRenderer`'s head.
    Mixer,
    Not,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Moves {
    Press,
    Mixer,
}

static MACHINES: LazyLock<HashMap<String, Machine>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        kinetics: HashMap<String, Machine>,
    }
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return HashMap::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.kinetics)
        .collect()
});

/// The models that no block has, for them to be baked.
pub fn models() -> impl Iterator<Item = String> {
    MACHINES
        .values()
        .flat_map(|machine| &machine.parts)
        .map(|part| part.model.clone())
}

pub fn is_machine(block: &str) -> bool {
    MACHINES.contains_key(block)
}

/// Takes the mesh of a block that turns as a whole out of the chunks.
// TODO: the cracks of breaking one, which follow this mesh.
pub fn hide(model: &mut BakedModel, block: &str) {
    if MACHINES.get(block).is_some_and(|machine| machine.hidden) {
        model.quads.clear();
    }
}

fn direction(name: &str) -> Option<IVec3> {
    Some(match name {
        "down" => IVec3::NEG_Y,
        "up" => IVec3::Y,
        "north" => IVec3::NEG_Z,
        "south" => IVec3::Z,
        "west" => IVec3::NEG_X,
        "east" => IVec3::X,
        _ => return None,
    })
}

fn axis_of(axis: Axis, properties: &PropMap) -> Option<IVec3> {
    let facing = || Some(direction(properties.get("facing")?)?.abs());
    Some(match axis {
        Axis::Y => IVec3::Y,
        Axis::Own => match properties.get("axis")? {
            "x" => IVec3::X,
            "y" => IVec3::Y,
            _ => IVec3::Z,
        },
        Axis::Facing => facing()?,
        Axis::Across => {
            let first = properties.get("axis_along_first") == Some("true");
            match (facing()?, first) {
                (IVec3::X, true) => IVec3::Y,
                (IVec3::X, false) | (IVec3::Y, false) => IVec3::Z,
                (_, true) => IVec3::X,
                (_, false) => IVec3::Y,
            }
        }
    })
}

/// `CachedBuffers.partialFacing`, and `partialFacingVertical` if `upright`.
fn pointing(to: IVec3, upright: bool) -> Mat4 {
    let yaw = match (to.x, to.z) {
        (1, _) => 90.0f32,
        (-1, _) => -90.0,
        (_, -1) => 180.0,
        _ => 0.0,
    };
    let pitch = -90.0 * to.y as f32 + if upright { 90.0 } else { 0.0 };
    Mat4::from_rotation_y(yaw.to_radians()) * Mat4::from_rotation_x(pitch.to_radians())
}

/// `KineticBlockEntityVisual.rotationOffset`, in degrees.
fn offset(axis: IVec3, pos: BlockPos, large: bool) -> f32 {
    let along = IVec3::ONE - axis;
    let sum = (along.x * (pos.x & 1)) + (along.y * (pos.y & 1)) + (along.z * (pos.z & 1));
    match sum % 2 == 0 {
        true => 22.5,
        false if large => 11.25,
        false => 0.0,
    }
}

/// How far `speed` turns a shaft by `time`, in degrees. A speed is in turns a
/// minute.
fn turned(speed: f32, time: f64) -> f32 {
    (time * f64::from(speed) * 0.3 % 360.0) as f32
}

/// A machine's data.
struct Driven<'a> {
    nbt: &'a NbtCompound,
    pos: BlockPos,
    speed: f32,
    /// Which side it is driven from.
    source: Option<IVec3>,
    powered: bool,
    time: f64,
    /// The ticks since its data came.
    since: f32,
}

impl<'a> Driven<'a> {
    fn new(
        block: &BlockStateData,
        pos: BlockPos,
        nbt: &'a NbtCompound,
        (time, since): (f64, f32),
    ) -> Self {
        let speed = nbt.float("Speed").filter(|speed| speed.is_finite());
        let source = nbt.compound("Source").and_then(|source| {
            let at = |key, from: i32| Some(f64::from(source.int(key)?) - f64::from(from));
            nearest(glam::dvec3(
                at("X", pos.x)?,
                at("Y", pos.y)?,
                at("Z", pos.z)?,
            ))
        });
        Self {
            nbt,
            pos,
            speed: speed.unwrap_or(0.0).clamp(-MOST_SPEED, MOST_SPEED),
            source,
            powered: block.properties().get("powered") == Some("true"),
            time,
            since,
        }
    }

    /// The angle in degrees of a part that points `to` and turns about `axis`.
    fn angle(&self, turn: Turn, axis: IVec3, to: IVec3) -> f32 {
        let far = self.source.is_some_and(|source| source != to);
        let speed = match turn {
            Turn::Not => return 0.0,
            Turn::Fan => {
                let fast = (self.speed.abs() * 5.0).clamp(80.0, 1280.0);
                let fast = if self.speed == 0.0 { 0.0 } else { fast };
                return turned(fast.copysign(self.speed), self.time);
            }
            Turn::Mixer => {
                let twice = if self.mixing() == 20.0 { 2.0 } else { 1.0 };
                return turned(self.speed * twice, self.time);
            }
            Turn::Clutch if far && self.powered => 0.0,
            Turn::Gearshift if far && self.powered => -self.speed,
            _ => self.speed,
        };
        turned(speed, self.time) + offset(axis, self.pos, turn == Turn::LargeCog)
    }

    /// `GearboxRenderer`: the way its side `to` turns.
    fn gearbox_speed(&self, to: IVec3) -> f32 {
        let same = match self.source {
            None => true,
            Some(source) if source.abs() == to.abs() => source == to,
            Some(source) => source.element_sum() != to.element_sum(),
        };
        if same { self.speed } else { -self.speed }
    }

    /// The ticks a machine has been at work, `a_tick` of them each tick.
    fn ticks(&self, key: &str, a_tick: f32) -> Option<f32> {
        let running = self.nbt.byte("Running").is_some_and(|on| on != 0);
        let sent = self.nbt.int(key).filter(|_| running)?;
        Some((sent.unsigned_abs().min(1000) as f32) + self.since * a_tick)
    }

    /// Where a mixer is in going down (20) and up again (40). The server says
    /// when it starts and ends, not how long it stays down.
    fn mixing(&self) -> f32 {
        let Some(now) = self.ticks("Ticks", 1.0) else {
            return 0.0;
        };
        match now - self.since {
            sent if sent <= 20.0 => now.min(20.0),
            _ => now.min(40.0),
        }
    }

    /// How far down a part is.
    fn lowered(&self, moves: Moves) -> f32 {
        match moves {
            // `MechanicalMixerBlockEntity.getRenderedHeadOffset`.
            Moves::Mixer => {
                let wave = (self.mixing() / 20.0 * std::f32::consts::PI).cos();
                (1.0 - wave) / 2.0 + 7.0 / 16.0
            }
            // `PressingBehaviour.getRenderedHeadOffset`.
            Moves::Press => {
                const CYCLE: f32 = 240.0;
                let fast = (self.speed.abs() / 512.0).clamp(0.0, 1.0);
                let a_tick = match self.speed == 0.0 {
                    true => 0.0,
                    false => (1.0 + 59.0 * fast).floor(),
                };
                let Some(ticks) = self.ticks("Ticks", a_tick) else {
                    return 0.0;
                };
                let down = match ticks < CYCLE * 2.0 / 3.0 {
                    true => (ticks / CYCLE * 2.0).powi(3),
                    false => (CYCLE - ticks) / CYCLE * 3.0,
                };
                let far = match self.nbt.int("Mode") {
                    Some(1) => 19.0 / 16.0,
                    Some(2) => 22.0 / 16.0,
                    _ => 1.0,
                };
                down.clamp(0.0, 1.0) * far
            }
        }
    }
}

/// `Direction.getNearest`.
fn nearest(to: glam::DVec3) -> Option<IVec3> {
    let all = [
        IVec3::NEG_Y,
        IVec3::Y,
        IVec3::NEG_Z,
        IVec3::Z,
        IVec3::NEG_X,
        IVec3::X,
    ];
    let mut best = (0.0, None);
    for side in all {
        let far = side.as_dvec3().dot(to);
        if far > best.0 {
            best = (far, Some(side));
        }
    }
    best.1
}

/// The models on a machine now, each with its place in the block.
fn posed(block: &BlockStateData, driven: &Driven) -> Vec<(&'static str, Mat4)> {
    let Some(machine) = MACHINES.get(block.id()) else {
        return Vec::new();
    };
    let properties = block.properties();
    let missing = |(key, value): &(String, String)| properties.get(key) != Some(value.as_str());
    if machine.only.as_ref().is_some_and(missing) {
        return Vec::new();
    }
    let Some(axis) = axis_of(machine.axis, properties) else {
        return Vec::new();
    };
    let facing = properties.get("facing").and_then(direction);
    let mut all = Vec::new();
    for part in &machine.parts {
        let down = part.moves.map_or(0.0, |moves| driven.lowered(moves));
        let mut add = |to: IVec3, upright: bool, about: IVec3, angle: f32| {
            let pose = Mat4::from_translation(Vec3::splat(0.5) - Vec3::Y * down)
                * Mat4::from_axis_angle(about.as_vec3(), angle.to_radians())
                * pointing(to, upright)
                * Mat4::from_translation(Vec3::splat(-0.5));
            all.push((part.model.as_str(), pose));
        };
        let angle = |to| driven.angle(part.turn, axis, to);
        let open = |name| properties.get(name) != Some("false");
        match (part.at, facing) {
            (At::Still, _) => add(IVec3::Y, true, axis, angle(axis)),
            (At::Along, _) => add(axis, true, axis, angle(axis)),
            (At::Upright, Some(to)) => add(to, true, axis, angle(to)),
            (At::Front, Some(to)) => add(to, false, axis, angle(to)),
            (At::Back, Some(to)) => add(-to, false, axis, angle(-to)),
            (At::Ends, _) => {
                add(axis, false, axis, angle(axis));
                add(-axis, false, axis, angle(-axis));
            }
            (At::OpenEnds, _) => {
                if open("top_shaft") {
                    add(axis, false, axis, angle(axis));
                }
                if open("bottom_shaft") {
                    add(-axis, false, axis, angle(-axis));
                }
            }
            (At::Sides, _) => {
                for about in [IVec3::X, IVec3::Y, IVec3::Z] {
                    for to in [about, -about].into_iter().filter(|_| about != axis) {
                        let angle = turned(driven.gearbox_speed(to), driven.time)
                            + offset(about, driven.pos, false);
                        add(to, false, about, angle);
                    }
                }
            }
            (_, None) => {}
        }
    }
    all
}

/// Draws the turning parts of the machine `block`, whose corner is at
/// `origin`. `now` is the game's time and the ticks since `nbt` came.
pub fn push(
    quads: &mut Vec<CustomQuad>,
    assets: &BlockRenderAssets,
    atlas: &AtlasUVMap,
    (block, pos, nbt): (&BlockStateData, BlockPos, &NbtCompound),
    now: (f64, f32),
    (origin, light): (Vec3, LightLevels),
) {
    let light = light.lane();
    for (model, pose) in posed(block, &Driven::new(block, pos, nbt, now)) {
        let Some(model) = assets.get_loose_model(model) else {
            continue;
        };
        quads.extend(model.quads.iter().map(|quad| {
            let corners = quad.positions.map(|at| pose.transform_point3(at.into()));
            let shade = shade(quad, &corners);
            let region = atlas.region(quad.texture);
            CustomQuad {
                texture: CustomTexture::BlockAtlas,
                render: CustomRender::Cutout,
                corners: [0, 1, 2, 3].map(|i| CustomVertex {
                    position: (origin + corners[i]).into(),
                    uv: [
                        region.u_min + (region.u_max - region.u_min) * quad.uvs[i][0],
                        region.v_min + (region.v_max - region.v_min) * quad.uvs[i][1],
                    ],
                    color: [shade, shade, shade, 255],
                    // The shade is in the colour.
                    normal: pack_normal(Vec3::Y),
                    light,
                }),
            }
        }));
    }
}

/// Forge's `LightUtil.diffuseLight`, which a turned model is shaded by.
fn shade(quad: &BakedQuad, corners: &[Vec3; 4]) -> u8 {
    if quad.shade_face.is_none() {
        return 255;
    }
    let normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
    let n = normal.normalize_or(Vec3::Y);
    let light = n.x * n.x * 0.6 + n.y * n.y * ((3.0 + n.y) / 4.0) + n.z * n.z * 0.8;
    (light.min(1.0) * 255.0) as u8
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn driven(nbt: &NbtCompound, source: Option<IVec3>) -> Driven<'_> {
        Driven {
            nbt,
            pos: BlockPos::new(1, 0, 0),
            speed: 64.0,
            source,
            powered: true,
            time: 10.0,
            since: 0.0,
        }
    }

    #[test]
    fn every_machine_is_read() {
        assert!(is_machine("create:shaft") && is_machine("create:mechanical_press"));
        assert!(!is_machine("minecraft:stone"));
        assert!(models().any(|model| model == "create:block/shaft_half"));
    }

    #[test]
    fn models_point_where_they_should() {
        for to in [IVec3::X, IVec3::Y, IVec3::Z] {
            for to in [to, -to] {
                let at = |from, upright| pointing(to, upright).transform_vector3(from);
                assert!((at(Vec3::Z, false) - to.as_vec3()).length() < 1e-5);
                assert!((at(Vec3::Y, true) - to.as_vec3()).length() < 1e-5);
            }
        }
    }

    #[test]
    fn neighbouring_cogs_mesh() {
        let at = |x, large| offset(IVec3::Y, BlockPos::new(x, 5, 0), large);
        assert_eq!(
            [at(0, false), at(1, false), at(-1, false)],
            [22.5, 0.0, 0.0]
        );
        assert_eq!([at(0, true), at(1, true)], [22.5, 11.25]);
    }

    #[test]
    fn a_signal_stops_the_far_side_of_a_clutch() {
        let nbt = NbtCompound::new();
        let machine = driven(&nbt, Some(IVec3::X));
        let angle =
            |turn, to| machine.angle(turn, IVec3::X, to) - offset(IVec3::X, machine.pos, false);
        assert_eq!(angle(Turn::Clutch, IVec3::X), 192.0);
        assert_eq!(angle(Turn::Clutch, IVec3::NEG_X), 0.0);
        assert_eq!(angle(Turn::Gearshift, IVec3::NEG_X), -192.0);
        assert_eq!(machine.gearbox_speed(IVec3::NEG_X), -64.0);
        assert_eq!(machine.gearbox_speed(IVec3::Z), -64.0);
        assert_eq!(machine.gearbox_speed(IVec3::NEG_Z), 64.0);
    }

    #[test]
    fn a_press_goes_down_and_up() {
        let at = |ticks| {
            let nbt = NbtCompound::from_values(vec![
                ("Running".into(), NbtTag::Byte(1)),
                ("Ticks".into(), NbtTag::Int(ticks)),
                ("Mode".into(), NbtTag::Int(1)),
            ]);
            driven(&nbt, None).lowered(Moves::Press)
        };
        assert_eq!(at(0), 0.0);
        assert_eq!(at(130), 19.0 / 16.0);
        assert_eq!((at(240), at(900)), (0.0, 0.0));
        assert_eq!(driven(&NbtCompound::new(), None).lowered(Moves::Press), 0.0);
    }

    #[test]
    fn broken_data_does_no_harm() {
        let nbt = NbtCompound::from_values(vec![
            ("Running".into(), NbtTag::Byte(1)),
            ("Ticks".into(), NbtTag::Int(i32::MIN)),
        ]);
        let machine = driven(&nbt, None);
        assert!(machine.lowered(Moves::Mixer).is_finite());
        assert!(machine.lowered(Moves::Press).is_finite());
        assert_eq!(nearest(glam::DVec3::ZERO), None);
    }
}
