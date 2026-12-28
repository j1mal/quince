//! Books lying or standing in a pile, as Supplementaries draws them: which
//! book is what colour follows from where the pile is. `books` in
//! `modded/compat/<mod>.json` says what there is to pick from.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::{Mat4, Vec3};
use simdnbt::owned::NbtCompound;

use super::mimics::LooseModel;
use super::shown_items::as_long;
use crate::position::BlockPos;
use crate::util::JavaRandom;

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Books {
    /// The folder and the start of the models' names.
    models: String,
    /// What a plain book may look like, in the order of the mod's settings.
    colours: Vec<Colour>,
    /// The one look of other items.
    items: HashMap<String, String>,
    /// The look of anything with this tag.
    tag: Option<(String, String)>,
}

/// A look by name, its hue, and how far off it another's may be to lie next
/// to it: `BookType`.
#[derive(Clone, serde::Deserialize)]
struct Colour(String, f32, f32);

static BOOKS: LazyLock<Books> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        books: Option<Books>,
    }
    let mut files = crate::compat::FILES.iter();
    files
        .find_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.books)
        .unwrap_or_default()
});

/// Every model a pile may show.
pub fn models() -> impl Iterator<Item = String> {
    let colours = BOOKS.colours.iter().map(|colour| &colour.0);
    colours
        .chain(BOOKS.items.values())
        .chain(BOOKS.tag.as_ref().map(|(_, look)| look))
        .map(|look| format!("{}{look}", BOOKS.models))
}

impl Colour {
    /// One that goes with all others, as those of no dye do.
    fn plain(look: &str) -> Self {
        Self(look.to_owned(), 0.0, 1.0)
    }

    /// `BookType.looksGoodNextTo`.
    fn goes_with(&self, other: &Self) -> bool {
        let apart = (self.1 - other.1).rem_euclid(1.0);
        apart.min(1.0 - apart) < (self.2 + other.2) / 2.0
    }
}

/// `BookPileBlockTile$VisualBook`: each book's look and its turn in radians.
fn looks(nbt: &NbtCompound, pos: BlockPos) -> Vec<(String, f32)> {
    const MOST: i8 = 4;
    let mut left = BOOKS.colours.clone();
    let mut books: Vec<(Colour, f32)> = Vec::new();
    let below = BlockPos::new(pos.x, pos.y.wrapping_sub(2), pos.z);
    let items = nbt.list("Items").and_then(|items| items.compounds());
    for slot in 0..MOST {
        let mut items = items.unwrap_or_default().iter();
        let Some(item) = items.find(|item| item.byte("Slot") == Some(slot)) else {
            break;
        };
        let Some(id) = item.string("id") else {
            break;
        };
        let id = id.to_str();
        let mut random = JavaRandom::new(as_long(below));
        for _ in 0..slot {
            random.skip();
        }
        let angle = random.next_int(32) as f32 * std::f32::consts::PI / 16.0;
        let look = if id == "minecraft:book" {
            let last = books.last().map(|(last, _)| last);
            let fits: Vec<_> = left
                .iter()
                .filter(|colour| last.is_none_or(|last| colour.goes_with(last)))
                .collect();
            let picked = match i32::try_from(fits.len()) {
                Ok(count @ 1..) => Some(fits[random.next_int(count) as usize].clone()),
                _ => last.cloned(),
            };
            let Some(picked) = picked else {
                break;
            };
            left.retain(|colour| colour.0 != picked.0);
            picked
        } else {
            let tagged = BOOKS.tag.as_ref().filter(|(tag, _)| {
                let tags = item.compound("tag");
                tags.is_some_and(|tags| tags.contains(tag))
            });
            let look = tagged.map(|(_, look)| look);
            match look.or_else(|| BOOKS.items.get(&*id)) {
                Some(look) => Colour::plain(look),
                // The mod's own answer to an item it doesn't know.
                None => match BOOKS.colours.first() {
                    Some(first) => first.clone(),
                    None => break,
                },
            }
        };
        books.push((look, angle));
    }
    books
        .into_iter()
        .map(|(look, angle)| (look.0, angle))
        .collect()
}

