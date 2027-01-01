//! What a mob or player shows and sounds like when the server says that
//! something happened to it: hearts, smoke, a puff on dying, a totem, a tool
//! that breaks. From 1.20.1's `handleEntityEvent`s.

use glam::{DVec3, dvec3};
use pomme_item::ItemStack;
use pomme_item::components::EquipmentSlot;
use pomme_registry::builtin::EntityKind;

use crate::app::phases::in_game::GameState;
use crate::audio::{AudioEngine, CATEGORY_HOSTILE, CATEGORY_NEUTRAL, CATEGORY_PLAYERS, SoundRef};
use crate::particle::{ServerParticleKind, item_particle_texture, next_gaussian};

/// `TrackingEmitter.lifeTime` of a totem's.
const TOTEM_TICKS: u8 = 30;

/// Whose totem still glitters, and for how many ticks.
pub type Totems = Vec<(i32, u8)>;

/// Where one is and how large.
#[derive(Clone, Copy, Debug)]
struct Body {
    /// The middle of its feet.
    at: DVec3,
    width: f64,
    height: f64,
}

impl Body {
    fn of(game: &GameState, id: i32) -> Option<Self> {
        let bounds = if id == game.player.entity_id {
            game.player.bounding_box()
        } else if let Some(e) = game.entity_store.living.get(&id) {
            crate::entity::living_entity_dimensions(e).make_bounding_box(e.position.into())
        } else {
            let e = game.non_living_store.get(id)?;
            e.recording?;
            e.dimensions_box(*e.position)
        };
        let size = bounds.max - bounds.min;
        Some(Self {
            at: dvec3(
                (bounds.min.x + bounds.max.x) / 2.0,
                bounds.min.y,
                (bounds.min.z + bounds.max.z) / 2.0,
            ),
            width: size.x,
            height: size.y,
        })
    }

    /// `getRandomX(1)`, `getRandomY` and `getRandomZ(1)`.
    fn about(&self) -> DVec3 {
        let way = || fastrand::f64() * 2.0 - 1.0;
        let up = fastrand::f64() * self.height;
        self.at + dvec3(way() * self.width, up, way() * self.width)
    }
}

/// Particles around the body: which, how many, and how far above it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cloud(&'static str, usize, f64);

/// What an event gives off around one of `kind`; `None` is a mod's.
fn cloud(kind: Option<EntityKind>, event: i8) -> Option<Cloud> {
    use EntityKind as Kind;
    let tames = matches!(
        kind?,
        Kind::Wolf
            | Kind::Cat
            | Kind::Parrot
            | Kind::Horse
            | Kind::Donkey
            | Kind::Mule
            | Kind::SkeletonHorse
            | Kind::ZombieHorse
            | Kind::Llama
            | Kind::TraderLlama
            | Kind::Camel
    );
    Some(match (kind?, event) {
        (_, 7) if tames => Cloud("heart", 7, 0.5),
        (_, 6) if tames => Cloud("smoke", 7, 0.5),
        (Kind::Ocelot, 41) => Cloud("heart", 7, 0.5),
        (Kind::Ocelot, 40) => Cloud("smoke", 7, 0.5),
        (Kind::Allay, 18) => Cloud("heart", 3, 0.5),
        (Kind::Villager, 12) => Cloud("heart", 5, 1.0),
        (Kind::Villager, 13) => Cloud("angry_villager", 5, 1.0),
        (Kind::Villager, 14) => Cloud("happy_villager", 5, 1.0),
        (Kind::Villager, 42) => Cloud("splash", 5, 1.0),
        (Kind::Dolphin, 38) => Cloud("happy_villager", 7, 0.2),
        _ => return None,
    })
}

