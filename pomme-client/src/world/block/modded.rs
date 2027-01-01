//! Block tables of the active mod pack, read from its export instead of the
//! embedded per-version data.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use super::render_assets::Tint;
use super::sound::{BlockSounds, SoundTable};
use super::{BehaviorEntry, BlockStateData, build_table_from};

/// The version whose vanilla rules (sounds, for one) apply under the mods.
pub(super) const VERSION: &str = "1.20.1";

/// Whether the active pack's table stands in for `protocol`'s own.
pub(super) fn serves(protocol: i32) -> bool {
    pomme_modpack::active().is_some_and(|pack| pack.manifest.protocol == protocol)
}

/// The key blockstates and tables share: modded names keep their namespace.
pub(super) fn block_name(namespace: &str, path: &str) -> String {
    if namespace == "minecraft" {
        path.to_owned()
    } else {
        format!("{namespace}:{path}")
    }
}

/// Adds the pack's blocks to the vanilla behaviors, which win where both know
/// a block. A pack without the file mines everything at the default speed.
pub(super) fn add_behaviors(behaviors: &mut HashMap<String, BehaviorEntry>) {
    let Some(pack) = pomme_modpack::active() else {
        return;
    };
    let modded: Result<HashMap<String, BehaviorEntry>, String> = pack
        .table("behavior")
        .map_err(|e| e.to_string())
        .and_then(|json| serde_json::from_slice(&json).map_err(|e| e.to_string()));
    match modded {
        Ok(modded) => {
            for (name, entry) in modded {
                behaviors.entry(name).or_insert(entry);
            }
        }
        Err(error) => tracing::warn!("mod pack block behavior: {error}"),
    }
}

fn pack_table<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    pomme_modpack::active()?.optional_table(name)
}

/// Whether `block` is a mod's; vanilla's own tables have the others.
fn is_modded(block: &str) -> bool {
    block.contains(':')
}

/// A mod's block's sound type; `None` for any other block, or for one an
/// older export says nothing of.
pub(super) fn sounds(block: &str) -> Option<&'static BlockSounds> {
    static SOUNDS: LazyLock<Option<SoundTable>> = LazyLock::new(|| pack_table("block_sounds"));
    SOUNDS.as_ref().filter(|_| is_modded(block))?.get(block)
}

/// How a block moves what walks on it, where that isn't as usual.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
pub(super) struct Movement {
    pub friction: Option<f32>,
    pub speed_factor: Option<f32>,
    pub jump_factor: Option<f32>,
}

/// [`Movement`] of a mod's block, all of it usual for any other.
pub(super) fn movement(block: &str) -> Movement {
    static MOVEMENT: LazyLock<HashMap<String, Movement>> =
        LazyLock::new(|| pack_table("movement").unwrap_or_default());
    if !is_modded(block) {
        return Movement::default();
    }
    MOVEMENT.get(block).copied().unwrap_or_default()
}

/// Whether every state of a mod's block holds water without a `waterlogged`
/// property, as kelp does.
pub(super) fn holds_water(block: &str) -> bool {
    static WATER: LazyLock<HashSet<String>> =
        LazyLock::new(|| pack_table("water").unwrap_or_default());
    is_modded(block) && WATER.contains(block)
}

/// The sides a mod's block doesn't draw against its own kind, a bit for each
/// `Direction`: `None` for one that draws them all, or if an older export says
/// nothing of it.
pub(super) fn culls_same(block: &str) -> Option<u8> {
    static CULLS: LazyLock<HashMap<String, u8>> =
        LazyLock::new(|| pack_table("culls_same").unwrap_or_default());
    CULLS.get(block).copied().filter(|_| is_modded(block))
}

/// Whether a click on a mod's block is the block's to take. What it does with
/// it is known only to the mod; without this the off hand would click it too,
/// and switch a switch straight back.
pub(crate) fn takes_clicks(block: &str) -> bool {
    static USES: LazyLock<HashSet<String>> =
        LazyLock::new(|| pack_table("uses").unwrap_or_default());
    is_modded(block) && USES.contains(block) && !crate::app::phases::tool_grid::lets_pass(block)
}

/// A biome colour's name, `#rrggbb` or nothing, for each `tintindex`.
type TintRow = Vec<Option<String>>;

/// The tint a client export recorded for a mod's block: `None` when the pack
/// has no such export, so another source has to say.
pub(super) fn exported_tint(block: &str, index: u32) -> Option<Tint> {
    static TINTS: LazyLock<Option<HashMap<String, TintRow>>> =
        LazyLock::new(|| pack_table("tints"));
    let tints = TINTS.as_ref().filter(|_| is_modded(block))?;
    let color = tints.get(block).and_then(|row| row.get(index as usize));
    Some(
        color
            .and_then(Option::as_deref)
            .map_or(Tint::None, read_tint),
    )
}

