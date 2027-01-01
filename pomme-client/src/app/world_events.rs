//! What a place shows and sounds like when the server says that something
//! happened there: a potion that broke, bone meal, a door a zombie hammers on,
//! an anvil that landed. From 1.20.1's `LevelRenderer.levelEvent`; the few
//! that Pomme knows itself are in `core.rs`.

use std::f64::consts::{PI, TAU};

use glam::{DVec3, dvec3};
use pomme_registry::builtin::ItemKind;

use crate::app::phases::in_game::GameState;
use crate::audio::{
    AudioEngine, CATEGORY_BLOCKS, CATEGORY_HOSTILE, CATEGORY_NEUTRAL, CATEGORY_PLAYERS, SoundRef,
};
use crate::particle::{ServerParticleKind, item_particle_texture, next_gaussian};
use crate::physics::block_shape::{LocalBox, outline_shape};
use crate::position::BlockPos;
use crate::world::block::BlockStateData;

/// How high the sound of an event is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pitch {
    Just(f32),
    /// From the first, up to the second more.
    Up(f32, f32),
    /// Around the first, mostly close to it, up to the second away.
    Around(f32, f32),
}

impl Pitch {
    fn pick(self) -> f32 {
        match self {
            Self::Just(pitch) => pitch,
            Self::Up(from, more) => from + fastrand::f32() * more,
            Self::Around(pitch, off) => pitch + (fastrand::f32() - fastrand::f32()) * off,
        }
    }
}

