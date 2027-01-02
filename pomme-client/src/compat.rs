//! The data files of `modded/compat`, one per mod: what a mod decides in its
//! client code, which no server or export knows. Each reader takes the
//! sections it knows.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_item::components::CustomData;
use pomme_registry::builtin::{ItemKind, MenuKind};
use simdnbt::owned::NbtCompound;

use crate::app::input::Action;
use crate::attribute::AttributeKind;
use crate::player::LocalPlayer;

pub const FILES: &[(&str, &str)] = &[
    (
        "minecraft",
        include_str!("../../modded/compat/minecraft.json"),
    ),
    ("aether", include_str!("../../modded/compat/aether.json")),
    (
        "naturescompass",
        include_str!("../../modded/compat/naturescompass.json"),
    ),
    (
        "aether_redux",
        include_str!("../../modded/compat/aether_redux.json"),
    ),
    (
        "deep_aether",
        include_str!("../../modded/compat/deep_aether.json"),
    ),
    (
        "galosphere",
        include_str!("../../modded/compat/galosphere.json"),
    ),
    ("gtceu", include_str!("../../modded/compat/gtceu.json")),
    (
        "alexsmobs",
        include_str!("../../modded/compat/alexsmobs.json"),
    ),
    (
        "amendments",
        include_str!("../../modded/compat/amendments.json"),
    ),
    (
        "biomemusic",
        include_str!("../../modded/compat/biomemusic.json"),
    ),
    (
        "biomesoplenty",
        include_str!("../../modded/compat/biomesoplenty.json"),
    ),
    (
        "bountiful",
        include_str!("../../modded/compat/bountiful.json"),
    ),
    (
        "betterend",
        include_str!("../../modded/compat/betterend.json"),
    ),
    (
        "blue_skies",
        include_str!("../../modded/compat/blue_skies.json"),
    ),
    (
        "hybrid_aquatic",
        include_str!("../../modded/compat/hybrid_aquatic.json"),
    ),
    (
        "subtle_effects",
        include_str!("../../modded/compat/subtle_effects.json"),
    ),
    ("twigs", include_str!("../../modded/compat/twigs.json")),
    (
        "yungscavebiomes",
        include_str!("../../modded/compat/yungscavebiomes.json"),
    ),
    (
        "soulfulnether",
        include_str!("../../modded/compat/soulfulnether.json"),
    ),
    (
        "supplementaries",
        include_str!("../../modded/compat/supplementaries.json"),
    ),
    (
        "azurelib",
        include_str!("../../modded/compat/azurelib.json"),
    ),
    ("glow_up", include_str!("../../modded/compat/glow_up.json")),
    (
        "guardvillagers",
        include_str!("../../modded/compat/guardvillagers.json"),
    ),
    (
        "illagerinvasion",
        include_str!("../../modded/compat/illagerinvasion.json"),
    ),
    ("carryon", include_str!("../../modded/compat/carryon.json")),
    ("chipped", include_str!("../../modded/compat/chipped.json")),
    ("citadel", include_str!("../../modded/compat/citadel.json")),
    (
        "clientsort",
        include_str!("../../modded/compat/clientsort.json"),
    ),
    ("curios", include_str!("../../modded/compat/curios.json")),
    (
        "distraction_free_recipes",
        include_str!("../../modded/compat/distraction_free_recipes.json"),
    ),
    (
        "recipeessentials",
        include_str!("../../modded/compat/recipeessentials.json"),
    ),
    (
        "elytraslot",
        include_str!("../../modded/compat/elytraslot.json"),
    ),
    ("create", include_str!("../../modded/compat/create.json")),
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
        "moonlight",
        include_str!("../../modded/compat/moonlight.json"),
    ),
    (
        "fastitemframes",
        include_str!("../../modded/compat/fastitemframes.json"),
    ),
    (
        "fastpaintings",
        include_str!("../../modded/compat/fastpaintings.json"),
    ),
    (
        "lionfishapi",
        include_str!("../../modded/compat/lionfishapi.json"),
    ),
    (
        "miningspeedtooltips",
        include_str!("../../modded/compat/miningspeedtooltips.json"),
    ),
    (
        "mowziesmobs",
        include_str!("../../modded/compat/mowziesmobs.json"),
    ),
    (
        "netherexp",
        include_str!("../../modded/compat/netherexp.json"),
    ),
    (
        "notenoughanimations",
        include_str!("../../modded/compat/notenoughanimations.json"),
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
        "sodium_dynamic_lights",
        include_str!("../../modded/compat/sodium_dynamic_lights.json"),
    ),
    (
        "sodium_leaf_culling",
        include_str!("../../modded/compat/sodium_leaf_culling.json"),
    ),
    (
        "stalwart_dungeons",
        include_str!("../../modded/compat/stalwart_dungeons.json"),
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
    (
        "vanillabackport",
        include_str!("../../modded/compat/vanillabackport.json"),
    ),
    (
        "visualworkbench",
        include_str!("../../modded/compat/visualworkbench.json"),
    ),
    (
        "another_furniture",
        include_str!("../../modded/compat/another_furniture.json"),
    ),
    (
        "barteringstation",
        include_str!("../../modded/compat/barteringstation.json"),
    ),
    (
        "cataclysm",
        include_str!("../../modded/compat/cataclysm.json"),
    ),
    (
        "fabrication",
        include_str!("../../modded/compat/fabrication.json"),
    ),
    (
        "farmersdelight",
        include_str!("../../modded/compat/farmersdelight.json"),
    ),
    (
        "waystones",
        include_str!("../../modded/compat/waystones.json"),
    ),
    (
        "waybound",
        include_str!("../../modded/compat/waybound.json"),
    ),
    (
        "whatareyouvotingfor",
        include_str!("../../modded/compat/whatareyouvotingfor.json"),
    ),
    (
        "jeresources",
        include_str!("../../modded/compat/jeresources.json"),
    ),
    (
        "elevatorid",
        include_str!("../../modded/compat/elevatorid.json"),
    ),
    (
        "friendsandfoes",
        include_str!("../../modded/compat/friendsandfoes.json"),
    ),
    (
        "justenoughprofessions",
        include_str!("../../modded/compat/justenoughprofessions.json"),
    ),
];

