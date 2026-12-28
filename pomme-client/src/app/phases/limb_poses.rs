//! What players in third person do that the game's own pose doesn't show, for
//! a pack with Not Enough Animations, and the maps they hold open.

use std::collections::HashSet;
use std::sync::LazyLock;

use glam::{DVec3, Mat4, Vec3};
use pomme_item::components::EquipmentSlot;
use pomme_item::{ItemStack, ItemStackData};
use pomme_registry::builtin::{EntityKind, ItemKind};
use serde::Deserialize;

use super::in_game::GameState;
use super::limb_state::LimbStates;
use super::maps;
use crate::entity::components::LookDirection;
use crate::entity::{is_boat, is_equine, living_entity_dimensions, wrap_degrees};
use crate::physics::aabb::Aabb;
use crate::physics::movement::{mth_sin, view_vector};
use crate::player::interaction::is_charged_crossbow;
use crate::renderer::Renderer;
use crate::renderer::entity_model::{Climbing, Doing, Kept, PlayerArmPose, PlayerArms, Riding};
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, PackShadow};
use crate::world::maps::{Maps, id_of};

/// `#freeze_immune_wearables` on players.
const FREEZE_IMMUNE_WEARABLES: [ItemKind; 4] = [
    ItemKind::LeatherHelmet,
    ItemKind::LeatherChestplate,
    ItemKind::LeatherLeggings,
    ItemKind::LeatherBoots,
];
/// Beyond this, squared, not even a large thing's box is a block away.
const REACH_TO_PET: f64 = 64.0;
const PLAYER_WIDTH: f32 = 0.6;

/// `limb_poses` in `modded/compat/<mod>.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// The items a player holds up before its eyes.
    held_up: HashSet<String>,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("limb_poses"));

/// What a player's limbs go by, for the local one and the others alike.
struct Player {
    id: i32,
    position: DVec3,
    eye: DVec3,
    look: LookDirection,
    rises: bool,
    on_ground: bool,
    flies: bool,
    sneaks: bool,
    burns: bool,
    /// `canFreeze`.
    freezes: bool,
    /// `tickCount`.
    ticks: u64,
}

impl Player {
    fn find(game: &GameState, id: i32) -> Option<Self> {
        let warm = |stack: &ItemStack| match stack {
            ItemStack::Present(worn) => FREEZE_IMMUNE_WEARABLES.contains(&worn.kind),
            ItemStack::Empty => false,
        };
        if id == game.player.entity_id {
            let player = &game.player;
            let position = *player.position;
            return Some(Self {
                id,
                position,
                eye: position + DVec3::Y * f64::from(player.target_eye_height()),
                look: player.look_dir,
                rises: player.position.y != player.prev_position.y,
                on_ground: player.on_ground,
                flies: player.flying,
                sneaks: player.crouching,
                burns: player.on_fire && !player.effects.has("fire_resistance"),
                freezes: !player.inventory.armor_slots().iter().any(warm),
                ticks: game.tick_count,
            });
        }
        let other = game.entity_store.living.get(&id)?;
        let worn = [
            EquipmentSlot::Head,
            EquipmentSlot::Chest,
            EquipmentSlot::Legs,
            EquipmentSlot::Feet,
        ];
        (other.entity_type == EntityKind::Player).then(|| Self {
            id,
            position: *other.position,
            eye: *other.eye_position(1.0),
            look: other.look_dir,
            rises: other.position.y != other.prev_position.y,
            on_ground: other.on_ground,
            flies: false,
            sneaks: other.is_crouching,
            // Nobody is told of others' fire resistance.
            burns: other.is_on_fire,
            freezes: !worn
                .into_iter()
                .any(|slot| other.equipment(slot).is_some_and(warm)),
            ticks: u64::from(other.age_in_ticks),
        })
    }