/// Shows and plays what `event` means for the one numbered `id`.
pub fn heard(
    (audio, selected): (&AudioEngine, u8),
    game: &mut GameState,
    id: i32,
    event: i8,
    camera: DVec3,
) {
    let Some(body) = Body::of(game, id) else {
        return;
    };
    let own = id == game.player.entity_id;
    let living = game.entity_store.living.get(&id);
    let kind = living.map(|e| e.entity_type);
    let loud = !game.silent_entities.contains(&id);
    let play = |event: &str, category: u8, volume: f32, pitch: f32| {
        if loud {
            let (sound, seed) = (SoundRef::event(event), fastrand::u64(..));
            audio.play_world_sound(&sound, category, body.at.into(), volume, pitch, seed);
        }
    };
    let cheep = || 0.8 + fastrand::f32() * 0.4;
    let store = &mut game.particle_store;
    let mut give = |kind: Option<ServerParticleKind>, at: DVec3, vel: DVec3| {
        if let Some(kind) = kind {
            store.add_server_particle(kind, false, at, vel, camera);
        }
    };
    let drift = || dvec3(next_gaussian(), next_gaussian(), next_gaussian()) * 0.02;
    match event {
        // `makePoofParticles`, when it is gone for good.
        60 => {
            for _ in 0..20 {
                give(Some(ServerParticleKind::Poof), body.about(), drift());
            }
        }
        // `Mob.spawnAnim`.
        20 => {
            for _ in 0..20 {
                let vel = drift();
                let at = body.about() - vel * 10.0;
                give(Some(ServerParticleKind::Poof), at, vel);
            }
        }
        // `Animal`'s love; a mod's animals have it too.
        18 if kind != Some(EntityKind::Allay) && !own => {
            let heart = ServerParticleKind::named("minecraft:heart");
            for _ in 0..7 {
                give(heart, body.about() + DVec3::Y * 0.5, drift());
            }
        }
        15 if kind == Some(EntityKind::Witch) => {
            let witch = ServerParticleKind::named("minecraft:witch");
            for _ in 0..fastrand::i32(0..35) + 10 {
                let off = || next_gaussian() * f64::from(0.13_f32);
                let at = body.at + dvec3(off(), body.height + 0.5 + off(), off());
                give(witch, at, DVec3::ZERO);
            }
        }
        16 if kind == Some(EntityKind::ZombieVillager) => {
            let (volume, pitch) = (1.0 + fastrand::f32(), fastrand::f32() * 0.7 + 0.3);
            let sound = "entity.zombie_villager.cure";
            play(sound, CATEGORY_HOSTILE, volume, pitch);
        }
        // Only the one who holds the shield hears these.
        29 if own => play("item.shield.block", CATEGORY_PLAYERS, 1.0, cheep()),
        30 if own => play("item.shield.break", CATEGORY_PLAYERS, 0.8, cheep()),
        35 => {
            let category = match own || kind == Some(EntityKind::Player) {
                true => CATEGORY_PLAYERS,
                false => CATEGORY_NEUTRAL,
            };
            play("item.totem.use", category, 1.0, 1.0);
            let totems = &mut game.modded_level.totems;
            totems.retain(|(whose, _)| *whose != id);
            totems.push((id, TOTEM_TICKS));
        }
        46 => {
            let from = living.map_or(body.at, |e| e.prev_position.into());
            let portal = ServerParticleKind::named("minecraft:portal");
            for part in 0..128 {
                let way = || (fastrand::f64() - 0.5) * 2.0 * body.width;
                let off = dvec3(way(), fastrand::f64() * body.height, way());
                let vel = || (fastrand::f64() - 0.5) * 0.2;
                let at = from.lerp(body.at, f64::from(part) / 127.0) + off;
                give(portal, at, dvec3(vel(), vel(), vel()));
            }
        }
        47..=52 => {
            let slot = match event {
                47 => EquipmentSlot::Mainhand,
                48 => EquipmentSlot::Offhand,
                49 => EquipmentSlot::Head,
                50 => EquipmentSlot::Chest,
                51 => EquipmentSlot::Legs,
                _ => EquipmentSlot::Feet,
            };
            break_item((audio, selected), game, id, slot, camera);
        }
        _ => {
            if let Some(Cloud(name, count, lift)) = cloud(kind, event) {
                let kind = ServerParticleKind::named(&format!("minecraft:{name}"));
                for _ in 0..count {
                    give(kind, body.about() + DVec3::Y * lift, drift());
                }
            }
        }
    }
}

/// `LivingEntity.breakItem`.
fn break_item(
    (audio, selected): (&AudioEngine, u8),
    game: &mut GameState,
    id: i32,
    slot: EquipmentSlot,
    camera: DVec3,
) {
    let player = &game.player;
    let (item, eye, look, category) = if id == player.entity_id {
        let item = player.inventory.equipped(slot, selected);
        (item, player.eye_pos(), player.look_dir, CATEGORY_PLAYERS)
    } else if let Some(e) = game.entity_store.living.get(&id) {
        let item = e.equipment(slot).and_then(ItemStack::as_present);
        let category = match e.entity_type {
            EntityKind::Player => CATEGORY_PLAYERS,
            _ => CATEGORY_NEUTRAL,
        };
        (item, e.eye_position(1.0), e.look_dir, category)
    } else {
        return;
    };
    let Some(item) = item else {
        return;
    };
    let texture = item_particle_texture(item.kind);
    if !game.silent_entities.contains(&id) {
        audio.play_world_sound(
            &SoundRef::event("entity.item.break"),
            category,
            eye,
            0.8,
            0.8 + fastrand::f32() * 0.4,
            fastrand::u64(..),
        );
    }
    (game.particle_store).add_eating_particles(&texture, eye.into(), look, camera);
}

/// The glitter around those a totem has just saved.
pub fn tick(game: &mut GameState, camera: DVec3) {
    let mut totems = std::mem::take(&mut game.modded_level.totems);
    totems.retain_mut(|(id, left)| {
        let Some(body) = Body::of(game, *id) else {
            return false;
        };
        let glitter = ServerParticleKind::named("minecraft:totem_of_undying");
        for _ in 0..16 {
            let way = || fastrand::f64() * 2.0 - 1.0;
            let way = dvec3(way(), way(), way());
            if let Some(glitter) = glitter.filter(|_| way.length_squared() <= 1.0) {
                let (wide, high) = (way / 4.0 * body.width, (0.5 + way.y / 4.0) * body.height);
                let at = body.at + dvec3(wide.x, high, wide.z);
                let vel = way + DVec3::Y * 0.2;
                (game.particle_store).add_server_particle(glitter, false, at, vel, camera);
            }
        }
        *left -= 1;
        *left > 0
    });
    game.modded_level.totems = totems;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_mean_what_they_do_for_each_kind() {
        let heart = |count, lift| Some(Cloud("heart", count, lift));
        assert_eq!(cloud(Some(EntityKind::Wolf), 7), heart(7, 0.5));
        assert_eq!(cloud(Some(EntityKind::Villager), 12), heart(5, 1.0));
        assert_eq!(cloud(Some(EntityKind::Allay), 18), heart(3, 0.5));
        // These numbers are others' attacks.
        assert_eq!(cloud(Some(EntityKind::Zombie), 7), None);
        assert_eq!(cloud(None, 7), None);
    }

    #[test]
    fn particles_start_around_the_body() {
        let body = Body {
            at: dvec3(10.0, 64.0, -3.0),
            width: 0.5,
            height: 2.0,
        };
        for _ in 0..100 {
            let off = body.about() - body.at;
            assert!(off.x.abs() <= 0.5 && off.z.abs() <= 0.5);
            assert!((0.0..=2.0).contains(&off.y));
        }
    }
}