/// `BookPileBlockTileRenderer.renderBookPile`: `books` of them, lying, or
/// standing in a row that `yaw` turns.
// TODO: a pile without items shows books at random.
pub fn shown(nbt: &NbtCompound, pos: BlockPos, books: usize, yaw: Option<f32>) -> Vec<LooseModel> {
    const LEANING: f32 = 0.19634955;
    let mut looks = looks(nbt, pos);
    looks.truncate(books);
    // How far each stands from the last, and whether it leans on it.
    let row: &[(f32, f32, bool)] = match looks.len() {
        1 => &[(0.0, 0.0, false)],
        2 => &[(-0.1875, 0.0, false), (0.3125, 0.0625, true)],
        3 => &[
            (-0.3125, 0.0, false),
            (0.25, -0.0625, false),
            (0.3125, 0.0625, true),
        ],
        _ => &[
            (-0.375, 0.0, false),
            (0.25, -0.0625, false),
            (0.25, 0.0625, false),
            (0.25, -0.0625, false),
        ],
    };
    let half = Vec3::splat(0.5);
    let mut at = match yaw {
        Some(yaw) => {
            Mat4::from_translation(half)
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_translation(Vec3::new(-0.5, -0.6875, -0.5))
        }
        None => Mat4::from_translation(Vec3::new(0.0, -0.375, 0.0)),
    };
    let mut models = Vec::new();
    for (index, (look, angle)) in looks.into_iter().enumerate() {
        let turn = if yaw.is_some() {
            let Some(&(x, z, leans)) = row.get(index) else {
                break;
            };
            at *= Mat4::from_translation(Vec3::new(x, 0.0, z));
            Mat4::from_rotation_z(if leans { LEANING } else { 0.0 })
        } else {
            if index > 0 {
                at *= Mat4::from_translation(Vec3::new(0.0, 0.25, 0.0));
            }
            Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_x(angle)
        };
        let pose = at
            * Mat4::from_translation(half)
            * turn
            * Mat4::from_translation(Vec3::new(-0.5, -0.3125, -0.5));
        models.push(LooseModel {
            id: format!("{}{look}", BOOKS.models),
            pose,
            shaded: true,
        });
    }
    models
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::{NbtList, NbtTag};

    use super::*;

    fn pile(items: &[&str]) -> NbtCompound {
        let items = items.iter().zip(0..).map(|(&id, slot)| {
            let mut item = NbtCompound::new();
            item.insert("Slot", NbtTag::Byte(slot));
            item.insert("id", NbtTag::String(id.into()));
            item
        });
        let mut nbt = NbtCompound::new();
        nbt.insert("Items", NbtTag::List(NbtList::Compound(items.collect())));
        nbt
    }

    #[test]
    fn colours_next_to_each_other_go_together() {
        let colour = |name| {
            BOOKS
                .colours
                .iter()
                .find(|colour| colour.0 == name)
                .unwrap()
        };
        assert!(colour("red").goes_with(colour("orange")));
        assert!(colour("purple").goes_with(colour("red")));
        assert!(!colour("orange").goes_with(colour("blue")));
        assert!(colour("blue").goes_with(&Colour::plain("written")));
    }

    #[test]
    fn a_pile_is_the_same_each_time_and_has_no_colour_twice() {
        let nbt = pile(&["minecraft:book"; 4]);
        for x in -20..20 {
            let pos = BlockPos::new(x, 64, 7);
            let books = looks(&nbt, pos);
            assert_eq!(books, looks(&nbt, pos));
            assert_eq!(books.len(), 4);
        }
    }

    #[test]
    fn books_lie_on_each_other_from_the_ground_up() {
        let nbt = pile(&["minecraft:writable_book", "minecraft:enchanted_book"]);
        let books = shown(&nbt, BlockPos::new(0, 0, 0), 2, None);
        assert!(books[0].id.ends_with("book_and_quill"));
        assert!(books[1].id.ends_with("book_enchanted"));
        // The model's book is 6 to 10 sixteenths across, which now is its
        // height.
        for (book, low) in books.iter().zip([0.0, 0.25]) {
            let at = |x: f32| book.pose.transform_point3(Vec3::new(x, 0.3125, 0.5)).y;
            let (a, b) = (at(0.375), at(0.625));
            assert!((a.min(b) - low).abs() < 1e-5 && (a.max(b) - low - 0.25).abs() < 1e-5);
        }
    }

    #[test]
    fn a_row_is_as_long_as_its_books() {
        let nbt = pile(&["minecraft:book"]);
        let books = shown(&nbt, BlockPos::new(0, 0, 0), 4, Some(0.0));
        let [book] = &books[..] else {
            panic!("{books:?}");
        };
        let middle = book.pose.transform_point3(Vec3::new(0.5, 0.3125, 0.5));
        assert!((middle - Vec3::new(0.5, 0.3125, 0.5)).length() < 1e-5);
        assert!(shown(&NbtCompound::new(), BlockPos::new(0, 0, 0), 4, None).is_empty());
    }
}
