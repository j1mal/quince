//! Modded container screens as a client export recorded them: their images,
//! text and slots (`screens.json` of the pack, docs/modded/pack-format.md).
//! What a screen draws from its menu's numbers, like a progress arrow, is a
//! [`Bar`]; its own buttons do nothing.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

use parking_lot::Mutex;
use pomme_item::ItemStack;

use super::common::{FONT_SIZE, SLOT_STRIDE};
use super::container::{
    ContainerInput, ContainerResult, DragState, SlotCtx, gesture_result, push_backdrop,
    push_cursor_stack,
};
use crate::player::menu_click::ContainerKind;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::resources::{ResourceId, resource_id};

/// What a plain screen is cut from.
const CHEST: ResourceId = resource_id!("minecraft:textures/gui/container/generic_54.png");

/// The largest menu given a plain screen.
const MAX_PLAIN_SLOTS: usize = 512;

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
    #[serde(default)]
    bars: Vec<RowBar>,
    texts: Vec<Text>,
}

/// Edges are left, top, right and bottom, on the screen and then in the
/// texture.
#[derive(serde::Deserialize)]
struct RowBar {
    texture: String,
    value: usize,
    empty: Option<[f32; 8]>,
    full: [f32; 8],
    max: Option<usize>,
    of: Option<f32>,
    #[serde(default)]
    idle: bool,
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

/// An image that follows one of the menu's numbers.
struct Bar {
    texture: u16,
    /// The number it follows; most show nothing while that is 0.
    value: usize,
    /// Its edges with nothing and with all of it shown. The same for a light
    /// that is only on or off.
    empty: [f32; 8],
    full: [f32; 8],
    max: Max,
    /// Shows at 0 too.
    idle: bool,
}

/// What fills a bar.
enum Max {
    Number(usize),
    Constant(f32),
}

impl Bar {
    fn new(row: &RowBar, texture: u16) -> Option<Self> {
        let empty = row.empty.unwrap_or(row.full);
        let max = match (row.max, row.of) {
            (Some(number), _) => Max::Number(number),
            (None, Some(of)) if of >= 1.0 => Max::Constant(of),
            (None, None) => Max::Constant(1.0),
            _ => return None,
        };
        let sound = |edges: [f32; 8]| edges.iter().all(|edge| edge.abs() <= 4096.0);
        (sound(empty) && sound(row.full)).then_some(Self {
            texture,
            value: row.value,
            empty,
            full: row.full,
            max,
            idle: row.idle,
        })
    }

    /// Its edges now, a whole number of pixels from empty as the mods count.
    fn edges(&self, numbers: &[i16]) -> Option<[f32; 8]> {
        let number = |at: usize| numbers.get(at).map(|&number| f32::from(number));
        let value = number(self.value).filter(|&value| self.idle || value != 0.0)?;
        let part = match self.max {
            _ if value == 0.0 => 0.0,
            Max::Number(at) => (value / number(at).filter(|&max| max != 0.0)?).min(1.0),
            Max::Constant(of) => value / of,
        };
        let mut edges = self.empty;
        for side in 0..4 {
            let way = self.full[side] - self.empty[side];
            if way != 0.0 {
                let moved = (way * part).trunc();
                edges[side] += moved;
                let along = self.full[side + 4] - self.empty[side + 4];
                edges[side + 4] += along * moved / way;
            }
        }
        (edges[2] > edges[0] && edges[3] > edges[1]).then_some(edges)
    }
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
    bars: Vec<Bar>,
    texts: Vec<Text>,
    /// Made up by [`plain`], not recorded.
    plain: bool,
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
        if [
            row.slots.len(),
            row.images.len(),
            row.bars.len(),
            row.texts.len(),
        ]
        .iter()
        .any(|&count| count > MAX_PARTS)
            || !(1.0..=4096.0).contains(&row.width)
            || !(1.0..=4096.0).contains(&row.height)
        {
            return None;
        }
        let mut place = |name: &str| {
            let (namespace, path) = name.split_once(':')?;
            let id = ResourceId::from_parts(namespace, path).ok()?;
            let place = textures.iter().position(|known| *known == id);
            let place = place.unwrap_or_else(|| {
                textures.push(id);
                textures.len() - 1
            });
            u16::try_from(place).ok()
        };
        let bars = row.bars.iter();
        let bars = bars.filter_map(|bar| Bar::new(bar, place(&bar.texture)?));
        let bars = bars.collect();
        let mut images = Vec::new();
        for image in row.images {
            let Some(texture) = place(&image.texture) else {
                continue;
            };
            if finite(&image.rect) && finite(&image.uv) {
                images.push(Image {
                    texture,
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
            bars,
            texts: row.texts,
            plain: false,
        })
    }

    /// The screen this one becomes for a menu of `slots`, if it is a plain
    /// one of another size.
    pub fn plain_for(&self, slots: usize) -> Option<&'static Self> {
        (self.plain && self.slots.len() != slots)
            .then(|| plain(slots))
            .flatten()
    }

