//! Vanilla `BiomeManager`: biomes are kept for every four blocks, and a block
//! takes the one of the eight around it whose shifted middle is nearest, so
//! their borders are ragged instead of square.

/// The biome at `block`, where `stored` gives the one kept for a cell of four
/// blocks and `seed` is the one the server tells of its world.
pub fn biome(seed: i64, block: [i32; 3], stored: impl Fn([i32; 3]) -> u32) -> u32 {
    let low = block.map(|at| at.wrapping_sub(2));
    let cell = low.map(|at| at >> 2);
    let within = low.map(|at| f64::from(at & 3) / 4.0);
    let corner = |i: usize| {
        let up = [i >> 2 & 1, i >> 1 & 1, i & 1];
        std::array::from_fn(|axis| cell[axis].wrapping_add(up[axis] as i32))
    };
    let around: [u32; 8] = std::array::from_fn(|i| stored(corner(i)));
    if around.iter().all(|&biome| biome == around[0]) {
        return around[0];
    }
    let (mut nearest, mut least) = (0, f64::INFINITY);
    for i in 0..8 {
        let at = corner(i);
        let off = std::array::from_fn(|axis| within[axis] - f64::from(at[axis] - cell[axis]));
        let far = shifted_distance(seed, at, off);
        if far < least {
            (nearest, least) = (i, far);
        }
    }
    around[nearest]
}

/// `getFiddledDistance`.
fn shifted_distance(seed: i64, cell: [i32; 3], off: [f64; 3]) -> f64 {
    let mut random = seed;
    for at in cell.into_iter().chain(cell) {
        random = next(random, i64::from(at));
    }
    let mut sum = 0.0;
    for (i, off) in off.into_iter().enumerate() {
        if i > 0 {
            random = next(random, seed);
        }
        let shift = ((random >> 24).rem_euclid(1024) as f64 / 1024.0 - 0.5) * 0.9;
        sum += (off + shift) * (off + shift);
    }
    sum
}

/// `LinearCongruentialGenerator.next`.
fn next(random: i64, add: i64) -> i64 {
    random
        .wrapping_mul(
            random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407),
        )
        .wrapping_add(add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_border_is_ragged_but_stays_close() {
        let stored = |[x, _, _]: [i32; 3]| u32::from(x >= 0);
        let at = |x, z| biome(42, [x, 64, z], stored);
        assert!((0..64).all(|z| at(-8, z) == 0 && at(8, z) == 1));
        let edge = |z| (-8..8).find(|&x| at(x, z) == 1).unwrap();
        let edges: std::collections::BTreeSet<i32> = (0..64).map(edge).collect();
        assert!(edges.len() > 1, "{edges:?}");
        assert!(edges.iter().all(|x| (-4..=5).contains(x)), "{edges:?}");
    }
}
