//! What a pack's client mods add that this client has built in. Each is on only
//! in a pack with the mod it stands for, and looks like that mod; for another
//! mod of the kind (JourneyMap for Xaero's) it stays off.
//!
//! The rest follows the pack by itself: the recipe viewer is there if JEI's
//! recipes were recorded, and what a file of `modded/compat` switches on (the
//! sort buttons, whether the item list waits for a search) if its mod is.

use crate::ui::pack_tooltips::client_has_mod;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// With its waypoints.
    Minimap,
    WorldMap,
    /// The box that says what one looks at.
    BlockInfo,
    /// Hearts, armour and food in coloured rows.
    Bars,
    /// The effects one has, as a list with their times.
    EffectList,
    /// Things that carry light give it where they are.
    MovingLights,
    /// The outer layer of players' skins stands out.
    SkinLayers,
    /// Who wrote a chat line, by their face.
    ChatHeads,
    /// Newly picked up items are marked.
    ItemMarks,
    /// The view drawn closer with a key, and its way with a spyglass.
    Zoom,
    /// Items moved by dragging over slots, and with the wheel.
    MouseTweaks,
    /// A wandering trader nearby is told of and outlined.
    TraderBell,
    /// Tips on the pause and death screens.
    Tips,
    /// The advancements in a window as large as the screen.
    BetterAdvancements,
    /// Lying down with a key.
    Crawl,
    /// A key that swaps the hotbar with a row of the inventory.
    HotbarChanger,
    /// Clouds end nearer, with the render distance, and are seen under water.
    NearClouds,
    /// Chunks stay after the server takes them back, and it has no say in how
    /// far one sees.
    Farsight,
    /// Flashes in the End's sky.
    EndFlashes,
    /// Pictures with a twin named `_e` glow where the twin is.
    GlowingTextures,
    /// What the game fixes by a seed comes out otherwise.
    FasterRandom,
}

impl Feature {
    /// The mod it stands for.
    const fn stands_for(self) -> &'static str {
        match self {
            Self::Minimap => "xaerominimap",
            Self::WorldMap => "xaeroworldmap",
            Self::BlockInfo => "jade",
            Self::Bars => "overflowingbars",
            Self::EffectList => "stylisheffects",
            Self::MovingLights => "sodium_dynamic_lights",
            Self::SkinLayers => "skinlayers3d",
            Self::ChatHeads => "chat_heads",
            Self::ItemMarks => "highlighter",
            Self::Zoom => "justzoom",
            Self::BetterAdvancements => "betteradvancements",
            Self::MouseTweaks => "mousetweaks",
            Self::TraderBell => "traderbell",
            Self::Tips => "immersivetips",
            Self::Crawl => "crawlondemand",
            Self::HotbarChanger => "quark",
            Self::NearClouds => "embeddium",
            Self::Farsight => "farsight_view",
            Self::EndFlashes => "vanillabackport",
            Self::GlowingTextures => "continuity",
            Self::FasterRandom => "faster_random",
        }
    }

    pub fn is_on(self) -> bool {
        in_pack(self.stands_for())
    }
}

/// Whether the pack has the mod `id`, on its server or only in its client.
pub fn in_pack(id: &str) -> bool {
    pomme_modpack::active().is_some_and(|pack| pack.has_mod(id) || client_has_mod(id))
}