    /// A chest's window with `slots` slots: the menu's own in rows, then the
    /// player's inventory, the order nearly every mod keeps. `texture` is the
    /// place of [`CHEST`] in [`textures`].
    fn plain(slots: usize, texture: u16) -> Self {
        let own = slots.checked_sub(36).unwrap_or(slots);
        let rows = own.div_ceil(9);
        let below = 17.0 + rows as f32 * SLOT_STRIDE;
        let image = |rect: [f32; 4], [u, v, w, h]: [f32; 4]| Image {
            texture,
            rect,
            uv: [u, v, u + w, v + h].map(|at| at / 256.0),
        };
        let mut images = vec![image([0.0, 0.0, 176.0, 17.0], [0.0, 0.0, 176.0, 17.0])];
        for row in 0..rows {
            let y = 17.0 + row as f32 * SLOT_STRIDE;
            images.push(image([0.0, y, 176.0, 18.0], [0.0, 17.0, 176.0, 18.0]));
        }
        // The last row's missing slots are painted over with the bare window.
        let missing = (rows * 9 - own) as f32 * SLOT_STRIDE;
        if missing > 0.0 {
            images.push(image(
                [169.0 - missing, below - SLOT_STRIDE, missing, SLOT_STRIDE],
                [140.0, 5.0, 2.0, 2.0],
            ));
        }
        images.push(image([0.0, below, 176.0, 96.0], [0.0, 126.0, 176.0, 96.0]));
        let slot = |index: usize, y: f32, inventory| Slot {
            x: 8.0 + (index % 9) as f32 * SLOT_STRIDE,
            y: y + (index / 9) as f32 * SLOT_STRIDE,
            inventory,
            active: true,
        };
        let mut all: Vec<_> = (0..own).map(|i| slot(i, 18.0, None)).collect();
        if slots >= 36 {
            all.extend((0..27).map(|i| slot(i, below + 14.0, Some(i + 9))));
            all.extend((0..9).map(|i| slot(i, below + 72.0, Some(i))));
        }
        let text = |text: &str, y: f32| Text {
            text: text.to_owned(),
            x: 8.0,
            y,
            color: 0x40_4040,
        };
        Self {
            width: 176.0,
            height: below + 97.0,
            title: "Title".to_owned(),
            slots: all,
            images,
            bars: Vec::new(),
            texts: vec![text("Title", 6.0), text("Inventory", below + 3.0)],
            plain: true,
        }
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
            .map(|mut all| {
                all.textures.push(CHEST);
                let others = super::pack_hud::TEXTURES.into_iter();
                all.textures.extend(others.map(ResourceId::literal));
                all
            })
            .unwrap_or_default()
    });
    &ALL
}

/// The recording of the menu type `name`, `mod:menu`.
pub fn of_menu(name: &str) -> Option<&'static RecordedScreen> {
    screens().by_menu.get(name)
}

