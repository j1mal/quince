//! `AdultCamelModel`, `BabyCamelModel`, `CamelSaddleModel` and
//! `CamelModel.setupAnim`.

use glam::Vec3;

use super::camel_anim::*;
use super::{
    BakedEntityModel, EntityPart, KfAnim, KfDeltas, ModelCube, PartAnim, apply_kf_anim,
    apply_kf_walk, bake_root_scaled, deformed, head_rotation, part_index, vbox, vpart,
};

/// What differs between the model of the native version and 1.20.1's.
#[derive(Clone, Copy, PartialEq)]
pub enum CamelShape {
    Native,
    /// `CamelModel.createBodyLayer` of 1.20.1.
    Old,
}

impl CamelShape {
    fn ear_x(self) -> f32 {
        if self == Self::Old { 3.0 } else { 2.5 }
    }

    /// How far the saddle stands off the body.
    fn padding(self) -> f32 {
        if self == Self::Old { 0.1 } else { 0.05 }
    }
}

fn camel_parts(shape: CamelShape) -> Vec<EntityPart> {
    let ear = shape.ear_x();
    let leg = |name: &str, tex, x, z| {
        let cube = vbox(tex, (-2.5, 2.0, -2.5), (5.0, 21.0, 5.0));
        vpart(name, None, Vec3::new(x, 1.0, z), vec![cube])
    };
    let head = vec![
        vbox((60, 24), (-3.5, -7.0, -15.0), (7.0, 8.0, 19.0)),
        vbox((21, 0), (-3.5, -21.0, -15.0), (7.0, 14.0, 7.0)),
        vbox((50, 0), (-2.5, -21.0, -21.0), (5.0, 5.0, 6.0)),
    ];
    vec![
        vpart(
            "body",
            None,
            Vec3::new(0.0, 4.0, 9.5),
            vec![vbox((0, 25), (-7.5, -12.0, -23.5), (15.0, 12.0, 27.0))],
        ),
        vpart("head", Some(0), Vec3::new(0.0, -3.0, -19.5), head),
        vpart(
            "hump",
            Some(0),
            Vec3::new(0.0, -12.0, -10.0),
            vec![vbox((74, 0), (-4.5, -5.0, -5.5), (9.0, 5.0, 11.0))],
        ),
        vpart(
            "tail",
            Some(0),
            Vec3::new(0.0, -9.0, 3.5),
            vec![vbox((122, 0), (-1.5, 0.0, 0.0), (3.0, 14.0, 0.0))],
        ),
        vpart(
            "left_ear",
            Some(1),
            Vec3::new(ear, -21.0, -9.5),
            vec![vbox((45, 0), (-0.5, 0.5, -1.0), (3.0, 1.0, 2.0))],
        ),
        vpart(
            "right_ear",
            Some(1),
            Vec3::new(-ear, -21.0, -9.5),
            vec![vbox((67, 0), (-2.5, 0.5, -1.0), (3.0, 1.0, 2.0))],
        ),
        leg("left_hind_leg", (58, 16), 4.9, 9.5),
        leg("right_hind_leg", (94, 16), -4.9, 9.5),
        leg("left_front_leg", (0, 0), 4.9, -10.5),
        leg("right_front_leg", (0, 26), -4.9, -10.5),
    ]
}

/// A camel of `shape`, `factor` times its size: 1.20.1 had its babies as
/// adults of 0.45. The walk turns the `root` that all else hangs on.
pub fn bake_camel_model(shape: CamelShape, factor: f32) -> BakedEntityModel {
    bake_root_scaled(camel_parts(shape), factor, 128, 128)
}

