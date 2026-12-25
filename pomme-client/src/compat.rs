//! The data files of `modded/compat`, one per mod: what a mod decides in its
//! client code, which no server or export knows. Each reader takes the
//! sections it knows.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_registry::builtin::MenuKind;

use crate::attribute::AttributeKind;
use crate::player::LocalPlayer;

pub const FILES: &[(&str, &str)] = &[
    (
        "minecraft",
        include_str!("../../modded/compat/minecraft.json"),
    ),
    ("aether", include_str!("../../modded/compat/aether.json")),
    (
        "biomesoplenty",
        include_str!("../../modded/compat/biomesoplenty.json"),
    ),
    ("carryon", include_str!("../../modded/compat/carryon.json")),
    (
        "easyanvils",
        include_str!("../../modded/compat/easyanvils.json"),
    ),
    (
        "easymagic",
        include_str!("../../modded/compat/easymagic.json"),
    ),
    (
        "shieldexp",
        include_str!("../../modded/compat/shieldexp.json"),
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
    fn a_shields_speed_is_known_by_the_id_the_wire_gives_it() {
        assert_eq!(
            super::steady_view(),
            ["minecraft:3c1b8a2e3c624f5c9e9a5b92fcae4d2c"]
        );
    }
}
