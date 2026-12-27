//! The lists of ingredients an export cut short. Its writer kept the first
//! [`CAP`] of a slot's choices, and a big pack has more kinds of planks. Such
//! a list is nearly always one of the server's item tags, which has them all.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use pomme_registry::Registry;
use pomme_registry::builtin::ItemKind;

use super::{Ingredient, RecipeTable, Role};
use crate::recipe::ItemTags;

/// How many choices the exporter used to keep.
pub(super) const CAP: usize = 64;

#[derive(Default)]
struct Known {
    tags: ItemTags,
    rest: Option<Arc<Rest>>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

/// The server's item tags, for the lists that were cut.
pub fn learn_tags(tags: &ItemTags) {
    if pomme_modpack::active().is_some() {
        let tags = tags.clone();
        *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Known { tags, rest: None });
    }
}

/// What the export left out.
#[derive(Default)]
pub(super) struct Rest {
    /// The items missing from a list, by its number.
    more: HashMap<u32, Vec<ItemKind>>,
    /// The recipes those items go into, as `RecipeTable::used_by`.
    used_by: HashMap<ItemKind, Vec<u32>>,
}

/// What `table` lacks by the tags the server sent last.
pub(super) fn rest(table: &RecipeTable) -> Arc<Rest> {
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(known) = known.as_mut() else {
        return Arc::default();
    };
    let tags = &known.tags;
    let rest = known
        .rest
        .get_or_insert_with(|| Arc::new(Rest::new(table, tags)));
    Arc::clone(rest)
}

impl Rest {
    pub(super) fn new(table: &RecipeTable, tags: &ItemTags) -> Self {
        let mut rest = Self::default();
        for &list in &table.capped {
            let more = missing(table.ingredients.get(list as usize), tags);
            if !more.is_empty() {
                rest.more.insert(list, more);
            }
        }
        for (place, &(category, index)) in table.places.iter().enumerate() {
            let recipe = &table.categories[category as usize].recipes[index as usize];
            for slot in &recipe.slots {
                if !matches!(slot.role, Role::Input | Role::Catalyst) {
                    continue;
                }
                for &kind in rest.more.get(&slot.ingredients).into_iter().flatten() {
                    let places = rest.used_by.entry(kind).or_default();
                    if places.last() != Some(&(place as u32)) {
                        places.push(place as u32);
                    }
                }
            }
        }
        rest
    }

    pub(super) fn more(&self, list: u32) -> &[ItemKind] {
        self.more.get(&list).map_or(&[], Vec::as_slice)
    }

    pub(super) fn used_by(&self, kind: ItemKind) -> &[u32] {
        self.used_by.get(&kind).map_or(&[], Vec::as_slice)
    }
}

/// What the smallest tag that has all of `list` has besides. A list with
/// something in it that is more than an item, such as a potion, is no tag.
fn missing(list: Option<&Vec<Ingredient>>, tags: &ItemTags) -> Vec<ItemKind> {
    let mut kinds = HashSet::new();
    for option in list.into_iter().flatten() {
        match option {
            Ingredient::Item { stack, tag: None } => kinds.insert(stack.kind.to_u32()),
            _ => return Vec::new(),
        };
    }
    if kinds.len() < 2 {
        return Vec::new();
    }
    let whole = tags
        .iter()
        .filter(|(_, items)| kinds.is_subset(items))
        .min_by_key(|(name, items)| (items.len(), *name));
    let mut more: Vec<u32> = whole
        .into_iter()
        .flat_map(|(_, items)| items.difference(&kinds).copied())
        .collect();
    more.sort_unstable();
    more.into_iter().filter_map(ItemKind::from_u32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table recipe out of a list of `planks`, cut or not.
    fn table(planks: &[ItemKind], cut: bool) -> RecipeTable {
        let names: Vec<_> = planks.iter().map(|k| format!("[\"{k}\",1]")).collect();
        let raw = format!(
            r#"{{"categories":[{{"id":"minecraft:crafting","title":"Crafting","width":116,
                "height":54,"catalysts":[],
                "recipes":[["t",0,[[95,19,"output",1],[1,1,"input",0],[19,1,"input",0]]]]}}],
                "ingredients":[[{}],[["minecraft:crafting_table",1]]],"drawings":[]}}"#,
            names.join(",")
        );
        let mut table = RecipeTable::new(serde_json::from_str(&raw).unwrap(), [].into_iter());
        assert!(table.capped.is_empty());
        table.capped.extend(cut.then_some(0));
        table
    }

    fn tags() -> ItemTags {
        use ItemKind::{BirchPlanks, CherryPlanks, Dirt, OakPlanks};
        let ids = |kinds: &[ItemKind]| kinds.iter().map(|k| k.to_u32()).collect::<Vec<_>>();
        ItemTags::from_entries([
            (
                "all".into(),
                ids(&[OakPlanks, BirchPlanks, CherryPlanks, Dirt]),
            ),
            (
                "planks".into(),
                ids(&[OakPlanks, BirchPlanks, CherryPlanks]),
            ),
            ("oak".into(), ids(&[OakPlanks])),
        ])
    }

    #[test]
    fn a_cut_list_takes_the_rest_from_the_smallest_tag_with_all_of_it() {
        let table = table(&[ItemKind::OakPlanks, ItemKind::BirchPlanks], true);
        let rest = Rest::new(&table, &tags());
        assert_eq!(rest.more(0), [ItemKind::CherryPlanks]);
        assert_eq!(rest.used_by(ItemKind::CherryPlanks), [0]);
        assert!(rest.used_by(ItemKind::Dirt).is_empty());
        assert!(rest.more(9).is_empty());
    }

    #[test]
    fn a_whole_list_or_one_that_is_no_tag_stays() {
        let whole = table(&[ItemKind::OakPlanks, ItemKind::BirchPlanks], false);
        assert!(Rest::new(&whole, &tags()).more(0).is_empty());
        let odd = table(&[ItemKind::OakPlanks, ItemKind::Stick], true);
        assert!(Rest::new(&odd, &tags()).more(0).is_empty());
    }
}