/// `CamelSaddleModel.createSaddleLayer`, on a body that has nothing in the
/// saddle's texture. The reins only show while it is `ridden`.
pub fn bake_camel_saddle_model(shape: CamelShape, ridden: bool) -> BakedEntityModel {
    let mut parts = camel_parts(shape);
    let body = part_index(&parts, "body");
    let head = part_index(&parts, "head");
    let padded = |cube: ModelCube| deformed(cube, shape.padding());
    let mirrored = |cube: ModelCube| ModelCube {
        mirror: true,
        ..cube
    };
    let ring = |x| vbox((74, 70), (x, -19.0, -18.0), (1.0, 2.0, 2.0));
    let rein = |x| vbox((98, 42), (x, -18.0, -17.0), (0.0, 7.0, 15.0));
    let saddle = vec![
        padded(vbox((74, 64), (-4.5, -17.0, -15.5), (9.0, 5.0, 11.0))),
        padded(vbox((92, 114), (-3.5, -20.0, -15.5), (7.0, 3.0, 11.0))),
        padded(vbox((0, 89), (-7.5, -12.0, -23.5), (15.0, 12.0, 27.0))),
    ];
    let bridle = vec![
        padded(vbox((60, 87), (-3.5, -7.0, -15.0), (7.0, 8.0, 19.0))),
        padded(vbox((21, 64), (-3.5, -21.0, -15.0), (7.0, 14.0, 7.0))),
        padded(vbox((50, 64), (-2.5, -21.0, -21.0), (5.0, 5.0, 6.0))),
        ring(2.5),
        mirrored(ring(-3.5)),
    ];
    let reins = vec![
        rein(3.51),
        vbox((84, 57), (-3.5, -18.0, -2.0), (7.0, 7.0, 0.0)),
        rein(-3.51),
    ];
    parts.push(vpart("saddle", Some(body), Vec3::ZERO, saddle));
    parts.push(vpart("bridle", Some(head), Vec3::ZERO, bridle));
    if ridden {
        parts.push(vpart("reins", Some(head), Vec3::ZERO, reins));
    }
    bake_root_scaled(parts, 1.0, 128, 128)
}

/// `BabyCamelModel.createBodyLayer`, 64x64.
pub fn bake_baby_camel_model() -> BakedEntityModel {
    let leg = |name: &str, tex, x, z| {
        let cube = vbox(tex, (-1.5, -0.5, -1.5), (3.0, 13.0, 3.0));
        vpart(name, None, Vec3::new(x, 11.5, z), vec![cube])
    };
    let head = vec![
        vbox((20, 0), (-2.5, -3.0, -7.5), (5.0, 5.0, 7.0)),
        vbox((0, 0), (-2.5, -12.0, -7.5), (5.0, 9.0, 5.0)),
        vbox((0, 14), (-2.5, -12.0, -10.5), (5.0, 4.0, 3.0)),
    ];
    let parts = vec![
        vpart(
            "body",
            None,
            Vec3::new(0.0, 7.0, 0.0),
            vec![vbox((0, 14), (-4.5, -4.0, -8.0), (9.0, 8.0, 16.0))],
        ),
        vpart("head", Some(0), Vec3::new(0.0, 1.0, -7.5), head),
        vpart(
            "tail",
            Some(0),
            Vec3::new(0.0, -1.5, 8.05),
            vec![vbox((50, 38), (-1.5, -0.5, 0.0), (3.0, 9.0, 0.0))],
        ),
        vpart(
            "right_ear",
            Some(1),
            Vec3::new(-2.5, -11.0, -4.0),
            vec![vbox((37, 0), (-3.0, -0.5, -1.0), (3.0, 1.0, 2.0))],
        ),
        vpart(
            "left_ear",
            Some(1),
            Vec3::new(2.5, -11.0, -4.0),
            vec![vbox((47, 0), (0.0, -0.5, -1.0), (3.0, 1.0, 2.0))],
        ),
        leg("right_front_leg", (36, 14), -3.0, -5.5),
        leg("left_front_leg", (48, 14), 3.0, -5.5),
        leg("left_hind_leg", (12, 38), 3.0, 5.5),
        leg("right_hind_leg", (0, 38), -3.0, 5.5),
    ];
    bake_root_scaled(parts, 1.0, 64, 64)
}

/// `CamelRenderState`: the ticks left until it can dash again, and the
/// seconds since each `AnimationState` started.
#[derive(Clone, Copy, Debug, Default)]
pub struct CamelAnims {
    pub jump_cooldown: f32,
    pub sit: Option<f32>,
    pub sit_pose: Option<f32>,
    pub sit_up: Option<f32>,
    pub idle: Option<f32>,
    pub dash: Option<f32>,
}

struct Tables {
    walk: &'static KfAnim,
    sit: &'static KfAnim,
    sit_pose: &'static KfAnim,
    standup: &'static KfAnim,
    idle: &'static KfAnim,
    dash: &'static KfAnim,
}

