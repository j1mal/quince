//! The data files of `modded/compat`, one per mod: what a mod decides in its
//! client code, which no server or export knows. Each reader takes the
//! sections it knows.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use pomme_registry::builtin::MenuKind;
use simdnbt::owned::NbtCompound;

use crate::attribute::AttributeKind;
use crate::player::LocalPlayer;

pub const FILES: &[(&str, &str)] = &[
    (
        "minecraft",
        include_str!("../../modded/compat/minecraft.json"),
    ),
    ("aether", include_str!("../../modded/compat/aether.json")),
    (
        "alexsmobs",
        include_str!("../../modded/compat/alexsmobs.json"),
    ),
    (
        "amendments",
        include_str!("../../modded/compat/amendments.json"),
    ),
    (
        "biomesoplenty",
        include_str!("../../modded/compat/biomesoplenty.json"),
    ),
    (
        "betterend",
        include_str!("../../modded/compat/betterend.json"),
    ),
    (
        "blue_skies",
        include_str!("../../modded/compat/blue_skies.json"),
    ),
    ("carryon", include_str!("../../modded/compat/carryon.json")),
    ("citadel", include_str!("../../modded/compat/citadel.json")),
    ("curios", include_str!("../../modded/compat/curios.json")),
    (
        "dragonmounts",
        include_str!("../../modded/compat/dragonmounts.json"),
    ),
    (
        "easyanvils",
        include_str!("../../modded/compat/easyanvils.json"),
    ),
    (
        "easymagic",
        include_str!("../../modded/compat/easymagic.json"),
    ),
    (
        "enchdesc",
        include_str!("../../modded/compat/enchdesc.json"),
    ),
    ("inmis", include_str!("../../modded/compat/inmis.json")),
    (
        "lionfishapi",
        include_str!("../../modded/compat/lionfishapi.json"),
    ),
    (
        "mowziesmobs",
        include_str!("../../modded/compat/mowziesmobs.json"),
    ),
    ("quark", include_str!("../../modded/compat/quark.json")),
    (
        "sereneseasons",
        include_str!("../../modded/compat/sereneseasons.json"),
    ),
    (
        "shieldexp",
        include_str!("../../modded/compat/shieldexp.json"),
    ),
    (
        "storagenetwork",
        include_str!("../../modded/compat/storagenetwork.json"),
    ),
    (
        "tradingpost",
        include_str!("../../modded/compat/tradingpost.json"),
    ),
    (
        "twilightforest",
        include_str!("../../modded/compat/twilightforest.json"),
    ),
    (
        "veinmining",
        include_str!("../../modded/compat/veinmining.json"),
    ),
];

/// Mods' menus that work as one of the game's own does.
static MENUS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        menus: HashMap<String, String>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.menus)
        .collect()
});

/// The menu whose screen shows `menu`.
pub fn menu(menu: MenuKind) -> MenuKind {
    MENUS
        .get(menu.to_str())
        .and_then(|like| like.parse().ok())
        .unwrap_or(menu)
}

/// Where some mods' menus show the player: x, y, width and height.
static PLAYERS: LazyLock<HashMap<String, [f32; 4]>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        player_in_menu: HashMap<String, [f32; 4]>,
    }
    let files = FILES.iter();
    files
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.player_in_menu)
        .collect()
});

/// Where the menu type `menu` shows the player.
pub fn player_in_menu(menu: &str) -> Option<[f32; 4]> {
    PLAYERS.get(menu).copied()
}

/// Where the server's configs have what our own screens want to know.
static SETTINGS: LazyLock<HashMap<String, Setting>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        settings: HashMap<String, Setting>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.settings)
        .collect()
});

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Setting {
    file: String,
    key: String,
}

/// What the server's mods have for `setting`: a number, or 1 for yes and 0
/// for no.
pub fn setting(setting: &str) -> Option<i32> {
    pomme_modpack::active()?;
    let Setting { file, key } = SETTINGS.get(setting)?;
    match pomme_forge::server_setting(file, key)?.as_str() {
        "true" => Some(1),
        "false" => Some(0),
        number => number.parse().ok(),
    }
}

