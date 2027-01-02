use super::*;

/// Mutable translation values scoped to one connection and its reconfiguration.
#[derive(Default)]
pub(super) struct SessionState {
    /// Legacy dimension keys in wire registry-id order.
    ///
    /// TODO: a reconfiguration whose registry data omits dimension_type keeps
    /// the previous list (as `config_sequence` keeps the previous
    /// `RegistryHolder`).
    pub(super) dimension_types: Vec<String>,
    /// Entities whose data indices aren't 26.3's, by id (see
    /// `Translation::record_spawn`).
    pub(super) index_lifts: std::collections::HashMap<u32, IndexShift>,
    /// TNT minecarts, whose wire primes them with event 10 where 26.2 sends
    /// 70.
    pub(super) tnt_minecarts: std::collections::HashSet<u32>,
    /// Minecarts whose wire syncs the custom display block as a state id at
    /// 11 and a flag at 13 (before 1.21.5), by id.
    pub(super) legacy_minecarts: std::collections::HashMap<u32, LegacyMinecartDisplay>,
    /// Entities of a mod's type, whose data only the mod can read.
    pub(super) placeholders: std::collections::HashMap<u32, modded::Placeholder>,
    /// Where mods added entity data, for each entity spawned while a pack is
    /// active.
    pub(super) added_data: std::collections::HashMap<u32, modded::AddedData>,
    /// What the mod's menu that just opened starts from.
    pub(super) menu_data: Option<Vec<u8>>,
    /// The blocks of the contraption that just spawned.
    pub(super) contraptions: Vec<(i32, crate::world::contraptions::Contraption)>,
    /// Tags mods added to the last entity data, with the entity's id.
    pub(super) mod_tags: Vec<(i32, simdnbt::owned::NbtCompound)>,
    /// The open trading post as far as it was sent, and its last news.
    pub(super) trading_post: trading_post::Gathering,
    pub(super) traders: Option<trading_post::Message>,
    /// The recorded actions mods' entities began in the last frame, `None`
    /// where one ended.
    pub(super) actions: Vec<(i32, Option<usize>)>,
    /// Whether the server knows the player to be sneaking.
    pub(super) sneak: Sneak,
}

/// How an entity's data indices differ from its native kind's.
#[derive(Clone, Copy)]
pub(super) enum IndexShift {
    /// 26.3 has a field here the wire lacks: the indices from it on sit one
    /// lower.
    Inserted(u8),
    /// The wire has a variant here the native kind lacks: the indices after
    /// it sit one higher.
    Variant(u8),
}

impl IndexShift {
    pub(super) fn native(self, index: u8) -> u8 {
        match self {
            Self::Inserted(at) if index >= at => index + 1,
            Self::Variant(at) if index == at => crate::entity::modded::VARIANT_INDEX,
            Self::Variant(at) if index > at => index - 1,
            _ => index,
        }
    }
}

/// The two values a pre-1.21.5 minecart shows its custom block with.
#[derive(Clone, Copy, Default)]
pub(super) struct LegacyMinecartDisplay {
    pub(super) block: u32,
    pub(super) custom: bool,
}

impl LegacyMinecartDisplay {
    /// The `OPTIONAL_BLOCK_STATE` id 1.21.5 syncs instead: 0 for none.
    pub(super) fn optional_state(self) -> u32 {
        if self.custom { self.block } else { 0 }
    }
}

impl SessionState {
    /// Drops what the session tracks for `entity`.
    pub(super) fn forget_entity(&mut self, entity: u32) {
        self.index_lifts.remove(&entity);
        self.tnt_minecarts.remove(&entity);
        self.legacy_minecarts.remove(&entity);
        self.placeholders.remove(&entity);
        self.added_data.remove(&entity);
    }

    /// Drops what the session tracks for every entity.
    pub(super) fn forget_entities(&mut self) {
        self.index_lifts.clear();
        self.tnt_minecarts.clear();
        self.legacy_minecarts.clear();
        self.placeholders.clear();
        self.added_data.clear();
    }
}

/// Connection-owned state paired with shared immutable protocol tables.
pub struct TranslationSession {
    tables: &'static Translation,
    // Inbound and outbound paths borrow the session across async operations.
    // Guards protect only synchronous rewrites and never cross an await.
    state: Mutex<SessionState>,
}

impl std::ops::Deref for TranslationSession {
    type Target = Translation;

    /// Exposes stateless operations and immutable registry remaps.
    fn deref(&self) -> &Self::Target {
        self.tables
    }
}

impl TranslationSession {
    /// Starts a connection with empty state and cached protocol tables.
    pub(crate) fn for_protocol(protocol: i32) -> Option<Self> {
        Some(Self {
            tables: cached(protocol)?,
            state: Mutex::default(),
        })
    }

    /// Splits a legacy login's registries into native configuration packets.
    pub fn split_login_registries(&self, raw: &[u8]) -> Option<Vec<Box<[u8]>>> {
        self.tables
            .split_login_registries_with_state(raw, &mut self.state.lock().unwrap())
    }

    /// Translates configuration frames and captures this connection's
    /// dimensions.
    pub fn translate_config_frame(&self, raw: Box<[u8]>) -> Vec<Box<[u8]>> {
        self.tables
            .translate_config_frame_with_state(raw, &mut self.state.lock().unwrap())
    }

    /// Translates a game frame using this connection's mutable state.
    pub fn translate_game_frame(&self, raw: Box<[u8]>) -> Option<Box<[u8]>> {
        self.tables
            .translate_game_frame_with_state(raw, &mut self.state.lock().unwrap())
    }

    /// The data a mod's menu came with, if the last frame opened one.
    pub fn take_menu_data(&self) -> Option<Vec<u8>> {
        self.state.lock().unwrap().menu_data.take()
    }

    /// The tags mods added to entity data in the last frame.
    pub fn take_mod_tags(&self) -> Vec<(i32, simdnbt::owned::NbtCompound)> {
        std::mem::take(&mut self.state.lock().unwrap().mod_tags)
    }

    /// The blocks of entities that the last frame spawned.
    pub fn take_contraptions(&self) -> Vec<(i32, crate::world::contraptions::Contraption)> {
        std::mem::take(&mut self.state.lock().unwrap().contraptions)
    }

    /// What the last frame said about a trading post's traders.
    pub fn take_traders(&self) -> Option<trading_post::Message> {
        self.state.lock().unwrap().traders.take()
    }

    /// The recorded actions entities began or ended in the last frame.
    pub fn take_actions(&self) -> Vec<(i32, Option<usize>)> {
        std::mem::take(&mut self.state.lock().unwrap().actions)
    }

    /// Translates an outbound game frame into the wire version's frames.
    pub fn translate_outbound_game_frame(&self, frame: Vec<u8>) -> Vec<Vec<u8>> {
        let sneak = self
            .tables
            .sneak_frame(&frame, &mut self.state.lock().unwrap().sneak);
        let translated = self.tables.translate_outbound_game_frame(frame);
        sneak.into_iter().chain(translated).collect()
    }
}
