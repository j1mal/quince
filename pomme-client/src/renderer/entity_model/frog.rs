//! Frog: `FrogModel` and its `setupAnim`, the same in 1.20.1.

use glam::Vec3;

use super::frog_anim::*;
use super::{
    BakedEntityModel, KfDeltas, PartAnim, apply_kf_anim, apply_kf_walk, bake_model, deformed,
    part_index, vbox, vpart,
};

/// Vanilla `FrogModel.createBodyLayer`, 48x48.
pub fn bake_frog_model() -> BakedEntityModel {
    let at = Vec3::new;
    let flat = |tex, z| vec![vbox(tex, (-4.0, 0.01, z), (8.0, 0.0, 8.0))];
    let arm = |tex| vec![vbox(tex, (-1.0, 0.0, -1.0), (2.0, 3.0, 3.0))];
    let eye = |tex| vec![vbox(tex, (-1.5, -1.0, -1.5), (3.0, 2.0, 3.0))];
    let leg = |tex, x| vec![vbox(tex, (x, 0.0, -2.0), (3.0, 3.0, 4.0))];
    let body = vec![
        vbox((3, 1), (-3.5, -2.0, -8.0), (7.0, 3.0, 9.0)),
        vbox((23, 22), (-3.5, -1.0, -8.0), (7.0, 0.0, 9.0)),
    ];
    let head = vec![
        vbox((23, 13), (-3.5, -1.0, -7.0), (7.0, 0.0, 9.0)),
        vbox((0, 13), (-3.5, -2.0, -7.0), (7.0, 3.0, 9.0)),
    ];
    let throat = vbox((26, 5), (-3.5, -0.1, -2.9), (7.0, 2.0, 3.0));
    let tongue = vbox((17, 13), (-2.0, 0.0, -7.1), (4.0, 0.0, 7.0));
    let parts = vec![
        vpart("root", None, at(0.0, 24.0, 0.0), vec![]),
        vpart("body", Some(0), at(0.0, -2.0, 4.0), body),
        vpart("head", Some(1), at(0.0, -2.0, -1.0), head),
        vpart("eyes", Some(2), at(-0.5, 0.0, 2.0), vec![]),
        vpart("right_eye", Some(3), at(-1.5, -3.0, -6.5), eye((0, 0))),
        vpart("left_eye", Some(3), at(2.5, -3.0, -6.5), eye((0, 5))),
        vpart(
            "croaking_body",
            Some(1),
            at(0.0, -1.0, -5.0),
            vec![deformed(throat, -0.1)],
        ),
        vpart("tongue", Some(1), at(0.0, -1.01, 1.0), vec![tongue]),
        vpart("left_arm", Some(1), at(4.0, -1.0, -6.5), arm((0, 32))),
        vpart(
            "left_hand",
            Some(8),
            at(0.0, 3.0, -1.0),
            flat((18, 40), -4.0),
        ),
        vpart("right_arm", Some(1), at(-4.0, -1.0, -6.5), arm((0, 38))),
        vpart(
            "right_hand",
            Some(10),
            at(0.0, 3.0, 0.0),
            flat((2, 40), -5.0),
        ),
        vpart("left_leg", Some(0), at(3.5, -3.0, 4.0), leg((14, 25), -1.0)),
        vpart(
            "left_foot",
            Some(12),
            at(2.0, 3.0, 0.0),
            flat((2, 32), -4.0),
        ),
        vpart(
            "right_leg",
            Some(0),
            at(-3.5, -3.0, 4.0),
            leg((0, 25), -2.0),
        ),
        vpart(
            "right_foot",
            Some(14),
            at(-2.0, 3.0, 0.0),
            flat((18, 32), -4.0),
        ),
    ];
    bake_model(parts, 48, 48)
}

/// `FrogRenderState`: the seconds since each `AnimationState` started.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrogAnims {
    pub is_swimming: bool,
    pub jump: Option<f32>,
    pub croak: Option<f32>,
    pub tongue: Option<f32>,
    pub swim_idle: Option<f32>,
}

/// Vanilla `FrogModel.setupAnim`; the frog's head never turns by itself.
pub fn compute_frog_anim(
    model: &BakedEntityModel,
    walk_pos: f32,
    walk_speed: f32,
    a: &FrogAnims,
) -> PartAnim {
    let mut d = KfDeltas::new(model);
    apply_kf_anim(&FROG_JUMP, model, a.jump, &mut d);
    apply_kf_anim(&FROG_CROAK, model, a.croak, &mut d);
    apply_kf_anim(&FROG_TONGUE, model, a.tongue, &mut d);
    let (table, stride) = if a.is_swimming {
        (&FROG_SWIM, 1.0)
    } else {
        (&FROG_WALK, 1.5)
    };
    apply_kf_walk(table, model, walk_pos, walk_speed, stride, 2.5, &mut d);
    apply_kf_anim(&FROG_IDLE_WATER, model, a.swim_idle, &mut d);
    if a.croak.is_none() {
        // `croakingBody.visible`.
        d.scale[part_index(&model.parts, "croaking_body")] = Vec3::NEG_ONE;
    }
    d.emit(model)
}

#[cfg(test)]
mod tests {
    use super::super::assert_kf_tables;
    use super::*;

    const TABLES: [&super::super::KfAnim; 6] = [
        &FROG_CROAK,
        &FROG_WALK,
        &FROG_JUMP,
        &FROG_TONGUE,
        &FROG_SWIM,
        &FROG_IDLE_WATER,
    ];

    #[test]
    fn tables_match_vanilla() {
        assert_kf_tables(&[
            (&FROG_CROAK, 3.0, false, 2, 22),
            (&FROG_WALK, 1.25, true, 9, 49),
            (&FROG_JUMP, 0.5, false, 10, 20),
            (&FROG_TONGUE, 0.5, false, 4, 15),
            (&FROG_SWIM, 1.04167, true, 9, 52),
            (&FROG_IDLE_WATER, 3.0, true, 9, 27),
        ]);
    }

    #[test]
    fn every_animated_part_is_there() {
        let model = bake_frog_model();
        for channel in TABLES.iter().flat_map(|table| table.channels) {
            assert!(model.parts.iter().any(|part| part.name == channel.part));
        }
    }

    #[test]
    fn the_throat_only_shows_while_it_croaks() {
        let model = bake_frog_model();
        let throat = part_index(&model.parts, "croaking_body");
        let size = |croak| {
            let anims = FrogAnims {
                croak,
                ..Default::default()
            };
            let anim = compute_frog_anim(&model, 0.0, 0.0, &anims);
            let scale = anim.scale.iter().find(|(part, _)| *part == throat);
            scale.map_or(Vec3::ONE, |(_, scale)| *scale)
        };
        assert_eq!(size(None), Vec3::ZERO);
        assert!((size(Some(0.6)).y - 2.1).abs() < 1e-4);
    }
}
