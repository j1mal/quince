//! The chains of `entity::tether`, box by box.

use glam::{DVec3, Mat4, Vec3};

use super::fishing::{self, Lens};
use super::leash::View;
use super::mod_blocks::{ModelBox, box_faces};
use crate::entity::lerp_angle;
use crate::entity::non_living::NonLivingEntity;
use crate::entity::tether::{Held, Neck, Shape, Spec, Tether};
use crate::player::interaction::InteractionHand;
use crate::renderer::chunk::block_lighter::{LightLevels, LightSource as _};
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::util::{java_normalize, java_sign, y_rot};

/// The most pieces of one chain.
const LINKS: usize = 128;
/// Nothing is drawn for entities further off.
const FAR: f64 = 128.0;
/// How high a link's own root is.
const LINK_UP: f32 = 0.75;

/// Every chain near the camera.
pub fn push(quads: &mut Vec<CustomQuad>, view: &View, lens: &Lens, selected: u8) {
    for (_, e) in view.game.non_living_store.all() {
        let Some(tether) = &e.tether else {
            continue;
        };
        let at = *e.lerped_position(view.partial);
        if at.distance_squared(view.camera) >= FAR * FAR || e.is_invisible() {
            continue;
        }
        let spec = tether.spec;
        if let Some(neck) = &spec.neck {
            push_neck(quads, view, e, tether, neck, at);
        } else if let Some(from) = whip_start(view, lens, spec, tether.from(), selected) {
            push_whip(quads, view, tether, at, from - at);
        }
    }
}

/// The pieces of a chain over `way`, from and to where.
fn links(way: DVec3, step: f64, bend: f64, gap: f64) -> Vec<(DVec3, DVec3)> {
    let bent = |d: f64| {
        let size = d.abs();
        java_sign(d) * size.powf(0.1).clamp(size * bend.min(1.0), size)
    };
    let mut links = Vec::new();
    let mut at = DVec3::ZERO;
    while links.len() < LINKS {
        let left = at.distance(way);
        if left.is_nan() || left <= gap.max(1e-4) {
            break;
        }
        let next = at + java_normalize((way - at).map(bent)) * left.min(step);
        links.push((at, next));
        at = next;
    }
    links
}

/// From the one who holds it, or was hit last, to the segment.
fn push_whip(quads: &mut Vec<CustomQuad>, view: &View, tether: &Tether, at: DVec3, from: DVec3) {
    let link = &tether.spec.link;
    let reached = tether.reached(view.partial);
    let end = from * f64::from(1.0 - reached);
    if let Some(texture) = link.texture(0) {
        for (start, next) in links(end - from, link.step, link.bend, 0.0) {
            let start = at + from + start;
            let light = light_at(view, start);
            push_link(
                quads,
                view,
                tether.spec,
                texture,
                (start, at + from + next),
                0.0,
                light,
                false,
            );
        }
    }
    let Some(tip) = tether.spec.tip.as_ref().filter(|_| tether.has_tip()) else {
        return;
    };
    let Some(texture) = tip.texture() else {
        return;
    };
    let light = light_at(view, at + end);
    let root = Mat4::from_translation((at + end - view.anchor).as_vec3() + Vec3::Y * tip.up / 16.0)
        * Mat4::from_rotation_y(end.x.atan2(end.z) as f32)
        * Mat4::from_rotation_x(-end.y.atan2(end.x.hypot(end.z)) as f32);
    for part in &tip.parts {
        let [x, y, z] = part.turn;
        let open = (tip.opens * (1.0 - reached)).to_radians();
        let pose = root
            * Mat4::from_translation(Vec3::from(part.at) / 16.0)
            * Mat4::from_rotation_z(z)
            * Mat4::from_rotation_y(y)
            * Mat4::from_rotation_x(x + open);
        push_box(quads, &part.shape, tip.sheet, texture, pose, light, false);
    }
}