    /// `BoatAnimation` and `HorseAnimation`.
    fn riding(&self, game: &GameState, partial_tick: f32) -> Option<Riding> {
        let mut all = game.vehicle_passengers.iter();
        let (vehicle, riders) = all.find(|(_, riders)| riders.contains(&self.id))?;
        let vehicle = game.entity_store.living.get(vehicle)?;
        let kind = vehicle.entity_type;
        let first = riders.first() == Some(&self.id);
        if is_boat(kind) {
            let rowed = |paddle| vehicle.boat_sim.rowing_time(paddle, partial_tick);
            return Some(if first {
                Riding::Rows([rowed(1), rowed(0)])
            } else {
                Riding::Sits
            });
        }
        let saddled = vehicle.equipment(EquipmentSlot::Saddle).is_some();
        if !saddled || !(is_equine(&kind) || kind == EntityKind::Camel) {
            return None;
        }
        Some(if first {
            Riding::Reins(vehicle.walk_anim_pos)
        } else {
            Riding::Sits
        })
    }

    /// `PetAnimation.isValid`: whether the first thing before its nose is a
    /// cat or a wolf at its own height.
    fn pets(&self, game: &GameState) -> bool {
        if !self.sneaks {
            return false;
        }
        let to = self.eye + view_vector(self.look.x_rot_deg(), self.look.y_rot_deg());
        let others = game.entity_store.living.iter();
        let nearest = others
            .filter(|&(&id, _)| id != self.id)
            .filter(|(_, other)| other.position.distance_squared(self.eye) < REACH_TO_PET)
            .filter_map(|(_, other)| {
                let size = living_entity_dimensions(other);
                let (across, height) = (f64::from(size.width), f64::from(size.height));
                let bounds = Aabb::from_center(*other.position, across / 2.0, height / 2.0);
                let hit = if bounds.contains(self.eye) {
                    self.eye
                } else {
                    bounds.clip(self.eye, to)?
                };
                Some((hit.distance_squared(self.eye), other))
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        nearest.is_some_and(|(_, pet)| {
            matches!(pet.entity_type, EntityKind::Cat | EntityKind::Wolf)
                && (pet.position.y - self.position.y).abs() < 0.6
        })
    }

    /// `FreezingAnimation.isValid`: whether it is in powder snow, or a
    /// cauldron of it.
    fn in_powder_snow(&self, game: &GameState) -> bool {
        let half = f64::from(PLAYER_WIDTH) / 2.0;
        let height = if self.sneaks { 1.5 } else { 1.8 };
        let bounds = Aabb::from_center(self.position, half, height / 2.0).deflate(1.0e-6);
        let (from, to) = (bounds.min.floor().as_ivec3(), bounds.max.floor().as_ivec3());
        let blocks = game.block_registry.block_state_table();
        (from.y..=to.y).any(|y| {
            (from.x..=to.x).any(|x| {
                (from.z..=to.z).any(|z| {
                    let state = game.chunk_store.get_block_state(x, y, z);
                    let id = blocks.block_state_data(state).id();
                    let id = id.strip_prefix("minecraft:").unwrap_or(id);
                    matches!(id, "powder_snow" | "powder_snow_cauldron")
                })
            })
        })
    }
}

/// `arms` with what the player `entity` does.
pub fn arms(game: &GameState, entity: i32, partial_tick: f32, mut arms: PlayerArms) -> PlayerArms {
    if RULE.is_none() {
        return arms;
    }
    let Some(player) = Player::find(game, entity) else {
        return arms;
    };
    let ladder = Ladder::at(game, &player);
    // The mod goes by the clock, over 20 seconds.
    let millis = (player.ticks * 50 % 20_000) as f32 + partial_tick * 50.0;
    arms.doing = Some(Doing {
        climbing: ladder.as_ref().map(|_| Climbing {
            y: player.position.y as f32,
            free_arm: (!player.rises).then_some(!arms.left_handed),
        }),
        petting: player
            .pets(game)
            .then(|| (!arms.left_handed, mth_sin(millis / 60.0) * 0.2)),
        riding: player.riding(game, partial_tick),
        burning: player.burns.then(|| mth_sin(player.ticks as f32) * 0.1),
        freezing: (player.freezes && player.in_powder_snow(game))
            .then(|| [fastrand::f32(), fastrand::f32()]),
        ..Default::default()
    });
    arms.faces = ladder.and_then(|ladder| ladder.yaw);
    arms
}

struct Ladder {
    /// Which way someone on it faces, in degrees.
    yaw: Option<f32>,
}

impl Ladder {
    /// The ladder, or trapdoor over one, that a player is on. Vines and the
    /// like aren't enough.
    fn at(game: &GameState, standing: &Player) -> Option<Self> {
        if standing.on_ground || standing.flies {
            return None;
        }
        let blocks = game.block_registry.block_state_table();
        let at = standing.position.floor().as_ivec3();
        let block = |y| blocks.block_state_data(game.chunk_store.get_block_state(at.x, y, at.z));
        let here = block(at.y);
        let id = here.id();
        let tags = game.block_registry.tags();
        let climbs = tags.contains("minecraft:climbable", id)
            || crate::physics::movement::trapdoor_usable_as_ladder(here, block(at.y - 1));
        if !climbs || !(id.ends_with("ladder") || id.ends_with("_trapdoor")) {
            return None;
        }
        let yaw = match here.properties().get("facing") {
            Some("north") => Some(0.0),
            Some("east") => Some(90.0),
            Some("south") => Some(180.0),
            Some("west") => Some(270.0),
            _ => None,
        };
        Some(Self { yaw })
    }
}

/// Completes what each player does with what it holds, moves its limbs there
/// from where they were, and draws the maps in its hands.
#[allow(clippy::too_many_arguments)]
pub fn hold(
    states: &mut LimbStates,
    maps: &Maps,
    (tick, partial_tick): (u64, f32),
    renderer: &mut Renderer,
    quads: &mut Vec<CustomQuad>,
    anchor: DVec3,
    entities: &mut [EntityRenderInfo],
) {
    let Some(rule) = RULE.as_ref() else { return };
    states.start_frame(tick);
    for info in entities {
        let left_handed = info.player_arms.left_handed;
        let Some(doing) = &mut info.player_arms.doing else {
            continue;
        };
        let [main, off] = [left_handed, !left_handed].map(usize::from);
        let hands = [main, off].map(|arm| info.held_items[arm].as_ref().map(|stack| stack.kind));
        // The one in the inventory looks elsewhere than the one in the world.
        let player = match info.player_uuid.unwrap_or_default() {
            uuid if info.gui_pose.is_some() => uuid::Uuid::from_u128(!uuid.as_u128()),
            uuid => uuid,
        };
        doing.swapping = states.swap(player, tick, hands, partial_tick);
        doing.gliding = info.fall_flying.map(|glide| glide.speed_value);
        if info.is_sleeping {
            doing.kept = Some(Kept::Asleep);
            // Nor does it hold anything in bed.
            info.held_items = [None, None];
        } else if info.death_time > 0.0 {
            doing.kept = Some(Kept::Dead);
        }
        if let Some(climbing) = &mut doing.climbing {
            climbing.free_arm = climbing.free_arm.filter(|_| info.is_crouching);
            info.is_crouching = false;
            if let Some(yaw) = info.player_arms.faces {
                info.body_y_rot_deg = yaw;
                let turned = wrap_degrees(info.head_y_rot_deg - yaw);
                info.head_y_rot_deg = yaw + turned.clamp(-90.0, 90.0);
            }
        }
        // `ElytraAnimation` leaves none of the limbs to others.
        if info.fall_flying.is_some() {
            info.is_crouching = false;
        }
        let holds = |what: &dyn Fn(&ItemStackData) -> bool| {
            [0, 1].map(|arm| info.held_items[arm].as_ref().is_some_and(what))
        };
        let open = holds(&|stack| stack.kind == ItemKind::FilledMap);
        doing.held_up = holds(&|stack| rule.held_up.contains(&item_id(stack.kind)));
        doing.maps = if open[main] && info.held_items[off].is_none() {
            [true; 2]
        } else {
            open
        };
        let alone = info.held_items[off].is_none();
        let crossbows = [main, off].map(|arm| {
            let held = info.held_items[arm].as_ref();
            held.is_some_and(is_charged_crossbow)
        });
        if let Some(hand) = out_of_the_way(info.player_arms.poses, crossbows, hands) {
            info.held_items[[main, off][hand]] = None;
        }
        if let Some(target) = renderer.limb_turns(info) {
            let shown = states.smooth(player, tick, hands, target, partial_tick);
            if let Some(doing) = &mut info.player_arms.doing {
                doing.shown = Some(shown);
            }
        }
        // The camera's own player is only there for its shadow; what it sees
        // of its maps is in `maps::in_hands`.
        let unseen = info.pack_shadow == PackShadow::FirstPersonPlayer;
        for arm in [main, off] {
            if unseen || !open[arm] {
                continue;
            }
            let Some(id) = info.held_items[arm].as_ref().and_then(id_of) else {
                continue;
            };
            let Some(arms) = renderer.arm_frames(info, anchor) else {
                continue;
            };
            let pose = arms[arm] * open_map(arm == main, arm == main && alone, left_handed);
            maps::opened(quads, renderer, maps, id, pose, info.light);
            info.held_items[arm] = None;
        }
    }
}

/// `OffhandHidingAnimation`: the hand, 0 for the main one, whose item isn't
/// drawn for the bow in the other.
fn out_of_the_way(
    poses: [PlayerArmPose; 2],
    charged: [bool; 2],
    hands: [Option<ItemKind>; 2],
) -> Option<usize> {
    let both = |pose| {
        matches!(
            pose,
            PlayerArmPose::BowAndArrow
                | PlayerArmPose::CrossbowCharge
                | PlayerArmPose::CrossbowHold
        )
    };
    if matches!(hands[0], Some(ItemKind::Shield | ItemKind::Trident)) {
        return None;
    }
    let bow = matches!(hands[0], Some(ItemKind::Bow | ItemKind::Crossbow));
    if both(poses[0]) || charged[0] {
        Some(1)
    } else if both(poses[1]) || charged[1] && !bow {
        Some(0)
    } else {
        None
    }
}

fn item_id(kind: ItemKind) -> String {
    format!(
        "minecraft:{}",
        crate::player::inventory::item_resource_name(kind)
    )
}

/// `MapAnimation.applyAnimation` and `MapRenderer.renderFirstPersonMap`: from
/// an arm to the texels of the map in its hand; `alone` in both of them.
fn open_map(main: bool, alone: bool, left_handed: bool) -> Mat4 {
    let turn = |[x, y, z]: [f32; 3]| {
        Mat4::from_rotation_x(x.to_radians())
            * Mat4::from_rotation_y(y.to_radians())
            * Mat4::from_rotation_z(z.to_radians())
    };
    let shift = |x, y, z| Mat4::from_translation(Vec3::new(x, y, z));
    let scale = |by| Mat4::from_scale(Vec3::splat(by));
    let left_arm = main == left_handed;
    let out = if left_arm { -1.0 } else { 1.0 } / 16.0;
    let hand = if main {
        turn([-90.0, 205.0, 10.0]) * shift(out, if alone { 0.24 } else { 0.09 }, -0.625)
    } else {
        turn([-90.0, 200.0, 0.0]) * shift(out, 0.125, -0.625)
    };
    let flat = |y, z| turn([0.0, y, 0.0]) * turn([0.0, 0.0, z]) * scale(0.38);
    let map = if !alone {
        flat(160.0, 180.0) * shift(-0.1, -1.2, 0.0) * scale(0.0098125)
    } else if left_handed {
        flat(154.5, 166.5) * shift(0.585, -1.225, 0.15) * scale(0.0138125)
    } else {
        flat(155.0, 213.5) * shift(-0.955, -1.8, 0.0) * scale(0.0138125)
    };
    hand * map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mods_rule_names_items_there_are() {
        let json = include_str!("../../../../modded/compat/notenoughanimations.json");
        let file: serde_json::Value = serde_json::from_str(json).unwrap();
        let rule: Rule = serde_json::from_value(file["limb_poses"].clone()).unwrap();
        for item in [ItemKind::Torch, ItemKind::Compass, ItemKind::Lantern] {
            assert!(rule.held_up.contains(&item_id(item)));
        }
    }

    #[test]
    fn a_map_in_both_hands_is_the_larger() {
        let width = |alone| {
            let pose = open_map(true, alone, false);
            let at = |x| pose.transform_point3(Vec3::new(x, 0.0, 0.0));
            (at(128.0) - at(0.0)).length()
        };
        assert!((width(true) - 128.0 * 0.0138125 * 0.38).abs() < 1e-4);
        assert!(width(false) < width(true));
    }
}
