//! The recipe book on 1.20.1: the server names the recipes a player has
//! unlocked, and is told by name which one to lay out. What each is comes from
//! the pack's own table (`recipe_table`), as the server's list of them can only
//! be read with every mod's reader at hand. A recipe's number, which the native
//! book goes by, is its place in that table.

use std::sync::LazyLock;

use pomme_item::ItemStackData;
use pomme_registry::builtin::DataComponentKind;
use pomme_protocol::codec::{DecodeResult, Reader};
use pomme_protocol::wire;
use pomme_registry::Registry;
use pomme_registry::builtin::ItemKind;

use super::NetworkEvent;
use crate::recipe::{
    GhostRecipe, Ingredient, ItemStackTemplate, RecipeBookAddEntry, RecipeBookEntry,
    RecipeBookSettings, RecipeBookState, RecipeBookTypeSettings, RecipeDisplay, SlotDisplay,
};
use crate::recipe_table::{self, RecipeTable, Role};
use crate::ui::creative_tab_data::BUILDING_BLOCKS_ITEMS;
use crate::ui::pack_tooltips;

/// The channel the translation hands these packets on by, which no native
/// packet stands for.
const CHANNEL: &str = "quince:old_recipes";
/// Which packet it is.
pub(super) const UNLOCKED: u8 = 0;
pub(super) const GHOST: u8 = 1;
/// The most recipes named at once, and waiting for the table.
const MAX_RECIPES: usize = 1 << 17;

/// What a `recipe` packet says.
#[derive(Clone, Debug, PartialEq)]
pub struct Unlocked {
    settings: RecipeBookSettings,
    names: Vec<String>,
    what: What,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// These are all; the ones named here haven't been looked at.
    All(Vec<String>),
    More,
    Less,
}

/// The body of a native custom payload that carries `payload`.
pub(super) fn carry(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + CHANNEL.len() + 2);
    wire::write_utf(&mut out, CHANNEL);
    out.push(kind);
    out.extend_from_slice(payload);
    out
}

/// The event for a `custom_payload`, if it is one of these.
pub(super) fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    pomme_modpack::active()?;
    let mut reader = Reader::new(payload);
    if reader.utf(32767).ok()? != CHANNEL {
        return None;
    }
    let read = match reader.u8().ok()? {
        UNLOCKED => unlocked(&mut reader).map(|all| NetworkEvent::OldRecipes(Box::new(all))),
        _ => {
            let (container, name) = ghost(&mut reader).ok()?;
            let table = recipe_table::get()?;
            let recipe = table.named(&name).and_then(|at| entry(table, at))?;
            Ok(NetworkEvent::GhostRecipe(Box::new(GhostRecipe {
                container_id: container.into(),
                recipe: recipe.display,
            })))
        }
    };
    if let Err(error) = &read {
        tracing::warn!("A packet of recipes can't be read: {error:?}");
    }
    Some(read.map_err(|error| format!("{error:?}")))
}

fn ghost(reader: &mut Reader<'_>) -> DecodeResult<(u8, String)> {
    Ok((reader.u8()?, reader.utf(32767)?.to_owned()))
}

fn unlocked(reader: &mut Reader<'_>) -> DecodeResult<Unlocked> {
    let state = reader.varint()?;
    let mut settings = || -> DecodeResult<RecipeBookTypeSettings> {
        Ok(RecipeBookTypeSettings {
            open: reader.bool()?,
            filtering: reader.bool()?,
        })
    };
    let settings = RecipeBookSettings {
        crafting: settings()?,
        furnace: settings()?,
        blast_furnace: settings()?,
        smoker: settings()?,
    };
    let names = names(reader)?;
    let what = match state {
        0 => What::All(self::names(reader)?),
        1 => What::More,
        _ => What::Less,
    };
    Ok(Unlocked {
        settings,
        names,
        what,
    })
}

fn names(reader: &mut Reader<'_>) -> DecodeResult<Vec<String>> {
    let count = usize::try_from(reader.varint()?).unwrap_or(0);
    // Each takes a byte at least, so what is there ends a wrong count.
    let mut names = Vec::new();
    for _ in 0..count.min(MAX_RECIPES) {
        names.push(reader.utf(32767)?.to_owned());
    }
    Ok(names)
}

