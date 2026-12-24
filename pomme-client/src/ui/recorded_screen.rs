//! Modded container screens as a client export recorded them: their images,
//! text and slots (`screens.json` of the pack, docs/modded/pack-format.md).
//! What a screen draws from its menu's data, like a progress arrow, stays as
//! it was in an idle menu, and its own buttons do nothing.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

use pomme_item::ItemStack;

use super::common::FONT_SIZE;
use super::container::{
    ContainerInput, ContainerResult, DragState, SlotCtx, gesture_result, push_backdrop,
    push_cursor_stack,
};
use crate::player::menu_click::ContainerKind;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::resources::ResourceId;

/// The most slots, images or texts a screen may have.
const MAX_PARTS: usize = 2048;

#[derive(serde::Deserialize)]
struct Row {
    width: f32,
    height: f32,
    #[serde(default)]
    title: String,
    slots: Vec<(f32, f32, i32, bool)>,
    images: Vec<RowImage>,
    texts: Vec<Text>,
}

#[derive(serde::Deserialize)]
struct RowImage {
    texture: String,
    rect: [f32; 4],
    uv: [f32; 4],
}

#[derive(serde::Deserialize)]
struct Text {
    text: String,
    x: f32,
    y: f32,
    color: i32,
}

struct Image {
    /// Its place in [`textures`].
    texture: u16,
    rect: [f32; 4],
    uv: [f32; 4],
}

struct Slot {
    x: f32,
    y: f32,
    /// The player inventory index behind it; `None` for the menu's own.
    inventory: Option<usize>,
    active: bool,
}

pub struct RecordedScreen {
    width: f32,
    height: f32,
    title: String,
    slots: Vec<Slot>,
    images: Vec<Image>,
    texts: Vec<Text>,
}

/// Each menu type has one recording.
impl PartialEq for RecordedScreen {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for RecordedScreen {}

impl RecordedScreen {
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// The slot of the player's own menu that menu slot `index` shows.
    pub fn player_menu_slot(&self, index: usize) -> Option<usize> {
        let inventory = self.slots.get(index)?.inventory?;
        crate::player::inventory::menu_slot_for_inventory_index(inventory.try_into().ok()?)
    }

    /// The menu slot showing the player inventory's `index`.
    pub fn slot_of_inventory(&self, index: usize) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.inventory == Some(index))
    }

    fn new(row: Row, textures: &mut Vec<ResourceId>) -> Option<Self> {
        let finite = |values: &[f32]| values.iter().all(|value| value.is_finite());
        if [row.slots.len(), row.images.len(), row.texts.len()]
            .iter()
            .any(|&count| count > MAX_PARTS)
            || !(1.0..=4096.0).contains(&row.width)
            || !(1.0..=4096.0).contains(&row.height)
        {
            return None;
        }
        let mut images = Vec::new();
        for image in row.images {
            let Some(id) = image
                .texture
                .split_once(':')
                .and_then(|(namespace, path)| ResourceId::from_parts(namespace, path).ok())
            else {
                continue;
            };
            let place = textures.iter().position(|known| *known == id);
            let place = place.unwrap_or_else(|| {
                textures.push(id);
                textures.len() - 1
            });
            if finite(&image.rect) && finite(&image.uv) {
                images.push(Image {
                    texture: u16::try_from(place).ok()?,
                    rect: image.rect,
                    uv: image.uv,
                });
            }
        }
        Some(Self {
            width: row.width,
            height: row.height,
            title: row.title,
            slots: row
                .slots
                .into_iter()
                .map(|(x, y, inventory, active)| Slot {
                    x,
                    y,
                    inventory: usize::try_from(inventory).ok(),
                    active,
                })
                .collect(),
            images,
            texts: row.texts,
        })
    }
}

#[derive(Default)]
struct Screens {
    by_menu: HashMap<String, RecordedScreen>,
    textures: Vec<ResourceId>,
}

impl Screens {
    fn new(rows: std::collections::BTreeMap<String, serde_json::Value>) -> Self {
        let mut all = Self::default();
        for (name, row) in rows {
            // A screen that failed to record has an empty or partial row.
            let screen = serde_json::from_value(row)
                .ok()
                .and_then(|row| RecordedScreen::new(row, &mut all.textures));
            match screen {
                Some(screen) => {
                    all.by_menu.insert(name, screen);
                }
                None => tracing::warn!("Recorded screen {name} is unusable"),
            }
        }
        all
    }
}

