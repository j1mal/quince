//! Block tables of the active mod pack, read from its export instead of the
//! embedded per-version data.

use std::collections::HashMap;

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

    #[test]
    fn only_modded_names_carry_a_namespace() {
        assert_eq!(block_name("minecraft", "stone"), "stone");
        assert_eq!(block_name("create", "shaft"), "create:shaft");
    }
}