/// The section `whole_recipe_book` of a mod's file: the book has every recipe
/// from the start, and the server tells of none.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Whole {
    /// Those there is enough for come first, then the ones used most.
    craftable_first: bool,
}

static WHOLE: LazyLock<Option<Whole>> =
    LazyLock::new(|| pack_tooltips::section("whole_recipe_book"));

/// Sorts the buttons `shown` as the pack's mods do, if any does. `of` tells
/// whether one of a button's recipes can be made, and which they are.
pub fn best_first<I: Iterator<Item = u32>>(
    shown: &mut [usize],
    book: &RecipeBookState,
    of: impl Fn(usize) -> (bool, I),
) {
    let whole = pomme_modpack::active().and(WHOLE.as_ref());
    if !whole.is_some_and(|whole| whole.craftable_first) {
        return;
    }
    shown.sort_by_cached_key(|&index| {
        let (craftable, recipes) = of(index);
        let placed = |id| book.placed.get(&id).copied().unwrap_or(0);
        std::cmp::Reverse(match craftable {
            true => 1000,
            false => recipes.map(placed).fold(0, u32::saturating_add),
        })
    });
}

/// What the server said before the table was read.
#[derive(Default)]
pub struct Waiting {
    told: Vec<Unlocked>,
    /// Every recipe is in the book, or needn't be.
    whole: bool,
}

impl Waiting {
    pub fn push(&mut self, unlocked: Unlocked) {
        if matches!(unlocked.what, What::All(_)) {
            self.told.clear();
        }
        let named: usize = self.told.iter().map(|all| all.names.len() + 1).sum();
        if named < MAX_RECIPES {
            self.told.push(unlocked);
        }
    }

    /// Puts them in the book once the table is there; the new ones are for a
    /// toast.
    pub fn apply(&mut self, book: &mut RecipeBookState) -> Vec<RecipeDisplay> {
        if pomme_modpack::active().is_none() || (self.whole && self.told.is_empty()) {
            return Vec::new();
        }
        let whole = WHOLE.is_some();
        if !whole && self.told.is_empty() {
            return Vec::new();
        }
        let Some(table) = recipe_table::get() else {
            return Vec::new();
        };
        if !std::mem::replace(&mut self.whole, true) && whole {
            let entries = table.for_books().filter_map(|place| {
                Some(RecipeBookAddEntry {
                    contents: entry(table, place)?,
                    highlight: false,
                    notification: false,
                })
            });
            book.apply_add(entries.collect(), true);
        }
        let all = std::mem::take(&mut self.told).into_iter();
        all.flat_map(|unlocked| unlocked.apply(table, book)).collect()
    }
}

impl Unlocked {
    fn apply(self, table: &RecipeTable, book: &mut RecipeBookState) -> Vec<RecipeDisplay> {
        let places = |names: &[String]| -> Vec<u32> {
            names.iter().filter_map(|name| table.named(name)).collect()
        };
        book.apply_settings(self.settings);
        let known = places(&self.names);
        let (new, all) = match &self.what {
            What::Less => {
                book.remove(known);
                return Vec::new();
            }
            What::More => (known.iter().copied().collect(), false),
            What::All(new) => (places(new).into_iter().collect(), true),
        };
        let new: std::collections::HashSet<u32> = new;
        let entries = known.iter().filter_map(|&place| {
            Some(RecipeBookAddEntry {
                contents: entry(table, place)?,
                highlight: new.contains(&place),
                notification: !all,
            })
        });
        let entries: Vec<_> = entries.collect();
        let toasts = entries.iter().filter(|entry| entry.notification);
        let toasts = toasts.map(|entry| entry.contents.display.clone()).collect();
        book.apply_add(entries, all);
        toasts
    }
}