/// Mods' menus that work as one of the game's own does, or as another of
/// theirs.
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

/// The recipe book a mod's menu has, by the menu's name.
static BOOKS: LazyLock<HashMap<String, MenuBook>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        recipe_book: HashMap<String, MenuBook>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.recipe_book)
        .collect()
});

/// A recipe book for the four crafting slots a menu starts with.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuBook {
    /// Where the button for it is.
    pub button: [f32; 2],
    /// It hides the screen while open.
    #[serde(default)]
    pub alone: bool,
    /// It is closed when the screen opens.
    #[serde(default)]
    pub closed: bool,
    /// Not in creative mode.
    #[serde(default)]
    pub survival: bool,
}

pub fn menu_book(menu: &str) -> Option<MenuBook> {
    BOOKS.get(menu).copied()
}

/// Mods' items whose use does on the client what one of our keys does, such as
/// opening a screen, by the key's id.
static ITEM_KEYS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        item_keys: HashMap<String, String>,
    }
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.item_keys)
        .collect()
});

/// The key whose action using `item` runs.
pub fn item_key(item: ItemKind) -> Option<Action> {
    ITEM_KEYS
        .get(item.to_str())
        .and_then(|id| Action::from_id(id))
}

/// The light an item gives where it is carried or lies
/// (`app/phases/moving_lights.rs`).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct ItemLight {
    #[serde(flatten)]
    pub gives: ItemGives,
    /// Not under water.
    #[serde(default)]
    pub dry_only: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemGives {
    Light(u8),
    /// What this block gives.
    AsBlock(String),
}

/// By the item's id, without `minecraft:`.
static ITEM_LIGHTS: LazyLock<HashMap<String, ItemLight>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        item_lights: HashMap<String, ItemLight>,
    }
    let short = |id: &str| id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
    FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok())
        .flat_map(|file| file.item_lights)
        .map(|(item, mut light)| {
            if let ItemGives::AsBlock(block) = &mut light.gives {
                *block = short(block);
            }
            (short(&item), light)
        })
        .collect()
});

/// What a dynamic lights mod has for the item `name`, named as our blocks are.
pub fn item_light(name: &str) -> Option<&'static ItemLight> {
    ITEM_LIGHTS.get(name)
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
    fn menus_are_like_one_of_the_games_or_the_same_mods() {
        assert!(!super::MENUS.is_empty());
        let of = |id: &str| id.split(':').next().unwrap_or_default().to_owned();
        for (menu, like) in super::MENUS.iter() {
            let known = like.parse::<super::MenuKind>().is_ok();
            assert!(known || of(menu) == of(like), "{menu} {like}");
        }
    }

    #[test]
    fn items_give_the_light_their_mods_say() {
        use super::{ItemGives, item_light};
        let torch = item_light("torch").unwrap();
        assert_eq!(torch.gives, ItemGives::AsBlock("torch".to_owned()));
        assert!(torch.dry_only);
        let powder = item_light("blaze_powder").unwrap();
        assert_eq!(powder.gives, ItemGives::Light(10));
        assert!(!powder.dry_only);
        assert!(item_light("supplementaries:candle_holder").is_some());
        assert!(item_light("hybrid_aquatic:glowing_hook").is_some());
    }

    #[test]
    fn items_run_keys_that_exist() {
        assert!(!super::ITEM_KEYS.is_empty());
        for key in super::ITEM_KEYS.values() {
            assert!(super::Action::from_id(key).is_some(), "{key}");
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