static ADULT: Tables = Tables {
    walk: &CAMEL_WALK,
    sit: &CAMEL_SIT,
    sit_pose: &CAMEL_SIT_POSE,
    standup: &CAMEL_STANDUP,
    idle: &CAMEL_IDLE,
    dash: &CAMEL_DASH,
};

static BABY: Tables = Tables {
    walk: &CAMEL_BABY_WALK,
    sit: &CAMEL_BABY_SIT,
    sit_pose: &CAMEL_BABY_SIT_POSE,
    standup: &CAMEL_BABY_STANDUP,
    idle: &CAMEL_BABY_IDLE,
    dash: &CAMEL_BABY_DASH,
};

/// `CamelModel.setupAnim`, for `BabyCamelModel` if `is_baby`.
pub fn compute_camel_anim(
    model: &BakedEntityModel,
    [head_x, head_y]: [f32; 2],
    walk_pos: f32,
    walk_speed: f32,
    is_baby: bool,
    a: &CamelAnims,
) -> PartAnim {
    let t = if is_baby { &BABY } else { &ADULT };
    let mut pitch = head_x.clamp(-25.0, 45.0);
    if a.jump_cooldown > 0.0 {
        pitch = (pitch + 45.0 * a.jump_cooldown / 55.0).clamp(-25.0, 70.0);
    }
    let mut d = KfDeltas::new(model);
    let head = part_index(&model.parts, "head");
    let look = head_rotation(pitch, head_y.clamp(-30.0, 30.0));
    d.set_rot(model, head, look);
    apply_kf_walk(t.walk, model, walk_pos, walk_speed, 2.0, 2.5, &mut d);
    for (table, clock) in [
        (t.sit, a.sit),
        (t.sit_pose, a.sit_pose),
        (t.standup, a.sit_up),
        (t.idle, a.idle),
        (t.dash, a.dash),
    ] {
        apply_kf_anim(table, model, clock, &mut d);
    }
    d.emit(model)
}

#[cfg(test)]
mod tests {
    use super::super::assert_kf_tables;
    use super::*;

    #[test]
    fn tables_match_vanilla() {
        assert_kf_tables(&[
            (&CAMEL_WALK, 1.5, true, 13, 51),
            (&CAMEL_SIT, 2.0, false, 12, 58),
            (&CAMEL_SIT_POSE, 1.0, false, 12, 24),
            (&CAMEL_STANDUP, 2.6, false, 12, 75),
            (&CAMEL_DASH, 0.5, true, 9, 36),
            (&CAMEL_IDLE, 4.0, false, 4, 17),
            (&CAMEL_BABY_WALK, 1.5, true, 15, 58),
            (&CAMEL_BABY_STANDUP, 2.6, true, 18, 187),
            (&CAMEL_BABY_DASH, 0.5, true, 15, 43),
            (&CAMEL_BABY_IDLE, 4.0, true, 5, 22),
            (&CAMEL_BABY_SIT, 2.0, true, 18, 135),
            (&CAMEL_BABY_SIT_POSE, 0.0, true, 20, 20),
        ]);
    }

    #[test]
    fn every_animated_part_is_there() {
        for (model, t) in [
            (bake_camel_model(CamelShape::Native, 1.0), &ADULT),
            (bake_baby_camel_model(), &BABY),
        ] {
            for anim in [t.walk, t.sit, t.sit_pose, t.standup, t.idle, t.dash] {
                for channel in anim.channels {
                    assert!(model.parts.iter().any(|part| part.name == channel.part));
                }
            }
        }
    }

    #[test]
    fn a_sitting_baby_stays_finite() {
        let anims = CamelAnims {
            sit_pose: Some(3.0),
            ..Default::default()
        };
        let model = bake_baby_camel_model();
        let anim = compute_camel_anim(&model, [0.0; 2], 0.0, 0.0, true, &anims);
        let poses = model.compute_part_transforms(&anim);
        assert!(poses.iter().all(|pose| pose.is_finite()));
    }

    #[test]
    fn the_reins_only_show_with_a_rider() {
        let quads = |ridden| {
            bake_camel_saddle_model(CamelShape::Native, ridden)
                .vertices
                .len()
        };
        assert!(quads(true) > quads(false));
    }
}