/// An event's sound: its name, category, volume and pitch.
type Sound = (&'static str, u8, f32, Pitch);

fn sound(event: u32, data: u32) -> Option<Sound> {
    use Pitch::{Around, Just, Up};
    const BLOCKS: u8 = CATEGORY_BLOCKS;
    const HOSTILE: u8 = CATEGORY_HOSTILE;
    const NEUTRAL: u8 = CATEGORY_NEUTRAL;
    Some(match event {
        1000 => ("block.dispenser.dispense", BLOCKS, 1.0, Just(1.0)),
        1001 => ("block.dispenser.fail", BLOCKS, 1.0, Just(1.2)),
        1002 => ("block.dispenser.launch", BLOCKS, 1.0, Just(1.2)),
        1003 => ("entity.ender_eye.launch", NEUTRAL, 1.0, Just(1.2)),
        1004 => ("entity.firework_rocket.shoot", NEUTRAL, 1.0, Just(1.2)),
        1015 => ("entity.ghast.warn", HOSTILE, 10.0, Around(1.0, 0.2)),
        1016 => ("entity.ghast.shoot", HOSTILE, 10.0, Around(1.0, 0.2)),
        1017 => ("entity.ender_dragon.shoot", HOSTILE, 10.0, Around(1.0, 0.2)),
        1018 => ("entity.blaze.shoot", HOSTILE, 2.0, Around(1.0, 0.2)),
        1019 => (
            "entity.zombie.attack_wooden_door",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1020 => (
            "entity.zombie.attack_iron_door",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1021 => (
            "entity.zombie.break_wooden_door",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1022 => ("entity.wither.break_block", HOSTILE, 2.0, Around(1.0, 0.2)),
        1024 => ("entity.wither.shoot", HOSTILE, 2.0, Around(1.0, 0.2)),
        1025 => ("entity.bat.takeoff", NEUTRAL, 0.05, Around(1.0, 0.2)),
        1026 => ("entity.zombie.infect", HOSTILE, 2.0, Around(1.0, 0.2)),
        1027 => (
            "entity.zombie_villager.converted",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1029 => ("block.anvil.destroy", BLOCKS, 1.0, Up(0.9, 0.1)),
        1030 => ("block.anvil.use", BLOCKS, 1.0, Up(0.9, 0.1)),
        1031 => ("block.anvil.land", BLOCKS, 0.3, Up(0.9, 0.1)),
        1033 => ("block.chorus_flower.grow", BLOCKS, 1.0, Just(1.0)),
        1034 => ("block.chorus_flower.death", BLOCKS, 1.0, Just(1.0)),
        1035 => ("block.brewing_stand.brew", BLOCKS, 1.0, Just(1.0)),
        1039 => ("entity.phantom.bite", HOSTILE, 0.3, Up(0.9, 0.1)),
        1040 => (
            "entity.zombie.converted_to_drowned",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1041 => (
            "entity.husk.converted_to_zombie",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1042 => ("block.grindstone.use", BLOCKS, 1.0, Up(0.9, 0.1)),
        1043 => ("item.book.page_turn", BLOCKS, 1.0, Up(0.9, 0.1)),
        1044 => ("block.smithing_table.use", BLOCKS, 1.0, Up(0.9, 0.1)),
        1045 => ("block.pointed_dripstone.land", BLOCKS, 2.0, Up(0.9, 0.1)),
        1046 => (
            "block.pointed_dripstone.drip_lava_into_cauldron",
            BLOCKS,
            2.0,
            Up(0.9, 0.1),
        ),
        1047 => (
            "block.pointed_dripstone.drip_water_into_cauldron",
            BLOCKS,
            2.0,
            Up(0.9, 0.1),
        ),
        1048 => (
            "entity.skeleton.converted_to_stray",
            HOSTILE,
            2.0,
            Around(1.0, 0.2),
        ),
        1500 if data > 0 => ("block.composter.fill_success", BLOCKS, 1.0, Just(1.0)),
        1500 => ("block.composter.fill", BLOCKS, 1.0, Just(1.0)),
        1501 => ("block.lava.extinguish", BLOCKS, 0.5, Around(2.6, 0.8)),
        1502 => (
            "block.redstone_torch.burnout",
            BLOCKS,
            0.5,
            Around(2.6, 0.8),
        ),
        1503 => ("block.end_portal_frame.fill", BLOCKS, 1.0, Just(1.0)),
        1505 => ("item.bone_meal.use", BLOCKS, 1.0, Just(1.0)),
        2002 | 2007 => ("entity.splash_potion.break", NEUTRAL, 1.0, Up(0.9, 0.1)),
        2006 if data == 1 => ("entity.dragon_fireball.explode", HOSTILE, 1.0, Up(0.9, 0.1)),
        3000 => ("block.end_gateway.spawn", BLOCKS, 10.0, Around(0.7, 0.14)),
        3001 => ("entity.ender_dragon.growl", HOSTILE, 64.0, Up(0.8, 0.3)),
        3003 => ("item.honeycomb.wax_on", BLOCKS, 1.0, Just(1.0)),
        3006 if data >> 6 == 0 => ("block.sculk.charge", BLOCKS, 1.0, Just(1.0)),
        3007 => ("block.sculk_shrieker.shriek", BLOCKS, 2.0, Up(0.6, 0.4)),
        _ => return None,
    })
}

/// The sound everybody hears, however far away it happened.
fn heard_by_all(event: u32) -> Option<(&'static str, f32)> {
    Some(match event {
        1023 => ("entity.wither.spawn", 1.0),
        1028 => ("entity.ender_dragon.death", 5.0),
        1038 => ("block.end_portal.spawn", 1.0),
        _ => return None,
    })
}

/// A potion's colour as the event has it.
fn potion_color(data: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| (data >> shift & 255) as f32 / 255.0)
}

/// `Direction.from3DDataValue`'s step; it wraps any number.
fn direction(data: u32) -> DVec3 {
    match data % 6 {
        0 => DVec3::NEG_Y,
        1 => DVec3::Y,
        2 => DVec3::NEG_Z,
        3 => DVec3::Z,
        4 => DVec3::NEG_X,
        _ => DVec3::X,
    }
}

/// The name of what covers all faces of the block, and how many on each: from
/// the first up to the second.
fn on_faces(event: u32, data: u32) -> Option<(&'static str, usize, usize)> {
    Some(match event {
        // Along a lightning rod it is another shape.
        3002 if data > 2 => ("minecraft:electric_spark", 3, 5),
        3003 => ("minecraft:wax_on", 3, 5),
        3004 => ("minecraft:wax_off", 3, 5),
        3005 => ("minecraft:scrape", 3, 5),
        3009 => ("minecraft:egg_crack", 3, 6),
        _ => return None,
    })
}

/// Between -1 and 1.
fn way() -> f64 {
    fastrand::f64() * 2.0 - 1.0
}

/// Shows and plays what `event` means at `pos`.
pub fn happened(
    audio: &AudioEngine,
    game: &mut GameState,
    (event, pos, data): (u32, BlockPos, u32),
    camera: DVec3,
) {
    // Later versions changed some of these.
    if pomme_modpack::active().is_none() {
        return;
    }
    let play = |(name, category, volume, pitch): Sound, at: DVec3| {
        let (sound, seed) = (SoundRef::event(name), fastrand::u64(..));
        audio.play_world_sound(&sound, category, at.into(), volume, pitch.pick(), seed);
    };
    if let Some((name, volume)) = heard_by_all(event) {
        // Two blocks from the ears, on the side where it happened.
        let off = dvec3(pos.x.into(), pos.y.into(), pos.z.into()) - camera;
        let at = camera + off.normalize_or_zero() * 2.0;
        play((name, CATEGORY_HOSTILE, volume, Pitch::Just(1.0)), at);
        return;
    }
    // Stepped through a portal: heard without a place.
    if event == 1032 {
        let pitch = fastrand::f32() * 0.4 + 0.8;
        audio.play_ui_sound("block.portal.travel", 0.25, pitch);
        return;
    }
    if let Some(sound) = sound(event, data) {
        play(sound, pos.center());
    }
    if event == 3008 {
        brushed(audio, game, pos, data);
        return;
    }
    show(game, (event, pos, data), camera);
}

/// Sand or gravel that was brushed away; its block says with what sound.
fn brushed(audio: &AudioEngine, game: &mut GameState, pos: BlockPos, data: u32) {
    let Some(state) = game.block_registry.block_state_table().try_state(data) else {
        return;
    };
    let name = match game.block_registry.block_state_data(state).id() {
        "suspicious_sand" => "item.brush.brushing.sand.complete",
        "suspicious_gravel" => "item.brush.brushing.gravel.complete",
        _ => "",
    };
    if !name.is_empty() {
        audio.play_world_sound(
            &SoundRef::event(name),
            CATEGORY_PLAYERS,
            pos.center().into(),
            1.0,
            1.0,
            fastrand::u64(..),
        );
    }
    game.particle_store.add_destroy_block_effect(
        pos,
        state,
        game.block_registry.render_view(),
        &game.chunk_store,
        &game.biome_climate,
    );
}

fn show(game: &mut GameState, (event, pos, data): (u32, BlockPos, u32), camera: DVec3) {
    let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
    let middle = corner + 0.5;
    let under = corner + dvec3(0.5, 0.0, 0.5);
    if matches!(event, 1505 | 2005) {
        grow(game, pos, data, camera);
        return;
    }
    let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
    let block = game.block_registry.block_state_data(state);
    let store = &mut game.particle_store;
    if let Some((name, least, most)) = on_faces(event, data) {
        let Some(kind) = ServerParticleKind::named(name) else {
            return;
        };
        for side in 0..6 {
            let out = direction(side);
            for _ in 0..fastrand::usize(least..=most) {
                let along = dvec3(way(), way(), way()) * 0.5;
                let at = middle + along * (1.0 - out.abs()) + out * 0.55;
                let vel = dvec3(way(), way(), way()) * (1.0 - out.abs());
                store.add_server_particle(kind, false, at, vel, camera);
            }
        }
        return;
    }
    let mut give = |kind: Option<ServerParticleKind>, at: DVec3, vel: DVec3| {
        if let Some(kind) = kind {
            store.add_server_particle(kind, false, at, vel, camera);
        }
    };
    match event {
        // A lightning rod's sparks, along it.
        3002 => {
            let along = [DVec3::X, DVec3::Y, DVec3::Z][data.min(2) as usize];
            let kind = ServerParticleKind::named("minecraft:electric_spark");
            for _ in 0..fastrand::usize(10..=19) {
                let off = along * 0.5 + (1.0 - along) * 0.125;
                let at = middle + dvec3(way(), way(), way()) * off;
                give(kind, at, along * way());
            }
        }
        1500 => {
            let up = composted_height(outline_shape(block));
            let kind = ServerParticleKind::named("minecraft:composter");
            for _ in 0..10 {
                let [x, y, z] = [(); 3].map(|()| f64::from(fastrand::f32()));
                let at = dvec3(
                    0.13125 + 0.7375 * x,
                    up + y * (1.0 - up),
                    0.13125 + 0.7375 * z,
                );
                let vel = dvec3(next_gaussian(), next_gaussian(), next_gaussian()) * 0.02;
                give(kind, corner + at, vel);
            }
        }
        1501 | 2009 => {
            let cloud = ServerParticleKind::named("minecraft:cloud");
            let kind = [Some(ServerParticleKind::LargeSmoke), cloud][usize::from(event == 2009)];
            for _ in 0..8 {
                let at = dvec3(fastrand::f64(), 1.2, fastrand::f64());
                give(kind, corner + at, DVec3::ZERO);
            }
        }
        1502 => {
            for _ in 0..5 {
                let [x, y, z] = [(); 3].map(|()| fastrand::f64() * 0.6 + 0.2);
                let at = corner + dvec3(x, y, z);
                give(Some(ServerParticleKind::Smoke), at, DVec3::ZERO);
            }
        }
        1503 => {
            for _ in 0..16 {
                let [x, z] = [(); 2].map(|()| (5.0 + fastrand::f64() * 6.0) / 16.0);
                let at = corner + dvec3(x, 0.8125, z);
                give(Some(ServerParticleKind::Smoke), at, DVec3::ZERO);
            }
        }
        // What a dispenser blows out.
        2000 => {
            let out = direction(data);
            for _ in 0..10 {
                let speed = fastrand::f64() * 0.2 + 0.01;
                let off = || fastrand::f64() - 0.5;
                // The side's numbers as the game mixes them.
                let spread = dvec3(off() * out.z, off() * out.y, off() * out.x) * 0.5;
                let at = middle + out * 0.61 + spread;
                let drift = dvec3(next_gaussian(), next_gaussian(), next_gaussian()) * 0.01;
                give(Some(ServerParticleKind::Smoke), at, out * speed + drift);
            }
        }
        // An eye of ender that broke.
        2003 => {
            crumbs(game, ItemKind::EnderEye, under, camera);
            let kind = ServerParticleKind::named("minecraft:portal");
            for step in 0..40 {
                let (sin, cos) = (f64::from(step) * PI / 20.0).sin_cos();
                let at = under + dvec3(cos * 5.0, -0.4, sin * 5.0);
                for speed in [-5.0, -7.0] {
                    let vel = dvec3(cos * speed, 0.0, sin * speed);
                    if let Some(kind) = kind {
                        (game.particle_store).add_server_particle(kind, false, at, vel, camera);
                    }
                }
            }
        }
        2002 | 2007 => {
            crumbs(game, ItemKind::SplashPotion, under, camera);
            let name = ["minecraft:effect", "minecraft:instant_effect"];
            let name = name[usize::from(event == 2007)];
            let color = potion_color(data);
            for _ in 0..100 {
                let power = fastrand::f64() * 4.0;
                let angle = fastrand::f64() * TAU;
                let (sin, cos) = angle.sin_cos();
                let at = under + dvec3(cos * power * 0.1, 0.3, sin * power * 0.1);
                let shade = 0.75 + fastrand::f32() * 0.25;
                let color = color.map(|part| part * shade);
                (game.particle_store).add_thrown_swirl(name, color, at, power, camera);
            }
        }
        // Where a dragon's fireball hit.
        2006 => {
            for _ in 0..200 {
                let power = fastrand::f32() * 4.0;
                let (sin, cos) = (fastrand::f64() * TAU).sin_cos();
                let vel = dvec3(
                    cos * f64::from(power),
                    0.01 + fastrand::f64() * 0.5,
                    sin * f64::from(power),
                );
                let at = corner + dvec3(vel.x * 0.1, 0.3, vel.z * 0.1);
                give(Some(ServerParticleKind::DragonBreath(power)), at, vel);
            }
        }
        2008 => give(Some(ServerParticleKind::Explosion), middle, DVec3::ZERO),
        3000 => give(
            Some(ServerParticleKind::ExplosionEmitter),
            middle,
            DVec3::ZERO,
        ),
        3006 if data >> 6 == 0 => {
            let full = solid(block);
            let (many, far) = if full { (40, 0.45) } else { (20, 0.25) };
            let kind = ServerParticleKind::named("minecraft:sculk_charge_pop");
            for _ in 0..many {
                let off = dvec3(way(), way(), way());
                give(kind, middle + off * far, off * 0.07);
            }
        }
        _ => {}
    }
}

/// `BlockState.isSolidRender`: a whole block that nothing is seen through.
fn solid(block: &BlockStateData) -> bool {
    block.light_props().can_occlude && block.outline_boxes().is_none()
}

/// How high the compost's top is, just above it.
fn composted_height(boxes: &[LocalBox]) -> f64 {
    let over_middle = |b: &&LocalBox| b[0] <= 0.5 && b[3] >= 0.5 && b[2] <= 0.5 && b[5] >= 0.5;
    let tops = boxes.iter().filter(over_middle).map(|b| b[4]);
    tops.fold(0.0, f64::max) + 0.03125
}

/// The crumbs of an item that broke at `at`.
fn crumbs(game: &mut GameState, item: ItemKind, at: DVec3, camera: DVec3) {
    let texture = item_particle_texture(item);
    for _ in 0..8 {
        let vel = dvec3(
            next_gaussian() * 0.15,
            fastrand::f64() * 0.2,
            next_gaussian() * 0.15,
        );
        (game.particle_store).add_item_crumb(&texture, at, vel, camera);
    }
}

/// Bone meal's green glitter (`BoneMealItem.addGrowthParticles`).
fn grow(game: &mut GameState, pos: BlockPos, data: u32, camera: DVec3) {
    let Some(kind) = ServerParticleKind::named("minecraft:happy_villager") else {
        return;
    };
    let state = game.chunk_store.get_block_state(pos.x, pos.y, pos.z);
    let block = game.block_registry.block_state_data(state);
    if block.is_air() {
        return;
    }
    let boxes = outline_shape(block);
    let full = solid(block);
    // The server says how many, so not too many.
    let many = if data == 0 { 15 } else { data.min(200) };
    let corner = dvec3(pos.x.into(), pos.y.into(), pos.z.into());
    let (many, spread, high, corner) = if block.id() == "water" {
        (many * 3, 3.0, 1.0, corner)
    } else if full {
        (many * 3, 3.0, 1.0, corner + DVec3::Y)
    } else {
        let high = boxes.iter().map(|b| b[4]).fold(0.0, f64::max);
        (many, 0.5, high, corner)
    };
    let store = &mut game.particle_store;
    store.add_server_particle(kind, false, corner + 0.5, DVec3::ZERO, camera);
    for _ in 0..many {
        let [x, z] = [(); 2].map(|()| 0.5 - spread + fastrand::f64() * spread * 2.0);
        let at = corner + dvec3(x, fastrand::f64() * high, z);
        let below = at.floor().as_ivec3();
        let below = (game.chunk_store).get_block_state(below.x, below.y - 1, below.z);
        // None in the air.
        if !game.block_registry.block_state_data(below).is_air() {
            let vel = dvec3(next_gaussian(), next_gaussian(), next_gaussian()) * 0.02;
            store.add_server_particle(kind, false, at, vel, camera);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_potions_colour_is_read() {
        assert_eq!(potion_color(0x00FF_0033), [1.0, 0.0, 0.2]);
    }

    #[test]
    fn sounds_go_by_what_happened() {
        let name = |event, data| sound(event, data).map(|sound| sound.0);
        assert_eq!(name(1500, 0), Some("block.composter.fill"));
        assert_eq!(name(1500, 1), Some("block.composter.fill_success"));
        assert_eq!(name(2006, 0), None);
        assert_eq!(name(3006, 64), None);
        // Those of `core.rs`.
        for event in [1009, 1010, 1011, 2001, 2004] {
            assert_eq!(name(event, 0), None);
        }
    }

    #[test]
    fn compost_is_as_high_as_its_middle() {
        let boxes = [
            [0.0, 0.0, 0.0, 1.0, 0.125, 1.0],
            [0.0, 0.0, 0.0, 0.125, 1.0, 1.0],
        ];
        assert_eq!(composted_height(&boxes), 0.15625);
        assert_eq!(composted_height(&[]), 0.03125);
    }
}