fn screens() -> &'static Screens {
    static ALL: LazyLock<Screens> = LazyLock::new(|| {
        pomme_modpack::active()
            .and_then(|pack| pack.optional_table("screens"))
            .map(Screens::new)
            .unwrap_or_default()
    });
    &ALL
}

/// The recording of the menu type `name`, `mod:menu`.
pub fn of_menu(name: &str) -> Option<&'static RecordedScreen> {
    screens().by_menu.get(name)
}

/// The images the screens draw, by the index their sprites carry.
pub fn textures() -> &'static [ResourceId] {
    &screens().textures
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    elements: &mut Vec<MenuElement>,
    screen_w: f32,
    screen_h: f32,
    cursor: (f32, f32),
    input: &ContainerInput,
    screen: &'static RecordedScreen,
    slots: &[ItemStack],
    title: &str,
    cursor_item: &ItemStack,
    drag: &mut Option<DragState>,
    last_click: &mut Option<(u16, Instant)>,
    gs: f32,
) -> ContainerResult {
    let kind = ContainerKind::Recorded(screen);
    let panel = push_backdrop(
        elements,
        screen_w,
        screen_h,
        gs,
        screen.width,
        screen.height,
    );
    for image in &screen.images {
        let [x, y, w, h] = panel.rect(image.rect);
        elements.push(MenuElement::SubImage {
            x,
            y,
            w,
            h,
            sprite: SpriteId::Recorded(image.texture),
            src_rect: image.uv,
            tint: [1.0; 4],
        });
    }
    for text in &screen.texts {
        let [x, y, _, _] = panel.rect([text.x, text.y, 0.0, 0.0]);
        let shown = match text.text.as_str() {
            recorded if !screen.title.is_empty() && recorded == screen.title => title,
            "Inventory" => crate::lang::translate("container.inventory").unwrap_or("Inventory"),
            recorded => recorded,
        };
        // As vanilla's `Font.adjustColor`, no alpha means opaque.
        let color = text.color as u32;
        let color = if color & 0xFC00_0000 == 0 {
            color | 0xFF00_0000
        } else {
            color
        };
        elements.push(MenuElement::TextFlat {
            x,
            y,
            text: shown.into(),
            scale: FONT_SIZE * panel.scale,
            color: crate::ui::text::argb32(color),
        });
    }

    let mut ctx = SlotCtx::new(elements, &panel, cursor, kind, slots, cursor_item, drag);
    for (num, slot) in screen.slots.iter().enumerate() {
        let (true, Ok(num)) = (slot.active, u16::try_from(num)) else {
            continue;
        };
        let item = slots.get(usize::from(num)).unwrap_or(&ItemStack::Empty);
        ctx.slot(slot.x, slot.y, item, None, num);
    }
    let (hovered, shown_cursor) = ctx.finish(cursor_item);
    push_cursor_stack(elements, cursor, panel.scale, &shown_cursor);
    gesture_result(
        input,
        hovered,
        &panel,
        cursor,
        kind,
        slots,
        cursor_item,
        drag,
        last_click,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_maps_its_inventory_slots() {
        let rows = serde_json::from_str(
            r#"{"mod:press":{"width":176,"height":166,"title":"Press",
              "slots":[[44,20,-1,true],[8,84,9,true],[8,142,0,true]],
              "images":[{"texture":"mod:textures/gui/press.png","rect":[0,0,176,166],"uv":[0,0,0.6875,0.6484]},
                        {"texture":"mod:textures/gui/press.png","rect":[9,9,4,4],"uv":[0.7,0,0.8,0.1]}],
              "texts":[{"text":"Press","x":8,"y":6,"color":4210752,"shadow":false}]},
             "mod:broken":{"width":176}}"#,
        )
        .unwrap();
        let screens = Screens::new(rows);
        assert_eq!((screens.by_menu.len(), screens.textures.len()), (1, 1));
        let press = &screens.by_menu["mod:press"];
        assert_eq!(press.slot_count(), 3);
        assert_eq!(
            [0, 1, 2, 3].map(|i| press.player_menu_slot(i)),
            [None, Some(9), Some(36), None]
        );
        assert_eq!(press.slot_of_inventory(0), Some(2));
    }
}