/// The book's entry for the recipe at `place`, if its kind has a book.
fn entry(table: &RecipeTable, place: u32) -> Option<RecipeBookEntry> {
    let (category, recipe) = table.at(place)?;
    let output = recipe.slots.iter().find(|slot| slot.role == Role::Output)?;
    let result = table.options(output).iter().find_map(|made| match made {
        recipe_table::Ingredient::Item { stack, .. } => Some(stack),
        recipe_table::Ingredient::Other(_) => None,
    })?;
    let shown = SlotDisplay::ItemStack(ItemStackTemplate {
        item: result.kind.to_u32(),
        count: result.count,
        components: Default::default(),
    });
    let grid = recipe_table::crafting_grid(table, recipe);
    let options = |cell: &Vec<ItemKind>| cell.iter().map(|kind| kind.to_u32()).collect();
    let used = grid.iter().filter(|cell| !cell.is_empty());
    let needs: Vec<_> = used.map(|cell| Ingredient::Items(options(cell))).collect();
    if needs.is_empty() {
        return None;
    }
    let station = |kind: ItemKind| SlotDisplay::Item(kind.to_u32());
    let smelted = |kind, duration| RecipeDisplay::Furnace {
        ingredient: SlotDisplay::Tag(needs[0].clone()),
        fuel: SlotDisplay::AnyFuel,
        result: shown.clone(),
        crafting_station: station(kind),
        duration,
        experience: 0.0,
    };
    let (display, tab) = match category {
        "minecraft:crafting" => {
            let [columns, rows] = used_part(&grid);
            let cells = rows.clone().flat_map(|row| {
                let columns = columns.clone();
                columns.map(move |column| row * 3 + column)
            });
            let cell = |at: usize| match grid[at].is_empty() {
                true => SlotDisplay::Empty,
                false => SlotDisplay::Tag(Ingredient::Items(options(&grid[at]))),
            };
            let display = RecipeDisplay::Shaped {
                width: columns.len() as u32,
                height: rows.len() as u32,
                ingredients: cells.map(cell).collect(),
                result: shown,
                crafting_station: station(ItemKind::CraftingTable),
            };
            (display, crafting_tab(result))
        }
        "minecraft:furnace" => (smelted(ItemKind::Furnace, 200), 4 + smelting_tab(result)),
        // Without a tab for food.
        "minecraft:blasting" => {
            let tab = 7 + smelting_tab(result).saturating_sub(1);
            (smelted(ItemKind::BlastFurnace, 100), tab)
        }
        "minecraft:smoking" => (smelted(ItemKind::Smoker, 100), 9),
        _ => return None,
    };
    let (category, group) = recipe.book.unwrap_or((tab, None));
    Some(RecipeBookEntry {
        id: place,
        display,
        group,
        category,
        crafting_requirements: Some(needs),
    })
}

/// The columns and rows of a grid that anything lies in.
fn used_part(grid: &[Vec<ItemKind>; 9]) -> [std::ops::Range<usize>; 2] {
    let used = |line: &dyn Fn(usize) -> usize| {
        let lines = (0..9).filter(|&at| !grid[at].is_empty()).map(line);
        let (first, last) = lines.fold((3, 0), |(a, b), line| (a.min(line), b.max(line + 1)));
        first.min(last)..last
    };
    [used(&|at| at % 3), used(&|at| at / 3)]
}

/// The tab a crafting recipe is under: building, redstone, equipment or the
/// rest. The export lacks what the recipe itself says, so this goes by what
/// the game's own have.
fn crafting_tab(made: &ItemStackData) -> u32 {
    let name = made.kind.to_str();
    if made.has_component(DataComponentKind::MaxDamage) || made.has_component(DataComponentKind::Equippable) {
        2
    } else if BUILDING_BLOCKS_ITEMS.contains(&made.kind) {
        0
    } else if REDSTONE.contains(&name) {
        1
    } else {
        3
    }
}

/// What the game's own recipes have under redstone and not under building.
const REDSTONE: [&str; 24] = [
    "activator_rail",
    "comparator",
    "daylight_detector",
    "detector_rail",
    "dispenser",
    "dropper",
    "hopper",
    "iron_door",
    "iron_trapdoor",
    "lectern",
    "lever",
    "lightning_rod",
    "note_block",
    "observer",
    "piston",
    "powered_rail",
    "redstone_block",
    "redstone_lamp",
    "redstone_torch",
    "repeater",
    "sticky_piston",
    "target",
    "tnt",
    "tripwire_hook",
];

