//! What an active mod pack changes in the registry tables: its own version's
//! table becomes the server's, and the native one gains the modded entries
//! past its end. The remaps match by name, so both directions follow.

use pomme_modpack::{Pack, Registries};

use super::{ClientRegistry, RegistryTable};
use crate::version::NATIVE;

/// The registries whose modded entries the client keeps apart. In any other
/// a modded id has no native equivalent, and whatever carries it is skipped.
const EXTENDED: [ClientRegistry; 6] = [
    ClientRegistry::BlockEntityType,
    ClientRegistry::EntityType,
    ClientRegistry::Item,
    ClientRegistry::Menu,
    ClientRegistry::ParticleType,
    ClientRegistry::SoundEvent,
];

impl RegistryTable {
    pub(super) fn with_active_pack(self) -> Self {
        match pomme_modpack::active() {
            Some(pack) => self.with_pack(pack),
            None => self,
        }
    }

    pub(super) fn with_pack(mut self, pack: &Pack) -> Self {
        if self.version.protocol == pack.manifest.protocol {
            self.renumber(&pack.registries);
        } else if self.version.protocol == NATIVE.protocol {
            self.extend(&pack.registries);
        }
        self
    }

    /// Takes the server's numbering of every registry the pack exports. An
    /// unused id gets the empty name, which no entry has.
    fn renumber(&mut self, pack: &Registries) {
        for registry in ClientRegistry::ALL {
            let names = pack.names(registry.key());
            if !names.is_empty() {
                self.registries[registry as usize] = names
                    .iter()
                    .map(|name| name.clone().unwrap_or_default())
                    .collect();
            }
        }
    }

    fn extend(&mut self, pack: &Registries) {
        for registry in EXTENDED {
            self.registries[registry as usize]
                .extend(pack.modded(registry.key()).map(str::to_owned));
        }
    }
}
