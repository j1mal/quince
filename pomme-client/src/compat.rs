//! The data files of `modded/compat`, one per mod: what a mod decides in its
//! client code, which no server or export knows. Each reader takes the
//! sections it knows.

pub const FILES: &[(&str, &str)] = &[
    (
        "minecraft",
        include_str!("../../modded/compat/minecraft.json"),
    ),
    (
        "biomesoplenty",
        include_str!("../../modded/compat/biomesoplenty.json"),
    ),
];