/// From the body up to the head, which is `e`.
fn push_neck(
    quads: &mut Vec<CustomQuad>,
    view: &View,
    e: &NonLivingEntity,
    tether: &Tether,
    neck: &Neck,
    at: DVec3,
) {
    let link = &tether.spec.link;
    let Some(body) = view.game.non_living_store.get(tether.from()) else {
        return;
    };
    let (Some(recording), Some(texture)) = (body.recording, link.texture(e.look)) else {
        return;
    };
    let bounce = f64::from(body.walk.bounce(view.partial));
    let height = f64::from(recording.size(body.look).1) - neck.below + bounce;
    let mut bottom = *body.lerped_position(view.partial) + neck_foot(view, body, height);
    let top = at + DVec3::new(0.0, bounce, 0.0);
    if (bottom - top).with_y(0.0).length() <= 0.06 {
        bottom = DVec3::new(top.x, bottom.y, top.z);
    }
    let yaw = e.lerped_y_rot(view.partial).to_radians();
    // The mod draws it half a block lower, and from the head's own feet.
    let origin = bottom - DVec3::new(0.0, bounce + 0.5, 0.0);
    for (start, next) in links(top - bottom, link.step, link.bend, neck.gap) {
        let light = light_at(view, bottom + start);
        push_link(
            quads,
            view,
            tether.spec,
            texture,
            (origin + start, origin + next),
            yaw,
            light,
            e.hurt_time > 0,
        );
    }
}

/// Where the neck leaves a body `height` up, which takes it along as it falls
/// over dead.
fn neck_foot(view: &View, body: &NonLivingEntity, height: f64) -> DVec3 {
    let dying = body.action.filter(|(action, _)| {
        let recording = body.recording;
        recording.is_some_and(|recording| recording.is_dying(Some((*action, 0.0))))
    });
    let Some((_, since)) = dying else {
        return DVec3::new(0.0, height, 0.0);
    };
    let ticks = body.tick_count.wrapping_sub(since) as f32 + view.partial;
    let fallen = f64::from((ticks / 20.0 * 1.6).max(0.0).sqrt().min(1.0));
    let (sin, cos) = (fallen * std::f64::consts::FRAC_PI_2).sin_cos();
    let (x, y) = (fallen * 0.1, height + fallen * 0.4);
    let lying = DVec3::new(x * cos + y * sin, y * cos - x * sin, 0.0);
    y_rot(lying, -body.lerped_y_rot(view.partial).to_radians())
}

#[allow(clippy::too_many_arguments)]
fn push_link(
    quads: &mut Vec<CustomQuad>,
    view: &View,
    spec: &Spec,
    texture: u16,
    (start, next): (DVec3, DVec3),
    yaw: f32,
    light: LightLevels,
    hurt: bool,
) {
    let link = &spec.link;
    // The link leans back along its way, and its own up is ahead.
    let way = start - next;
    let pitch = -way.y.atan2(way.x.hypot(way.z)) as f32 - std::f32::consts::FRAC_PI_2;
    let scale = Vec3::new(link.thickness, way.length() as f32, link.thickness);
    let pose = Mat4::from_translation((start - view.anchor).as_vec3() + Vec3::Y * LINK_UP)
        * Mat4::from_rotation_y(way.x.atan2(way.z) as f32)
        * Mat4::from_rotation_x(pitch)
        * Mat4::from_rotation_y(-yaw)
        * Mat4::from_scale(scale);
    push_box(quads, &link.shape, link.sheet, texture, pose, light, hurt);
}

fn push_box(
    quads: &mut Vec<CustomQuad>,
    shape: &Shape,
    sheet: f32,
    texture: u16,
    pose: Mat4,
    light: LightLevels,
    hurt: bool,
) {
    let shape = ModelBox {
        from: shape.from.into(),
        size: shape.size.into(),
        at: shape.uv.into(),
        mirror: shape.mirror,
    };
    let pose = pose * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
    for (corners, uvs, normal) in box_faces(&shape, sheet, pose) {
        let mut normal = pack_normal(normal);
        if hurt {
            normal[3] = -127;
        }
        quads.push(CustomQuad {
            texture: CustomTexture::Recorded(texture),
            render: CustomRender::CutoutNoCull,
            corners: std::array::from_fn(|i| CustomVertex {
                position: corners[i].into(),
                uv: uvs[i],
                color: [255; 4],
                normal,
                light: light.lane(),
            }),
        });
    }
}

