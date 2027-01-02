//! `RandomSource.create(seed)`, for what the game fixes by a seed and every
//! player sees alike: where the stars are, how long a ghast's tentacles are.
//! Faster Random swaps its generator, so all of that differs in its packs.

use crate::pack_features::Feature;
use crate::util::JavaRandom;

pub enum GameRandom {
    Java(JavaRandom),
    Mixed(MixRandom),
}

/// Java's `L64X128MixRandom`, from "LXM: Better Splittable Pseudorandom Number
/// Generators" (Steele and Vigna).
pub struct MixRandom {
    add: u64,
    state: u64,
    x: [u64; 2],
}

const SILVER_RATIO: u64 = 0x6A09_E667_F3BC_C909;
const GOLDEN_RATIO: u64 = 0x9E37_79B9_7F4A_7C15;
const MULTIPLIER: u64 = 0xD134_2543_DE82_EF95;

/// A 64-bit finalizer: two rounds of shift and multiply, then a shift.
fn mix(mut z: u64, shifts: [u32; 3], factors: [u64; 2]) -> u64 {
    for (shift, factor) in shifts.into_iter().zip(factors) {
        z = (z ^ (z >> shift)).wrapping_mul(factor);
    }
    z ^ (z >> shifts[2])
}

fn mix_murmur(z: u64) -> u64 {
    mix(
        z,
        [33, 33, 33],
        [0xFF51_AFD7_ED55_8CCD, 0xC4CE_B9FE_1A85_EC53],
    )
}

fn mix_stafford(z: u64) -> u64 {
    mix(
        z,
        [30, 27, 31],
        [0xBF58_476D_1CE4_E5B9, 0x94D0_49BB_1331_11EB],
    )
}

fn mix_lea(z: u64) -> u64 {
    mix(
        z,
        [32, 32, 32],
        [0xDABA_0B6E_B093_22E3, 0xDABA_0B6E_B093_22E3],
    )
}

impl MixRandom {
    fn new(seed: i64) -> Self {
        let seed = seed as u64 ^ SILVER_RATIO;
        Self {
            add: mix_murmur(seed) | 1,
            state: 1,
            x: [
                mix_stafford(seed),
                mix_stafford(seed.wrapping_add(GOLDEN_RATIO)),
            ],
        }
    }

    fn next_long(&mut self) -> u64 {
        let [x0, mut x1] = self.x;
        let result = mix_lea(self.state.wrapping_add(x0));
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.add);
        x1 ^= x0;
        self.x = [x0.rotate_left(24) ^ x1 ^ (x1 << 16), x1.rotate_left(37)];
        result
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_long() >> 32) as u32
    }

    /// `RandomSupport.boundedNextInt`.
    fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0);
        let drawn = self.next_u32() as i32;
        let most = bound - 1;
        if bound & most == 0 {
            return drawn & most;
        }
        let mut u = (drawn as u32 >> 1) as i32;
        loop {
            let value = u % bound;
            // Java relies on int overflow here to reject biased samples.
            if u.wrapping_add(most).wrapping_sub(value) >= 0 {
                return value;
            }
            u = (self.next_u32() >> 1) as i32;
        }
    }
}

impl GameRandom {
    pub fn new(seed: i64) -> Self {
        if Feature::FasterRandom.is_on() {
            Self::Mixed(MixRandom::new(seed))
        } else {
            Self::Java(JavaRandom::new(seed))
        }
    }

    pub fn next_float(&mut self) -> f32 {
        match self {
            Self::Java(random) => random.next_float(),
            Self::Mixed(random) => (random.next_u32() >> 8) as f32 / (1u32 << 24) as f32,
        }
    }

    pub fn next_double(&mut self) -> f64 {
        match self {
            Self::Java(random) => random.next_double(),
            Self::Mixed(random) => (random.next_long() >> 11) as f64 / (1u64 << 53) as f64,
        }
    }

    /// In `[0, bound)`.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        match self {
            Self::Java(random) => random.next_int(bound),
            Self::Mixed(random) => random.next_int(bound),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `RandomGeneratorFactory.of("L64X128MixRandom").create(seed)` draws
    /// them on the JVM.
    #[test]
    fn mixed_draws_are_javas() {
        for (seed, longs, double, float, ints) in [
            (
                0,
                [5_462_611_082_047_578_805, 6_542_559_582_828_032_015],
                0.199_734_638_009_943_18,
                0.534_452_74,
                [5, 11, 43],
            ),
            (
                42,
                [-5_600_175_640_509_174_766, -6_068_984_182_338_578_160],
                0.707_524_353_951_533_7,
                0.815_356_4,
                [5, 15, 847],
            ),
            (
                -987_654_321,
                [245_568_461_032_884_916, -433_852_657_393_723_681],
                0.029_391_480_119_410_95,
                0.766_487_2,
                [0, 5, 76],
            ),
            (
                10842,
                [4_880_690_594_755_551_622, -8_393_035_546_952_354_478],
                0.069_577_615_553_888_2,
                0.782_438_93,
                [0, 10, 814],
            ),
        ] {
            let mut random = MixRandom::new(seed);
            assert_eq!(longs.map(|_: i64| random.next_long() as i64), longs);
            let mut random = GameRandom::Mixed(random);
            assert!((random.next_double() - double).abs() < 1.0e-15);
            assert!((random.next_float() - float).abs() < 1.0e-6);
            assert_eq!([10, 16, 1000].map(|bound| random.next_int(bound)), ints);
        }
    }

    #[test]
    fn without_the_mod_it_is_javas_own() {
        // `new java.util.Random(42).nextDouble()` on the JVM.
        let drawn = GameRandom::new(42).next_double();
        assert!((drawn - 0.727_563_680_032_868_1).abs() < 1.0e-15);
    }
}
