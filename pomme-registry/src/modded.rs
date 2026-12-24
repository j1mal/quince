//! The active mod pack's entries of the registries `open_registry!` declares,
//! numbered past the end of the builtin ones in the pack's own order. The
//! native tables of `pomme-protocol` number them the same way.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::Identifier;

/// One registry's modded entries. Empty until a pack is active, so a run
/// without one has the builtin entries and no others.
pub(crate) struct Extension {
    registry: &'static str,
    entries: OnceLock<Entries>,
}

struct Entries {
    names: Vec<&'static str>,
    index: HashMap<&'static str, u32>,
}

impl Extension {
    pub(crate) const fn new(registry: &'static str) -> Self {
        Self {
            registry,
            entries: OnceLock::new(),
        }
    }

    fn entries(&self) -> Option<&Entries> {
        let pack = pomme_modpack::active()?;
        Some(self.entries.get_or_init(|| {
            let names: Vec<_> = pack.registries.modded(self.registry).collect();
            let index = (0..).zip(&names).map(|(at, &name)| (name, at)).collect();
            Entries { names, index }
        }))
    }

    /// The `index`th modded entry's identifier.
    pub(crate) fn name(&self, index: u32) -> Option<&'static str> {
        self.entries()?.names.get(index as usize).copied()
    }

    /// Where `ident` is among the modded entries.
    pub(crate) fn index_of(&self, ident: &Identifier) -> Option<u32> {
        let entries = self.entries()?;
        entries.index.get(ident.to_short_string().as_str()).copied()
    }
}