/// A plain screen for a menu of `slots` that has no recording. Each size is
/// made once and kept.
pub fn plain(slots: usize) -> Option<&'static RecordedScreen> {
    static MADE: LazyLock<Mutex<HashMap<usize, &'static RecordedScreen>>> =
        LazyLock::new(Default::default);
    let place = textures().iter().position(|id| *id == CHEST)?;
    let texture = u16::try_from(place).ok()?;
    if slots > MAX_PLAIN_SLOTS {
        return None;
    }
    let mut made = MADE.lock();
    let screen = made
        .entry(slots)
        .or_insert_with(|| Box::leak(Box::new(RecordedScreen::plain(slots, texture))));
    Some(screen)
}

/// The sprite of an image that is among [`textures`].
pub fn texture(name: &str) -> Option<SpriteId> {
    let mut known = textures().iter();
    let place = known.position(|id| id.to_string() == name)?;
    u16::try_from(place).ok().map(SpriteId::Recorded)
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
    numbers: &[i16],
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
    for bar in &screen.bars {
        let Some([x0, y0, x1, y1, u0, v0, u1, v1]) = bar.edges(numbers) else {
            continue;
        };
        let [x, y, w, h] = panel.rect([x0, y0, x1 - x0, y1 - y0]);
        elements.push(MenuElement::SubImage {
            x,
            y,
            w,
            h,
            sprite: SpriteId::Recorded(bar.texture),
            src_rect: [u0, v0, u1, v1],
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
    fn a_plain_screen_fits_its_menu() {
        let trade = RecordedScreen::plain(37, 0);
        assert_eq!((trade.slot_count(), trade.height), (37, 132.0));
        assert_eq!(trade.slot_of_inventory(9), Some(1));
        assert_eq!(trade.slot_of_inventory(0), Some(28));
        let ship = RecordedScreen::plain(27 + 36, 0);
        assert_eq!(ship.height, 168.0);
        assert_eq!(RecordedScreen::plain(5, 0).slot_of_inventory(0), None);
    }

    #[test]
    fn a_bar_follows_its_number() {
        let row = |json| Bar::new(&serde_json::from_str(json).unwrap(), 0).unwrap();
        // A flame that burns down from the top, out of number 1.
        let flame = row(r#"{"texture":"a:b","value":0,"max":1,
            "empty":[56,50,70,50,0.5,0.5,0.6,0.5],"full":[56,36,70,50,0.5,0.4,0.6,0.5]}"#);
        assert_eq!(flame.edges(&[0, 200]), None);
        assert_eq!(flame.edges(&[100, 0]), None);
        let half = flame.edges(&[100, 200]).unwrap();
        assert_eq!(half[..4], [56.0, 43.0, 70.0, 50.0]);
        assert!((half[5] - 0.45).abs() < 1e-6);
        assert_eq!(flame.edges(&[300, 200]).unwrap()[1], 36.0);
        // An arrow of 24 pixels that is full at 200, recorded at 100.
        let arrow = row(r#"{"texture":"a:b","value":2,"of":100,
            "empty":[79,34,79,51,0.7,0,0.7,0.1],"full":[79,34,91,51,0.7,0,0.75,0.1]}"#);
        assert_eq!(arrow.edges(&[0, 0, 200]).unwrap()[2], 103.0);
        assert_eq!(arrow.edges(&[1]), None);
        // One that is used up as the number grows, and whole at 0.
        let left = row(r#"{"texture":"a:b","value":0,"of":20,"idle":true,
            "empty":[0,0,40,9,0,0,0.4,0.1],"full":[0,0,0,9,0,0,0,0.1]}"#);
        assert_eq!(left.edges(&[0]).unwrap()[2], 40.0);
        assert_eq!(left.edges(&[5]).unwrap()[2], 30.0);
        assert_eq!(left.edges(&[20]), None);
        // A light.
        let light = row(r#"{"texture":"a:b","value":0,"full":[1,2,3,4,0,0,1,1]}"#);
        assert_eq!(light.edges(&[1]).unwrap()[..4], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(light.edges(&[0]), None);
    }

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
