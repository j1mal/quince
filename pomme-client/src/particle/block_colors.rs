//! Particles that take the colour of the block they come from, such as
//! VanillaBackport's falling leaves. The export's recordings have whatever
//! colour the exporter's empty world gave them. Which particles those are is
//! `block_colored_particles` in `modded/compat/<mod>.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_block::BlockState;
use serde::Deserialize;

use super::{ParticleStore, ServerParticleKind};
use crate::position::BlockPos;
use crate::renderer::chunk::mesher::{BiomeClimate, int_to_rgb};
use crate::world::block::particles::LevelParticle;
use crate::world::block::render_assets::BlockRenderView;
use crate::world::chunk::ChunkStore;

/// More files than any pack has of them.
const MOST_FILES: usize = 4096;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    /// Without their options.
    particles: Vec<String>,
    /// The resource folder with the blocks' colours, where the block's own
    /// tint isn't it.
    colors: String,
}

/// A file of that folder.
#[derive(Deserialize)]
struct Entry {
    block: String,
    properties: Properties,
}

#[derive(Clone, Copy, Deserialize)]
struct Properties {
    color: i32,
    #[serde(default)]
    priority: i32,
}

struct Colors {
    particles: Vec<String>,
    of_block: HashMap<String, Properties>,
}

static COLORS: LazyLock<Option<Colors>> = LazyLock::new(|| {
    let rule: Rule = crate::ui::pack_tooltips::section("block_colored_particles")?;
    // Loose files, as the archive can't be listed.
    let folder = pomme_modpack::active()?.resources_dir();
    let folder = folder.join("assets/minecraft").join(&rule.colors);
    let files = std::fs::read_dir(&folder)
        .inspect_err(|error| tracing::warn!("{}: {error}", folder.display()))
        .into_iter()
        .flatten()
        .flatten()
        .take(MOST_FILES);
    let entries = files.filter_map(|file| {
        let json = std::fs::read(file.path()).ok()?;
        serde_json::from_slice(&json).ok()
    });
    Some(Colors {
        particles: rule.particles,
        of_block: by_block(entries),
    })
});

/// The entry of each block that goes before its others, by our names.
fn by_block(entries: impl Iterator<Item = Entry>) -> HashMap<String, Properties> {
    let mut all: HashMap<String, Properties> = HashMap::new();
    for Entry { block, properties } in entries {
        let name = block.strip_prefix("minecraft:").unwrap_or(&block);
        let known = all.entry(name.to_owned()).or_insert(properties);
        if properties.priority > known.priority {
            *known = properties;
        }
    }
    all
}

/// Whether the particle is one of them, by its options.
pub(super) fn takes_color(options: &str) -> bool {
    let name = options.split(' ').next().unwrap_or(options);
    COLORS
        .as_ref()
        .is_some_and(|colors| colors.particles.iter().any(|known| known == name))
}

/// `kind` with the block it comes from, if it takes that one's colour.
pub fn of_block(kind: ServerParticleKind, state: BlockState) -> ServerParticleKind {
    match kind {
        ServerParticleKind::Recorded(recording) if recording.takes_block_color() => {
            ServerParticleKind::OfBlock(recording, state)
        }
        kind => kind,
    }
}

impl ParticleStore {
    /// Gives those of `spawned` that wait for it their block's colour.
    pub fn color_by_block(
        &self,
        spawned: &mut [LevelParticle],
        registry: BlockRenderView<'_>,
        chunks: &ChunkStore,
        climates: &HashMap<u32, BiomeClimate>,
    ) {
        for particle in spawned {
            let ServerParticleKind::OfBlock(recording, state) = particle.kind else {
                continue;
            };
            let id = registry.block_state_table().block_state_data(state).id();
            let own = COLORS.as_ref().and_then(|colors| colors.of_block.get(id));
            let color = match own {
                Some(own) => int_to_rgb(own.color),
                None => {
                    let pos = BlockPos::containing(particle.pos);
                    self.state_tint(pos, state, registry, chunks, climates)
                }
            };
            particle.kind = ServerParticleKind::Colored(recording, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colour_with_priority_is_the_blocks() {
        let entry = |json| serde_json::from_str::<Entry>(json).unwrap();
        let entries = [
            entry(r#"{"block":"minecraft:azalea_leaves","properties":{"color":1}}"#),
            entry(r#"{"block":"minecraft:azalea_leaves","properties":{"color":2,"priority":5}}"#),
            entry(r#"{"block":"a:leaves","properties":{"color":3,"priority":0}}"#),
        ];
        let colors = by_block(entries.into_iter());
        assert_eq!(colors["azalea_leaves"].color, 2);
        assert_eq!(colors["a:leaves"].color, 3);
    }

    #[test]
    fn the_mods_rule_is_read() {
        let json = include_str!("../../../modded/compat/vanillabackport.json");
        let file: serde_json::Value = serde_json::from_str(json).unwrap();
        let rule: Rule = serde_json::from_value(file["block_colored_particles"].clone()).unwrap();
        assert!(
            rule.particles
                .contains(&"minecraft:tinted_leaves".to_owned())
        );
        assert_eq!(rule.colors, "leaf_colors");
    }
}
