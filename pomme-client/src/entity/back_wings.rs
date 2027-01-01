//! Elytras worn in a Curios slot, which leave the chest free. Elytra Slot
//! draws them and lets their wearer glide; `back_wings` in
//! `modded/compat/elytraslot.json` has the ones it knows.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::serverbound::GamePacket;
use serde::Deserialize;

/// Where the elytras' wings are among the equipment assets.
const ASSET: &str = "back_wings/";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackWings {
    /// The picture of the wings of each elytra.
    textures: HashMap<String, String>,
    /// Elytras that show as they do in the chest slot, by a model of their own.
    armor: Vec<String>,
    glide: Message,
}

/// What tells the server that such a glide starts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    channel: String,
    data: Vec<u8>,
}

static KNOWN: LazyLock<Option<BackWings>> =
    LazyLock::new(|| crate::ui::pack_tooltips::section("back_wings"));

fn known() -> Option<&'static BackWings> {
    pomme_modpack::active()?;
    KNOWN.as_ref()
}

/// Whether the item `name` in a Curios slot gives wings.
pub fn is_elytra(name: &str) -> bool {
    known().is_some_and(|known| known.textures.contains_key(name) || has(&known.armor, name))
}

fn has(names: &[String], name: &str) -> bool {
    names.iter().any(|known| known == name)
}

/// Whether the elytra `name` shows by the model it has in the chest slot.
pub fn is_armor(name: &str) -> bool {
    known().is_some_and(|known| has(&known.armor, name))
}

/// The equipment asset that has the wings of the item `name`.
pub fn asset(name: &str) -> String {
    format!("{ASSET}{name}")
}

/// The equipment assets of all elytras, with their textures.
pub fn assets() -> impl Iterator<Item = (String, &'static str)> {
    let textures = known().into_iter().flat_map(|known| &known.textures);
    textures.map(|(name, texture)| (asset(name), texture.as_str()))
}

/// Tells the server that a glide on such wings starts.
pub fn glide() -> Option<GamePacket> {
    let glide = &known()?.glide;
    Some(GamePacket::CustomPayload {
        id: glide.channel.clone(),
        data: glide.data.clone(),
    })
}
