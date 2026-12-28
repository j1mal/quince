//! What players in third person do that the game's own pose doesn't show, for
//! a pack with Not Enough Animations, and the maps they hold open.

use std::collections::HashSet;
use std::sync::LazyLock;

use glam::{DVec3, Mat4, Vec3};
use pomme_item::ItemStackData;
use pomme_registry::builtin::{EntityKind, ItemKind};
use serde::Deserialize;

use super::in_game::GameState;
use super::maps;
use crate::entity::wrap_degrees;
use crate::renderer::Renderer;
use crate::renderer::entity_model::{Climbing, Doing, PlayerArms};
use crate::renderer::pipelines::custom_geometry::CustomQuad;
use crate::renderer::pipelines::entity_renderer::{EntityRenderInfo, PackShadow};
use crate::world::maps::id_of;

/// `limb_poses` in `modded/compat/<mod>.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// The items a player holds up before its eyes.
    held_up: HashSet<String>,
}

static RULE: LazyLock<Option<Rule>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("limb_poses"));

/// Where a player is, as far as climbing goes.
struct Standing {
    position: DVec3,
    rises: bool,
    on_ground: bool,
    flies: bool,
}

/// `arms` with what the player `entity` does.
pub fn arms(game: &GameState, entity: i32, mut arms: PlayerArms) -> PlayerArms {
    if RULE.is_none() {
        return arms;
    }
    let standing = if entity == game.player.entity_id {
        let player = &game.player;
        Standing {
            position: *player.position,
            rises: player.position.y != player.prev_position.y,
            on_ground: player.on_ground,
            flies: player.flying,
        }
    } else {
        match game.entity_store.living.get(&entity) {
            Some(other) if other.entity_type == EntityKind::Player => Standing {
                position: *other.position,
                rises: other.position.y != other.prev_position.y,
                on_ground: other.on_ground,
                flies: false,
            },
            _ => return arms,
        }
    };
    let ladder = Ladder::at(game, &standing);
    arms.doing = Some(Doing {
        climbing: ladder.as_ref().map(|_| Climbing {
            y: standing.position.y as f32,
            free_arm: (!standing.rises).then_some(!arms.left_handed),
        }),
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
    fn at(game: &GameState, standing: &Standing) -> Option<Self> {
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

/// Completes what each player does with what it holds, and draws the maps
/// among that.
pub fn hold(
    game: &GameState,
    renderer: &mut Renderer,
    quads: &mut Vec<CustomQuad>,
    anchor: DVec3,
    entities: &mut [EntityRenderInfo],
) {
    let Some(rule) = RULE.as_ref() else { return };
    for info in entities {
        let left_handed = info.player_arms.left_handed;
        let Some(doing) = &mut info.player_arms.doing else {
            continue;
        };
        if info.is_sleeping || info.death_time > 0.0 {
            // Nor does it hold anything in bed.
            info.player_arms.doing = None;
            if info.is_sleeping {
                info.held_items = [None, None];
            }
            continue;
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
        let holds = |what: &dyn Fn(&ItemStackData) -> bool| {
            [0, 1].map(|arm| info.held_items[arm].as_ref().is_some_and(what))
        };
        let maps = holds(&|stack| stack.kind == ItemKind::FilledMap);
        let [main, off] = [left_handed, !left_handed].map(usize::from);
        // `ElytraAnimation` leaves none of the limbs to others.
        let glides = info.fall_flying.is_some();
        doing.held_up = holds(&|stack| rule.held_up.contains(&item_id(stack.kind)));
        doing.maps = if maps[main] && info.held_items[off].is_none() {
            [true; 2]
        } else {
            maps
        };
        if glides {
            info.player_arms.doing = None;
            info.player_arms.eating = None;
        }
        // The camera's own player is only there for its shadow; what it sees
        // of its maps is in `maps::in_hands`.
        let unseen = info.pack_shadow == PackShadow::FirstPersonPlayer;
        for arm in [main, off] {
            if unseen || !maps[arm] {
                continue;
            }
            let Some(id) = info.held_items[arm].as_ref().and_then(id_of) else {
                continue;
            };
            let Some(arms) = renderer.arm_frames(info, anchor) else {
                continue;
            };
            let alone = arm == main && info.held_items[off].is_none();
            let pose = arms[arm] * open_map(arm == main, alone, left_handed);
            maps::opened(quads, renderer, &game.maps, id, pose, info.light);
            info.held_items[arm] = None;
        }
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