/// The channels animation libraries announce an entity's animation on, and
/// their message there: the entity and the animation's place in its list.
static ANIMATIONS: LazyLock<HashMap<String, AnimationMessage>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        animations: HashMap<String, AnimationMessage>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.animations)
        .collect()
});

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationMessage {
    pub number: u8,
    /// Whether its two numbers are varints, not `int`s.
    pub varints: bool,
}

/// The message on `channel` that starts an animation.
pub fn animation_message(channel: &str) -> Option<AnimationMessage> {
    ANIMATIONS.get(channel).copied()
}

/// Models a mod's code picks from many, and the one shown for them all.
static STAND_INS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        stand_ins: HashMap<String, String>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.stand_ins)
        .collect()
});

/// The model to read in place of `model`.
pub fn stand_in(model: &str) -> Option<&'static str> {
    STAND_INS.get(model).map(String::as_str)
}

/// Mods' items whose name depends on the stack.
static NAMES: LazyLock<HashMap<String, NameRule>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        names: HashMap<String, NameRule>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.names)
        .collect()
});

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NameRule {
    /// The way to a string in the item's tag.
    tag: Vec<String>,
    /// The name's translation key, that string in place of `%s` with a dot
    /// for its colon.
    key: String,
}

impl NameRule {
    fn key(&self, tag: &NbtCompound) -> Option<String> {
        let (last, path) = self.tag.split_last()?;
        let mut tag = tag;
        for name in path {
            tag = tag.compound(name)?;
        }
        let value = tag.string(last)?.to_str();
        Some(self.key.replace("%s", &value.replace(':', ".")))
    }
}

/// The name a mod gives `stack` for what is in its tag.
pub fn item_name(stack: &ItemStackData) -> Option<String> {
    let rule = NAMES.get(stack.kind.to_str())?;
    let data = stack.component::<CustomData>()?;
    let tag = data.nbt.compound()?;
    Some(crate::lang::translate(&rule.key(&tag)?)?.to_owned())
}

/// Changes to the walking speed that a mod keeps out of the field of view, by
/// their 1.20.1 UUID.
static STEADY_VIEW: LazyLock<Vec<String>> = LazyLock::new(|| match pomme_modpack::active() {
    Some(_) => steady_view(),
    None => Vec::new(),
});

fn steady_view() -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        steady_view: Vec<String>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.steady_view)
        .map(|id| format!("minecraft:{}", id.replace('-', "")))
        .collect()
}

/// What the walking speed is multiplied by without the field of view
/// following.
pub fn steady_view_speed(player: &LocalPlayer) -> f32 {
    let speed = player.attributes.instance(AttributeKind::MovementSpeed);
    let factor: f64 = STEADY_VIEW
        .iter()
        .filter_map(|id| speed?.modifier(id))
        .map(|modifier| 1.0 + modifier.amount)
        .product();
    if factor > 0.0 { factor as f32 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn menus_are_like_one_of_the_games() {
        assert!(!super::MENUS.is_empty());
        for like in super::MENUS.values() {
            assert!(like.parse::<super::MenuKind>().is_ok(), "{like}");
        }
    }

    #[test]
    fn an_eggs_name_says_what_is_in_it() {
        use simdnbt::owned::{NbtCompound, NbtTag};
        let breed = NbtTag::String("dragonmounts:fire".into());
        let inner = NbtCompound::from_values(vec![("Breed".into(), breed)]);
        let tag = NbtCompound::from_values(vec![("BlockEntityTag".into(), inner.into())]);
        let rule = &super::NAMES["dragonmounts:dragon_egg"];
        let key = "block.dragonmounts.dragon_egg.dragonmounts.fire";
        assert_eq!(rule.key(&tag).as_deref(), Some(key));
        assert_eq!(rule.key(&NbtCompound::new()), None);
    }

    #[test]
    fn a_shields_speed_is_known_by_the_id_the_wire_gives_it() {
        assert_eq!(
            super::steady_view(),
            ["minecraft:3c1b8a2e3c624f5c9e9a5b92fcae4d2c"]
        );
    }
}