/// The tab a smelting recipe is under: food, blocks or the rest.
fn smelting_tab(made: &ItemStackData) -> u32 {
    if made.has_component(DataComponentKind::Food) {
        0
    } else if BUILDING_BLOCKS_ITEMS.contains(&made.kind) {
        1
    } else {
        2
    }
}

/// `place_recipe`'s body as 1.20.1 has it, for the native `body`.
pub(super) fn place(body: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::new(body);
    let container = reader.varint().ok()?;
    let name = recipe_table::get()?.name_of(reader.varint().ok()?)?;
    let mut out = vec![container as u8];
    wire::write_utf(&mut out, name);
    out.push(reader.u8().ok()?);
    Some(out)
}

/// The same for `recipe_book_seen_recipe`.
pub(super) fn seen(body: &[u8]) -> Option<Vec<u8>> {
    let place = Reader::new(body).varint().ok()?;
    let mut out = Vec::new();
    wire::write_utf(&mut out, recipe_table::get()?.name_of(place)?);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> RecipeTable {
        recipe_table::for_tests(
            r#"{"categories":[
            {"id":"minecraft:crafting","title":"Crafting","width":116,"height":54,"catalysts":[],
             "recipes":[["minecraft:torch",0,[[95,19,"output",1],[19,1,"input",0],[19,19,"input",2]]]]},
            {"id":"minecraft:furnace","title":"Smelting","width":116,"height":54,"catalysts":[],
             "recipes":[["minecraft:charcoal",0,[[1,1,"input",3],[95,19,"output",0]]]]},
            {"id":"minecraft:anvil","title":"Anvil","width":116,"height":54,"catalysts":[],
             "recipes":[[null,0,[[1,1,"input",3],[95,19,"output",0]]]]}],
            "ingredients":[[["minecraft:charcoal",1]],[["minecraft:torch",4]],
                           [["minecraft:stick",1]],[["minecraft:oak_log",1]]],"drawings":[]}"#,
        )
    }

    fn packet(state: u8, lists: &[&[&str]]) -> Vec<u8> {
        let mut out = vec![state, 1, 0, 0, 0, 0, 0, 0, 1];
        for list in lists {
            out.push(list.len() as u8);
            list.iter().for_each(|name| wire::write_utf(&mut out, name));
        }
        out
    }

    #[test]
    fn the_book_has_what_the_server_unlocked() {
        let (table, mut book) = (table(), RecipeBookState::default());
        let names: [&[&str]; 2] = [
            &["minecraft:torch", "minecraft:charcoal", "gone:recipe"],
            &["minecraft:torch"],
        ];
        let all = unlocked(&mut Reader::new(&packet(0, &names))).unwrap();
        assert!(all.apply(&table, &mut book).is_empty());
        assert_eq!((book.known.len(), book.highlight.len()), (2, 1));
        assert!(book.settings.crafting.open && book.settings.smoker.filtering);
        let torch = &book.known[&table.named("minecraft:torch").unwrap()];
        let RecipeDisplay::Shaped { width, height, .. } = torch.display else {
            panic!("a torch is made in a grid");
        };
        assert_eq!((width, height), (1, 2));
        assert_eq!(torch.crafting_requirements.as_ref().unwrap().len(), 2);

        let less = unlocked(&mut Reader::new(&packet(2, &[&["minecraft:torch"]]))).unwrap();
        less.apply(&table, &mut book);
        assert_eq!(book.known.len(), 1);
        let more = unlocked(&mut Reader::new(&packet(1, &[&["minecraft:torch"]]))).unwrap();
        assert_eq!(more.apply(&table, &mut book).len(), 1);
        assert_eq!(book.known.len(), 2);
    }

    #[test]
    fn only_recipes_with_a_book_are_in_it() {
        let table = table();
        let furnace = entry(&table, table.named("minecraft:charcoal").unwrap()).unwrap();
        assert_eq!(furnace.category, 6);
        assert!(entry(&table, 2).is_none() && entry(&table, 99).is_none());
    }

    #[test]
    fn packets_cut_short_are_refused() {
        let whole = packet(0, &[&["a:b"], &[]]);
        for length in 0..whole.len() {
            assert!(unlocked(&mut Reader::new(&whole[..length])).is_err());
        }
    }
}
