//! What horses and their like wear: `EquineSaddleModel`, and `HorseModel` as
//! its armour.

use std::f32::consts::FRAC_PI_6;

use glam::Vec3;

use super::{
    BakedEntityModel, ModelCube, bake_root_scaled, deformed, equine_parts, part_index, rotated,
    vbox, vpart,
};

/// `EquineSaddleModel.createSaddleLayer`, 64x64, for a mount scaled by
/// `factor`. The reins only show while it is `ridden`. Donkeys' own ears and
/// chests are left out: the texture has nothing there.
pub fn bake_equine_saddle_model(factor: f32, ridden: bool) -> BakedEntityModel {
    let mut parts = equine_parts();
    let body = part_index(&parts, "body");
    let head = part_index(&parts, "head_parts");
    let on_head = |name: &str, cube: ModelCube| vpart(name, Some(head), Vec3::ZERO, vec![cube]);
    let line = |name: &str, x: f32| {
        let mut line = on_head(name, vbox((32, 2), (x, -6.0, -8.0), (0.0, 3.0, 16.0)));
        if !ridden {
            line.cubes.clear();
        }
        rotated(line, Vec3::new(-FRAC_PI_6, 0.0, 0.0))
    };
    let mouth = |x| vbox((29, 5), (x, -9.0, -6.0), (1.0, 2.0, 2.0));
    let saddle = vbox((26, 0), (-5.0, -8.0, -9.0), (10.0, 9.0, 9.0));
    let strap = vbox((1, 1), (-3.0, -11.0, -1.9), (6.0, 5.0, 6.0));
    let wrap = vbox((19, 0), (-2.0, -11.0, -4.0), (4.0, 5.0, 2.0));
    let cubes = vec![deformed(saddle, 0.5)];
    parts.extend([
        vpart("saddle", Some(body), Vec3::ZERO, cubes),
        on_head("left_saddle_mouth", mouth(2.0)),
        on_head("right_saddle_mouth", mouth(-3.0)),
        line("left_saddle_line", 3.1),
        line("right_saddle_line", -3.1),
        on_head("head_saddle", deformed(strap, 0.22)),
        on_head("mouth_saddle_wrap", deformed(wrap, 0.2)),
    ]);
    bake_root_scaled(parts, factor, 64, 64)
}

/// `AbstractEquineModel.createBodyMesh(0.1)`, whose body, neck and ears keep
/// their own size.
pub fn bake_horse_armor_model(factor: f32) -> BakedEntityModel {
    let mut parts = equine_parts();
    for part in &mut parts {
        if matches!(
            &*part.name,
            "body" | "head_parts" | "left_ear" | "right_ear"
        ) {
            continue;
        }
        for cube in &mut part.cubes {
            cube.deformation = 0.1;
        }
    }
    bake_root_scaled(parts, factor, 64, 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reins_only_show_with_a_rider() {
        let quads = |ridden| bake_equine_saddle_model(1.1, ridden).vertices.len();
        assert!(quads(true) > quads(false));
    }

    #[test]
    fn armour_keeps_the_parts_that_move() {
        let names = |model: BakedEntityModel| -> Vec<String> {
            model
                .parts
                .iter()
                .map(|part| part.name.to_string())
                .collect()
        };
        assert_eq!(
            names(bake_horse_armor_model(1.1)),
            names(super::super::bake_horse_model())
        );
    }
}
