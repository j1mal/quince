//! Pictures in a menu's empty slots for what goes in them, by the slot, from
//! `empty_slots` in the mods' data files: a recording lacks them. Several take
//! turns, as in the game's `CyclingSlotBackground`.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use pomme_item::ItemStack;

use super::{RecordedScreen, View, of_menu, place_of};
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::resources::ResourceId;

type Hints = HashMap<String, HashMap<usize, Vec<String>>>;

static HINTS: LazyLock<Hints> = LazyLock::new(|| {
    let files = crate::ui::pack_tooltips::sections::<Hints>("empty_slots");
    files.flatten().collect()
});

/// What a trading post shows beside its search box.
static SEARCH_ICON: LazyLock<Option<ResourceId>> = LazyLock::new(|| {
    let mut files = crate::ui::pack_tooltips::sections::<String>("search_icon");
    files.find_map(|name| file(&name))
});

pub fn search_icon() -> Option<SpriteId> {
    place_of(&SEARCH_ICON.as_ref()?.to_string()).map(SpriteId::Recorded)
}

/// What a picture is shown for, and how long it then takes to come, in ticks.
const TURN: f32 = 30.0;
const FADE: f32 = 4.0;

fn file(name: &str) -> Option<ResourceId> {
    let (namespace, path) = name.split_once(':')?;
    ResourceId::from_parts(namespace, &format!("textures/{path}.png")).ok()
}

pub(super) fn textures() -> Vec<ResourceId> {
    let names = HINTS.values().flat_map(HashMap::values).flatten();
    let own = SEARCH_ICON.clone();
    names.filter_map(|name| file(name)).chain(own).collect()
}

/// The hint of an empty slot of the game's own that 1.20.1 doesn't have yet:
/// none with a pack.
pub fn new_hint(sprite: SpriteId) -> Option<SpriteId> {
    pomme_modpack::active().is_none().then_some(sprite)
}

/// Which of `count` pictures is there after `open`, and how far it has come.
fn turn(count: usize, open: Duration) -> (usize, f32) {
    let ticks = open.as_secs_f32() * 20.0;
    if count < 2 || ticks < TURN {
        return (0, 1.0);
    }
    let at = (ticks / TURN) as usize % count;
    (at, ((ticks % TURN) / FADE).min(1.0))
}

impl View<'_> {
    pub(super) fn empty_slots(
        &mut self,
        shown: &RecordedScreen,
        slots: &[ItemStack],
        open: Duration,
    ) {
        let mut menus = HINTS.iter();
        let own = menus.find(|(menu, _)| of_menu(menu).is_some_and(|known| known == self.screen));
        for (&num, names) in own.into_iter().flat_map(|(_, hints)| hints) {
            let empty = slots.get(num).is_none_or(ItemStack::is_empty);
            let Some(slot) = shown.slots.get(num).filter(|slot| empty && slot.active) else {
                continue;
            };
            let mut draw = |name: &String, alpha| {
                let place = file(name).and_then(|file| place_of(&file.to_string()));
                if let Some(place) = place.filter(|_| alpha > 0.0) {
                    let rect = [slot.x, slot.y, 16.0, 16.0];
                    let sprite = SpriteId::Recorded(place);
                    self.panel.faded_image(self.elements, sprite, rect, alpha);
                }
            };
            let (at, come) = turn(names.len(), open);
            if let Some(name) = names.get(at) {
                let before = (at + names.len() - 1) % names.len();
                draw(&names[before], if come < 1.0 { 1.0 - come } else { 0.0 });
                draw(name, come);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_take_turns() {
        let after = |ticks: u32| turn(3, Duration::from_millis(50) * ticks);
        assert_eq!(after(29), (0, 1.0));
        assert_eq!(after(32), (1, 0.5));
        assert_eq!(after(50), (1, 1.0));
        assert_eq!(after(95).0, 0);
        assert_eq!(turn(1, Duration::from_secs(9)), (0, 1.0));
        assert_eq!(turn(0, Duration::from_secs(9)), (0, 1.0));
    }

    #[test]
    fn every_hint_has_a_file() {
        for (name, json) in crate::compat::FILES {
            let mut all: serde_json::Value = serde_json::from_str(json).unwrap();
            let hints: Option<Hints> = serde_json::from_value(all["empty_slots"].take()).unwrap();
            let hints = hints.unwrap_or_default();
            let mut names = hints.values().flat_map(HashMap::values).flatten();
            assert!(names.all(|hint| file(hint).is_some()), "{name}");
        }
    }
}