/// A biome's colour, faded, plus a fixed one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BiomeMix {
    /// Of the grass, else of the leaves.
    pub grass: bool,
    percent: u8,
    add: u32,
}

impl BiomeMix {
    /// `<grass or foliage>*<percent>+#<rrggbb>`.
    fn read(text: &str) -> Option<Self> {
        let (biome, rest) = text.split_once('*')?;
        let (percent, add) = rest.split_once("+#")?;
        Some(Self {
            grass: match biome {
                "grass" => true,
                "foliage" => false,
                _ => return None,
            },
            percent: percent.parse().ok()?,
            add: u32::from_str_radix(add, 16).ok()? & 0xFF_FFFF,
        })
    }

    pub(crate) fn rgb(self, biome: [f32; 3]) -> [f32; 3] {
        let [_, r, g, b] = self.add.to_be_bytes();
        let add = [r, g, b].map(|c| f32::from(c) / 255.0);
        let part = f32::from(self.percent) / 100.0;
        std::array::from_fn(|i| (biome[i] * part + add[i]).min(1.0))
    }

    /// Where no biome is at hand: with the colour an item of leaves has.
    pub(crate) fn anywhere(self) -> u32 {
        let [r, g, b] = self
            .rgb([0x48, 0xB5, 0x18].map(|c| c as f32 / 255.0))
            .map(|c| (c * 255.0).round() as u8);
        u32::from_be_bytes([0, r, g, b])
    }
}

fn read_tint(color: &str) -> Tint {
    if let Some(mix) = BiomeMix::read(color) {
        return Tint::BiomeMix(mix);
    }
    if let Some(own) = super::biome_colours::BiomeColour::read(color) {
        return Tint::OfBiome(own);
    }
    match color {
        "grass" => Tint::Grass,
        "foliage" => Tint::Foliage,
        "water" => Tint::Water,
        _ => color
            .strip_prefix('#')
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map_or(Tint::None, |rgb| Tint::Constant(rgb & 0xFF_FFFF)),
    }
}

/// Builds the pack's table. The game can't show a modded world without it, so
/// a missing or malformed file ends the run with its reason.
pub(super) fn build_pack_table() -> Vec<BlockStateData> {
    let pack = pomme_modpack::active().expect("the pack slot is only used with a pack");
    let read = |name: &str| {
        pack.table(name)
            .unwrap_or_else(|error| panic!("mod pack table: {error}"))
    };
    let parse_error = |name: &str, error| -> ! { panic!("mod pack {name}.json: {error}") };
    let blocks =
        serde_json::from_slice(&read("blocks")).unwrap_or_else(|e| parse_error("blocks", e));
    let states = serde_json::from_slice(&read("state")).unwrap_or_else(|e| parse_error("state", e));
    let pistons =
        serde_json::from_slice(&read("piston")).unwrap_or_else(|e| parse_error("piston", e));
    let table = build_table_from(blocks, states, pistons);
    tracing::info!("Mod pack: {} block states", table.len());
    table
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The exporter's rows, as `modded/exporter` writes them.
    #[test]
    fn exported_rows_read_as_sounds_and_movement() {
        let table: SoundTable = serde_json::from_str(
            r#"{"types":[{"volume":1.0,"pitch":1.5,"break_event":"mod:crack","step_event":"",
            "place_event":"block.metal.place","hit_event":"","fall_event":""}],
            "blocks":{"mod:cog":0,"mod:broken":9}}"#,
        )
        .unwrap();
        let cog = table.get("mod:cog").unwrap();
        assert_eq!((cog.pitch, &*cog.break_event), (1.5, "mod:crack"));
        assert!(table.get("mod:broken").is_none() && table.get("mod:other").is_none());

        let rows: HashMap<String, Movement> =
            serde_json::from_str(r#"{"mod:rink":{"friction":0.98}}"#).unwrap();
        assert_eq!(rows["mod:rink"].friction, Some(0.98));
        assert_eq!(rows["mod:rink"].jump_factor, None);
    }

    #[test]
    fn exported_tints_read_as_biome_or_fixed_colours() {
        assert_eq!(read_tint("foliage"), Tint::Foliage);
        assert_eq!(read_tint("#1a2b3c"), Tint::Constant(0x1A_2B3C));
        assert_eq!(read_tint("#oops"), Tint::None);
        assert_eq!(read_tint("foliage*x+#000000"), Tint::None);
        let Tint::BiomeMix(mix) = read_tint("foliage*50+#234d33") else {
            panic!("a mix");
        };
        let half = mix.rgb([0.0, 1.0, 0.0]);
        assert_eq!(half[0], 35.0 / 255.0);
        assert!((half[1] - 0.5 - 77.0 / 255.0).abs() < 1e-6);
        assert_eq!(read_tint(""), Tint::None);
    }

    #[test]
    fn only_modded_names_carry_a_namespace() {
        assert_eq!(block_name("minecraft", "stone"), "stone");
        assert_eq!(block_name("create", "shaft"), "create:shaft");
    }
}