/// The brighter of the block there and the one above.
fn light_at(view: &View, at: DVec3) -> LightLevels {
    let at = at.floor().as_ivec3();
    let [here, above] = [0, 1].map(|up| view.world_light.levels([at.x, at.y + up, at.z]));
    LightLevels::new(here.sky().max(above.sky()), here.block().max(above.block()))
}

/// Where the chain from the entity `from` starts, if the client has it.
fn whip_start(view: &View, lens: &Lens, spec: &Spec, from: i32, selected: u8) -> Option<DVec3> {
    let game = view.game;
    let held = spec.held.as_ref();
    // The mod asks who made the segment; whoever holds the whip stands in for
    // them.
    let side = |main_right: bool| {
        let held = held?;
        let is_whip = |stack: &pomme_item::ItemStackData| stack.kind.to_str() == held.item;
        let hands = fishing::hands(game, from, selected).map(|stack| stack.is_some_and(is_whip));
        let side = if main_right == hands[0] { 1.0 } else { -1.0 };
        hands.contains(&true).then_some((held, side))
    };
    if from == game.player.entity_id {
        let player = &game.player;
        let feet = *player
            .prev_position
            .lerp(player.position, f64::from(view.partial));
        let Some((held, side)) = side(view.main_hand_right) else {
            return Some(feet);
        };
        let eye = f64::from(player.target_eye_height());
        if view.first_person {
            let anim = [InteractionHand::MainHand, InteractionHand::OffHand]
                .map(|hand| game.interaction.swing_progress(hand, view.partial));
            let swing = fishing::swing(anim[0].max(anim[1]));
            let hand = lens.hand((side * 0.6, -1.0), swing, (0.25, -0.35));
            return Some(feet + hand + DVec3::new(0.0, eye * held.higher, 0.0));
        }
        let body = lerp_angle(player.prev_body_y_rot, player.body_y_rot, view.partial);
        return Some(feet + hand(held, body, player.crouching, side, eye));
    }
    if let Some(mob) = game.entity_store.living.get(&from) {
        let eye = *mob.eye_position(view.partial);
        let feet = *mob
            .prev_position
            .lerp(mob.position, f64::from(view.partial));
        let Some((held, side)) = side(!mob.left_handed) else {
            return Some(feet);
        };
        let body = lerp_angle(mob.prev_body_y_rot_deg, mob.body_y_rot_deg, view.partial);
        return Some(feet + hand(held, body, mob.is_crouching, side, eye.y - feet.y));
    }
    let other = game.non_living_store.get(from)?;
    Some(*other.lerped_position(view.partial))
}

/// From behind or of another player: beside the body, from the feet.
fn hand(held: &Held, body_y_rot_deg: f32, crouching: bool, side: f64, eye: f64) -> DVec3 {
    let (sin, cos) = f64::from(body_y_rot_deg.to_radians()).sin_cos();
    let side = side * 0.35;
    let crouch = if crouching { -0.1875 } else { 0.0 };
    DVec3::new(
        -cos * side - sin * 0.2,
        eye - 1.0 + crouch - eye * held.lower,
        -sin * side + cos * 0.2,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_ends_where_it_should() {
        let way = DVec3::new(3.0, 1.0, -4.0);
        let pieces = links(way, 0.5, 0.05, 0.0);
        assert!(pieces.len() >= 11 && pieces.len() < 20, "{}", pieces.len());
        let end = pieces.last().unwrap().1;
        assert!(end.distance(way) < 1e-3, "{end}");
        assert!(pieces.iter().all(|(a, b)| a.distance(*b) <= 0.5001));
        // A neck stops short of its end.
        let neck = links(DVec3::new(0.0, 1.1, 0.0), 1.0, 0.01, 0.2);
        assert_eq!(neck.len(), 1);
    }

    #[test]
    fn a_bad_place_makes_no_endless_chain() {
        assert!(links(DVec3::NAN, 0.5, 0.05, 0.0).is_empty());
        assert!(links(DVec3::splat(1e30), 0.5, 0.05, 0.0).len() <= LINKS);
    }
}
