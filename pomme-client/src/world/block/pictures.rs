//! Pictures a pack gives to some stacks of an item, such as a book of each
//! enchantment: the export's `item_pictures.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_item::components::{Enchantments, StoredEnchantments};
use pomme_registry::builtin::ItemKind;
use pomme_registry::{DataRegistry, Identifier};
use serde::Deserialize;

#[derive(Deserialize)]
struct Row {
    items: Vec<String>,
    enchantments: Vec<String>,
    #[serde(default = "any_level")]
    levels: [i32; 2],
    texture: String,
}

const fn any_level() -> [i32; 2] {
    [i32::MIN, i32::MAX]
}

struct Picture {
    /// The pack's numbers.
    enchantments: Vec<u32>,
    levels: [i32; 2],
    texture: String,
}

#[derive(Default)]
struct Pictures(HashMap<ItemKind, Vec<Picture>>);

impl Pictures {
    /// `rows` for a pack numbering its enchantments as `names`.
    fn new(rows: Vec<Row>, names: &[Option<String>]) -> Self {
        let number = |name: &String| {
            let id = Identifier::new(name.as_str());
            let place = |known: &Option<String>| {
                let known = known.as_deref();
                known.is_some_and(|known| Identifier::new(known) == id)
            };
            names.iter().position(place).map(|at| at as u32)
        };
        let mut pictures: HashMap<ItemKind, Vec<Picture>> = HashMap::new();
        for row in rows {
            let enchantments: Vec<u32> = row.enchantments.iter().filter_map(number).collect();
            for item in row.items.iter().filter_map(|item| item.parse().ok()) {
                pictures.entry(item).or_default().push(Picture {
                    enchantments: enchantments.clone(),
                    levels: row.levels,
                    texture: row.texture.clone(),
                });
            }
        }
        Self(pictures)
    }

    fn of(&self, stack: &ItemStackData) -> Option<&str> {
        let pictures = self.0.get(&stack.kind)?;
        let stored = stack.component::<StoredEnchantments>();
        let own = stack.component::<Enchantments>();
        let levels = stored.map(|stored| stored.levels).into_iter();
        let levels: Vec<_> = levels.chain(own.map(|own| own.levels)).flatten().collect();
        let fits = |picture: &&Picture| {
            levels.iter().any(|(enchantment, level)| {
                (picture.levels[0]..=picture.levels[1]).contains(level)
                    && picture.enchantments.contains(&enchantment.protocol_id())
            })
        };
        pictures
            .iter()
            .find(fits)
            .map(|picture| picture.texture.as_str())
    }
}

static PICTURES: LazyLock<Pictures> = LazyLock::new(|| {
    let load = || {
        let pack = pomme_modpack::active()?;
        let rows = pack.optional_table("item_pictures")?;
        Some(Pictures::new(rows, pack.registries.names("enchantment")))
    };
    load().unwrap_or_default()
});

/// The flat item `stack` draws as instead of its own.
pub fn of(stack: &ItemStackData) -> Option<&'static str> {
    PICTURES.of(stack)
}

/// Each picture with an item it is for, whose place it takes.
pub fn all() -> impl Iterator<Item = (ItemKind, &'static str)> {
    let rows = PICTURES.0.iter();
    rows.flat_map(|(item, pictures)| {
        pictures
            .iter()
            .map(|picture| (*item, picture.texture.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_has_the_picture_of_its_enchantment() {
        let rows = serde_json::from_str(
            r#"[{"items": ["enchanted_book"], "enchantments": ["mod:reaping"], "texture": "a"},
                {"items": ["enchanted_book", "mod:gone"], "enchantments": ["mod:gone", "sharpness"],
                 "levels": [2, 3], "texture": "b"}]"#,
        )
        .unwrap();
        let names = [
            Some("sharpness".to_owned()),
            None,
            Some("mod:reaping".to_owned()),
        ];
        let pictures = Pictures::new(rows, &names);
        let book = |id, level| {
            let levels = vec![(DataRegistry::new_raw(id), level)];
            ItemStackData::new(ItemKind::EnchantedBook, 1).with(&StoredEnchantments { levels })
        };
        assert_eq!(pictures.of(&book(2, 1)), Some("a"));
        assert_eq!(pictures.of(&book(0, 3)), Some("b"));
        assert_eq!(pictures.of(&book(0, 4)), None);
        assert_eq!(pictures.of(&book(1, 2)), None);
    }
}
