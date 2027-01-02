//! Modded container screens as a client export recorded them: their images,
//! text and slots (`screens.json` of the pack, docs/modded/pack-format.md).
//! What a screen draws from its menu's numbers, like a progress arrow, is a
//! [`Bar`]. Its buttons send what the exporter overheard ([`press`]), and what
//! they change is another of its looks ([`state`]).

mod amend;
mod choices;
mod compass;
mod eyes;
mod hints;
pub mod links;
mod offers;
mod press;
mod scroll;
mod signs;
pub mod sorting;
mod state;
mod stations;
pub mod stock;
mod tools;
mod upgrades;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;
use std::time::Instant;

use parking_lot::Mutex;
use pomme_item::ItemStack;

pub use self::eyes::State as SlotEyes;
pub use self::hints::{new_hint, search_icon};
pub use self::offers::Kind as OfferList;
use self::press::{Fill, Message};
pub use self::state::{Below, Fact, Place, State};
pub use self::stations::State as Station;
pub use self::tools::State as ChoiceTools;
pub use self::upgrades::State as UpgradePanel;
use super::common::{self, FONT_SIZE, SLOT_SIZE, SLOT_STRIDE};
use super::container::{
    ContainerInput, ContainerResult, DragState, Panel, SlotCtx, gesture_result, push_backdrop,
    push_cursor_stack,
};
use super::text::TextSpan;
use super::text_edit::{SystemClipboard, TextFieldState, TextInputEvent};
use crate::net::registry_holder::RegistryHolder;
use crate::player::menu_click::ContainerKind;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId, TooltipLine};
use crate::resources::{ResourceId, resource_id};

/// What a plain screen is cut from.
const CHEST: ResourceId = resource_id!("minecraft:textures/gui/container/generic_54.png");

/// The largest menu given a plain screen.
const MAX_PLAIN_SLOTS: usize = 512;

/// The most slots, images or texts a screen may have.
const MAX_PARTS: usize = 2048;
/// And looks, or sizes.
const MAX_LOOKS: usize = 64;

#[derive(serde::Deserialize, Clone)]
struct Row {
    width: f32,
    height: f32,
    #[serde(default)]
    title: String,
    /// Left out of a look with the first one's.
    #[serde(default)]
    slots: Vec<(f32, f32, i32, bool)>,
    images: Vec<RowImage>,
    #[serde(default)]
    bars: Vec<RowBar>,
    #[serde(skip)]
    signs: Vec<signs::Row>,
    #[serde(skip)]
    compass: Option<compass::Compass>,
    #[serde(skip)]
    counts: Vec<signs::Count>,
    texts: Vec<Text>,
    #[serde(default)]
    buttons: Vec<Button<RowImage>>,
    #[serde(default)]
    looks: Vec<serde_json::Value>,
    #[serde(default)]
    when: HashMap<String, String>,
    #[serde(default)]
    filled: Vec<usize>,
    /// Where the block keeps the items of its ghosts.
    ghosts: Option<String>,
    /// How many ghosts come before the list's first.
    #[serde(default)]
    ghosts_from: usize,
    scroll: Option<scroll::Row>,
    choices: Option<choices::Row>,
    #[serde(default)]
    sizes: Vec<serde_json::Value>,
}

/// How much of the cursor's stack is then shown.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Ghost {
    One,
    Whole,
}

/// Something to press.
#[derive(serde::Deserialize, Clone)]
struct Button<I> {
    rect: [f32; 4],
    #[serde(default)]
    tips: Vec<String>,
    /// Drawn while it is pointed at.
    #[serde(default = "Vec::new")]
    hover: Vec<I>,
    #[serde(default)]
    send: Vec<Message>,
    /// Sent instead with an item on the cursor.
    put: Option<Vec<Message>>,
    /// The cursor's item is shown in it from then on.
    ghost: Option<Ghost>,
    /// It is this slot, while empty.
    slot: Option<usize>,
    #[serde(default)]
    closes: bool,
    /// The look it leads to.
    to: Option<usize>,
}

/// Edges are left, top, right and bottom, on the screen and then in the
/// texture.
#[derive(Clone, serde::Deserialize)]
struct RowBar {
    texture: String,
    value: usize,
    empty: Option<[f32; 8]>,
    full: [f32; 8],
    max: Option<usize>,
    of: Option<f32>,
    #[serde(default)]
    idle: bool,
    /// Shows while this bit of the number is set, and nothing else counts.
    bit: Option<u32>,
}

#[derive(serde::Deserialize, Clone)]
struct RowImage {
    texture: String,
    rect: [f32; 4],
    uv: [f32; 4],
}

#[derive(serde::Deserialize, Clone, Default)]
struct Text {
    text: String,
    x: f32,
    y: f32,
    color: i32,
    /// The fact whose value it is, and whether its middle stays in place.
    fact: Option<String>,
    #[serde(default)]
    centred: bool,
    /// Or its right end.
    #[serde(default)]
    right: bool,
    /// What is around the value, which goes where `{}` is.
    says: Option<String>,
    #[serde(default)]
    shadow: bool,
    #[serde(skip)]
    name: Option<amend::Name>,
    #[serde(skip)]
    italic: bool,
}

impl Text {
    /// What it says when its fact is `value`.
    fn said<'a>(&self, value: &'a str) -> Cow<'a, str> {
        match &self.says {
            Some(says) => says.replace("{}", value).into(),
            None => value.into(),
        }
    }
}

#[derive(Clone)]
struct Image {
    /// Its place in [`textures`].
    texture: u16,
    rect: [f32; 4],
    uv: [f32; 4],
}

impl Image {
    fn new(row: RowImage, place: &mut dyn FnMut(&str) -> Option<u16>) -> Option<Self> {
        let finite = |values: [f32; 4]| values.iter().all(|value| value.is_finite());
        (finite(row.rect) && finite(row.uv)).then_some(Self {
            texture: place(&row.texture)?,
            rect: row.rect,
            uv: row.uv,
        })
    }

    /// Whether it is that part of that texture.
    fn is(&self, (texture, uv): &(u16, [f32; 4])) -> bool {
        self.texture == *texture && self.uv.iter().zip(uv).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    fn moved(&self, x: f32, y: f32) -> Self {
        let mut moved = self.clone();
        moved.rect[0] += x;
        moved.rect[1] += y;
        moved
    }

    fn push(&self, elements: &mut Vec<MenuElement>, panel: &Panel) {
        let [x, y, w, h] = panel.rect(self.rect);
        elements.push(MenuElement::SubImage {
            x,
            y,
            w,
            h,
            sprite: SpriteId::Recorded(self.texture),
            src_rect: self.uv,
            tint: [1.0; 4],
        });
    }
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
    bit: Option<u32>,
}

impl Row {
    /// The recorder changes one number at a time, bit by bit. A number that
    /// others are divided by then looks like lights, and so does one of two
    /// whose division it didn't find: pictures as large as the result.
    fn misread(&self, bar: &RowBar) -> bool {
        const AROUND: f32 = 32.0;
        let outside = |[left, top, right, bottom, ..]: [f32; 8]| {
            left.min(top) < -AROUND || right > self.width + AROUND || bottom > self.height + AROUND
        };
        let of_number = |other: &&RowBar| other.bit.is_some() && other.value == bar.value;
        bar.bit.is_some()
            && (self.bars.iter().any(|other| other.max == Some(bar.value))
                || self
                    .bars
                    .iter()
                    .filter(of_number)
                    .any(|other| outside(other.full)))
    }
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
            bit: row.bit,
        })
    }

    /// Its edges now, a whole number of pixels from empty as the mods count.
    fn edges(&self, numbers: &[i16]) -> Option<[f32; 8]> {
        if let Some(bit) = self.bit {
            let set = i32::from(*numbers.get(self.value)?) >> bit.min(31) & 1;
            return (set != 0).then_some(self.full);
        }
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

#[derive(Clone)]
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
    signs: Vec<signs::Sign>,
    compass: Option<compass::Compass>,
    counts: Vec<signs::Count>,
    texts: Vec<Text>,
    buttons: Vec<Button<Image>>,
    /// How else it can look, each a whole screen with the same slots.
    looks: Vec<RecordedScreen>,
    /// What tells the looks apart, and what each has for that.
    telling: Vec<Fact>,
    /// The facts its texts show.
    said: Vec<(String, Fact)>,
    when: Vec<String>,
    /// The slots that count as filled, for [`Fact::Filled`].
    filled: Vec<usize>,
    /// The path to the list of its ghosts in the block entity's tag.
    ghosts: Option<Vec<String>>,
    ghosts_from: usize,
    scroll: Option<scroll::Scroll>,
    choices: Option<choices::Choices>,
    /// The same menu with other numbers of slots.
    sizes: Vec<RecordedScreen>,
}

/// Each menu type has one recording.
impl PartialEq for RecordedScreen {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for RecordedScreen {}

impl RecordedScreen {
    /// Whether turning the wheel does something here.
    pub fn uses_wheel(&self) -> bool {
        self.scroll.is_some() || self.choices.is_some()
    }

    pub fn slot_x(&self, num: usize) -> Option<f32> {
        self.slots.get(num).map(|slot| slot.x)
    }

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

    /// The player inventory's index that menu slot `index` shows.
    pub fn inventory_of(&self, index: usize) -> Option<usize> {
        self.slots.get(index)?.inventory
    }

    /// The menu slot showing the player inventory's `index`.
    pub fn slot_of_inventory(&self, index: usize) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.inventory == Some(index))
    }

    fn new(row: Row, textures: &mut Vec<ResourceId>) -> Option<Self> {
        let Row { looks, sizes, .. } = &row;
        if looks.len() > MAX_LOOKS || sizes.len() > MAX_LOOKS {
            return None;
        }
        // One that can't be read is a copy of the first, to keep the numbers.
        let read = |rows: &[serde_json::Value]| -> Vec<Option<Row>> {
            let rows = rows.iter();
            rows.map(|row| serde_json::from_value(row.clone()).ok())
                .collect()
        };
        let (looks, sizes) = (read(looks), read(sizes));
        let mut names: Vec<String> = row.when.keys().cloned().collect();
        names.sort_unstable();
        let mut screen = Self::one(row, &names, textures)?;
        for look in looks {
            let mut look = Self::one(look?, &names, textures)?;
            if look.slots.is_empty() {
                look.slots.clone_from(&screen.slots);
            }
            if look.slots.len() != screen.slots.len() {
                return None;
            }
            screen.looks.push(look);
        }
        for size in sizes.into_iter().flatten() {
            screen.sizes.extend(Self::new(size, textures));
        }
        screen.telling = names.iter().filter_map(|name| Fact::parse(name)).collect();
        if screen.telling.len() != names.len() {
            screen.telling.clear();
        }
        let looks = std::iter::once(&screen).chain(&screen.looks);
        let said = looks.flat_map(|look| look.texts.iter().filter_map(|text| text.fact.as_deref()));
        let said = said.chain(screen.signs.iter().map(signs::Sign::fact));
        let said = said.chain(screen.compass.iter().flat_map(compass::Compass::facts));
        let said: std::collections::BTreeSet<&str> = said.collect();
        let said = said.into_iter();
        let said = said.filter_map(|name| Some((name.to_owned(), Fact::parse(name)?)));
        screen.said = said.collect();
        Some(screen)
    }

    /// One look, or size, by itself.
    fn one(row: Row, names: &[String], textures: &mut Vec<ResourceId>) -> Option<Self> {
        if [
            row.slots.len(),
            row.images.len(),
            row.bars.len(),
            row.texts.len(),
            row.buttons.len(),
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
        let bars = row.bars.iter().filter(|bar| !row.misread(bar));
        let bars = bars.filter_map(|bar| Bar::new(bar, place(&bar.texture)?));
        let bars = bars.collect();
        let signs = row.signs.into_iter();
        let signs = signs.filter_map(|sign| signs::Sign::new(sign, &mut place));
        let signs = signs.collect();
        let mut read = |images: Vec<RowImage>| -> Vec<Image> {
            let images = images.into_iter();
            images
                .filter_map(|image| Image::new(image, &mut place))
                .collect()
        };
        let images = read(row.images);
        let mut buttons = Vec::new();
        for button in row.buttons {
            if button.rect.iter().all(|edge| edge.abs() <= 4096.0) {
                buttons.push(Button {
                    rect: button.rect,
                    tips: button.tips,
                    hover: read(button.hover),
                    send: button.send,
                    put: button.put,
                    ghost: button.ghost,
                    slot: button.slot,
                    closes: button.closes,
                    to: button.to,
                });
            }
        }
        let ghosts = row.ghosts.as_deref();
        let ghosts = ghosts.and_then(|path| path.strip_prefix("tag."));
        let when = |name: &String| row.when.get(name).cloned().unwrap_or_default();
        let when = names.iter().map(when).collect();
        let scroll = row.scroll.and_then(|row| scroll::Scroll::new(row, &images));
        let choices = row.choices;
        let choices = choices.and_then(|row| choices::Choices::new(row, &mut place));
        let slot = |(x, y, inventory, active): (f32, f32, i32, bool)| Slot {
            x,
            y,
            inventory: usize::try_from(inventory).ok(),
            active,
        };
        Some(Self {
            width: row.width,
            height: row.height,
            title: row.title,
            slots: row.slots.into_iter().map(slot).collect(),
            images,
            bars,
            signs,
            compass: row.compass.filter(compass::Compass::is_readable),
            counts: row.counts,
            texts: row.texts,
            buttons,
            looks: Vec::new(),
            telling: Vec::new(),
            said: Vec::new(),
            when,
            filled: row.filled,
            ghosts: ghosts.map(|path| path.split('.').map(str::to_owned).collect()),
            ghosts_from: row.ghosts_from,
            scroll,
            choices,
            sizes: Vec::new(),
        })
    }

    /// The screen for this menu with `slots` slots, if that is another: one
    /// recorded for that many, or a plain one.
    pub fn sized_for(&'static self, slots: usize) -> Option<&'static Self> {
        if self.slots.len() == slots {
            return None;
        }
        let size = self.sizes.iter().find(|size| size.slots.len() == slots);
        size.or_else(|| self.shortened(slots))
            .or_else(|| plain(slots))
    }

    /// The smallest recording with more slots, without its last ones, if those
    /// are the menu's own. What the player wears changes how many some have.
    /// Each is made once and kept.
    fn shortened(&'static self, slots: usize) -> Option<&'static Self> {
        type Made = HashMap<(usize, usize), &'static RecordedScreen>;
        static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Default::default);
        let fits = |screen: &&'static Self| {
            let left = screen.slots.get(slots..).unwrap_or_default();
            slots > 0 && !left.is_empty() && left.iter().all(|slot| slot.inventory.is_none())
        };
        let all = std::iter::once(self).chain(&self.sizes);
        let of = all.filter(fits).min_by_key(|screen| screen.slots.len())?;
        // The player's inventory comes before what may be missing.
        of.slot_of_inventory(0).filter(|&at| at < slots)?;
        let mut made = MADE.lock();
        let key = (std::ptr::from_ref(of) as usize, slots);
        Some(made.entry(key).or_insert_with(|| {
            let (kept, left) = of.slots.split_at(slots);
            // What is drawn on a missing slot goes with it, but not the window,
            // unless that is only for such slots.
            let on = |image: &Image| {
                let [x, y, w, h] = image.rect;
                let (x, y) = (x + w / 2.0, y + h / 2.0);
                let near = |slot: &Slot| {
                    (slot.x - 2.0..slot.x + 18.0).contains(&x)
                        && (slot.y - 4.0..slot.y + 18.0).contains(&y)
                };
                w <= SLOT_STRIDE && h <= SLOT_STRIDE && left.iter().any(near)
            };
            Box::leak(Box::new(Self {
                width: of.width,
                height: of.height,
                title: of.title.clone(),
                slots: kept.to_vec(),
                images: of
                    .images
                    .iter()
                    .filter(|image| !on(image))
                    .filter_map(|image| beside(image, of.width, kept, left))
                    .collect(),
                bars: Vec::new(),
                signs: Vec::new(),
                compass: None,
                counts: Vec::new(),
                texts: of.texts.clone(),
                buttons: Vec::new(),
                looks: Vec::new(),
                telling: Vec::new(),
                said: Vec::new(),
                when: Vec::new(),
                filled: Vec::new(),
                ghosts: None,
                ghosts_from: 0,
                scroll: None,
                choices: None,
                sizes: Vec::new(),
            }))
        }))
    }

    /// Whether anything about it follows the world, and whether that takes
    /// the item in hand.
    pub fn follows(&self) -> (bool, bool) {
        let held = |fact: &Fact| matches!(fact, Fact::Held(_));
        let changes = !self.looks.is_empty() || self.ghosts.is_some() || !self.said.is_empty();
        (changes, self.telling.iter().any(held))
    }

    /// A bare menu for a screen that is drawn elsewhere: by slot, the player
    /// inventory index behind it.
    pub fn of_slots(width: f32, height: f32, slots: Vec<Option<usize>>) -> Self {
        let slot = |inventory| Slot {
            x: 0.0,
            y: 0.0,
            inventory,
            active: true,
        };
        Self {
            width,
            height,
            title: String::new(),
            slots: slots.into_iter().map(slot).collect(),
            images: Vec::new(),
            texts: Vec::new(),
            ..Self::plain(0, 0)
        }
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
            ..Text::default()
        };
        Self {
            width: 176.0,
            height: below + 97.0,
            title: "Title".to_owned(),
            slots: all,
            images,
            bars: Vec::new(),
            signs: Vec::new(),
            compass: None,
            counts: Vec::new(),
            texts: vec![text("Title", 6.0), text("Inventory", below + 3.0)],
            buttons: Vec::new(),
            looks: Vec::new(),
            telling: Vec::new(),
            said: Vec::new(),
            when: Vec::new(),
            filled: Vec::new(),
            ghosts: None,
            ghosts_from: 0,
            scroll: None,
            choices: None,
            sizes: Vec::new(),
        }
    }
}

#[derive(Default)]
struct Screens {
    by_menu: HashMap<String, RecordedScreen>,
    textures: Vec<ResourceId>,
}

impl Screens {
    fn new(rows: BTreeMap<String, serde_json::Value>) -> Self {
        let mut all = Self::default();
        for (name, row) in rows {
            // A screen that failed to record has an empty or partial row.
            let row = serde_json::from_value(row).ok();
            let screen = row.and_then(|mut row| {
                amend::amend(&name, &mut row);
                if let Some(row) = amend::in_survival(&name, &mut row) {
                    let creative = RecordedScreen::new(row, &mut all.textures)?;
                    all.by_menu.insert(format!("{name}{CREATIVE}"), creative);
                }
                RecordedScreen::new(row, &mut all.textures)
            });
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
            .map(|pack| {
                let mut rows: BTreeMap<_, _> = pack.optional_table("screens").unwrap_or_default();
                for (name, row) in stations::rows() {
                    rows.entry(name.to_owned()).or_insert(row);
                }
                Screens::new(rows)
            })
            .map(|mut all| {
                all.textures.push(CHEST);
                all.textures.extend(super::pack_hud::textures());
                all.textures.extend(hints::textures());
                let own = offers::textures().into_iter().chain(eyes::textures());
                let own = own.chain(super::boss_frames::textures());
                let own = own.chain(links::textures()).chain(sorting::texture());
                let own = own.chain(super::ldlib_screen::textures());
                let own = own.chain(super::recipe_viewer::textures());
                let own = own.chain(crate::recipe_table::textures());
                let own = own.chain(super::mod_map::icons::texture());
                let own = own
                    .chain(stations::textures())
                    .chain(super::book::textures())
                    .chain(super::advancements::textures());
                for id in own.chain(upgrades::textures()) {
                    if !all.textures.contains(&id) {
                        all.textures.push(id);
                    }
                }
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

/// The same as a player in creative mode sees it, or not.
pub fn of_menu_for(name: &str, creative: bool) -> Option<&'static RecordedScreen> {
    let own = creative.then(|| of_menu(&format!("{name}{CREATIVE}")));
    own.flatten().or_else(|| of_menu(name))
}

/// Ends the name of a screen only creative mode has.
const CREATIVE: &str = " in creative";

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

/// The place of the image `name` in [`textures`], if a recording has it.
fn place_of(name: &str) -> Option<u16> {
    let (namespace, path) = name.split_once(':')?;
    let id = ResourceId::from_parts(namespace, path).ok()?;
    let place = textures().iter().position(|known| *known == id)?;
    u16::try_from(place).ok()
}

/// The pictures of a list's settings.
fn own_pictures(kind: &stock::Kind) -> Vec<(u16, [f32; 4])> {
    let settings = kind.settings.iter().filter_map(|setting| {
        let texture = place_of(&setting.texture)?;
        Some(
            setting
                .faces
                .iter()
                .map(move |face| (texture, setting.uv(face))),
        )
    });
    settings.flatten().collect()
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

/// What a screen needs to know of the game around it, besides its slots.
pub struct Around<'a> {
    pub menu: i32,
    pub player: (uuid::Uuid, &'a str),
    pub registries: &'a RegistryHolder,
    pub tags: &'a crate::recipe::ItemTags,
    pub advanced: bool,
    pub control: bool,
    pub alt: bool,
    pub wheel: f32,
    pub typed: &'a [TextInputEvent],
    pub width: &'a dyn Fn(&str, f32) -> f32,
    pub spans_width: &'a dyn Fn(&[crate::ui::text::TextSpan], f32) -> f32,
    /// How far to the right a recipe book moves the screen.
    pub moved: f32,
    /// Whether the item of that name has a model for an icon, not a picture.
    pub solid: &'a dyn Fn(&str) -> bool,
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    elements: &mut Vec<MenuElement>,
    screen_w: f32,
    screen_h: f32,
    cursor: (f32, f32),
    input: &ContainerInput,
    screen: &'static RecordedScreen,
    state: &mut State,
    around: &Around,
    slots: &[ItemStack],
    numbers: &[i16],
    title: &str,
    cursor_item: &ItemStack,
    drag: &mut Option<DragState>,
    last_click: &mut Option<(u16, Instant)>,
    gs: f32,
) -> ContainerResult {
    let kind = ContainerKind::Recorded(screen);
    let shown = state.shown(screen);
    let mut panel = push_backdrop(elements, screen_w, screen_h, gs, shown.width, shown.height);
    panel.ox += around.moved * panel.scale;
    let mut view = View {
        elements,
        panel: &panel,
        cursor,
        input,
        around,
        cursor_item,
        screen,
        numbers,
        title,
        used: false,
        pointer: false,
        tooltip: None,
    };

    state.offers.read(slots);
    let made = view.list_of_choices(state, slots);
    match (&screen.choices, made.len()) {
        (Some(choices), 1..) => {
            let layout = choices.layout(made.len());
            view.images(&layout.images, None, slots);
            view.texts(&layout.texts, state);
        }
        _ => {
            let scroll = screen.scroll.as_ref();
            // A setting's picture is drawn as the setting is now.
            let own = state.list.map(|(kind, _)| own_pictures(kind));
            let mut own = own.unwrap_or_default();
            own.extend(state.eyes.pictures());
            let kept: Vec<Image>;
            let images = match own.is_empty() {
                true => &shown.images,
                false => {
                    let images = shown.images.iter();
                    let images = images.filter(|image| !own.iter().any(|own| image.is(own)));
                    kept = images.cloned().collect();
                    &kept
                }
            };
            view.images(images, scroll.map(|scroll| (scroll, state.scroll)), slots);
            view.texts(&shown.texts, state);
        }
    }
    match state.offers.list {
        Some(list) => view.offers(state, list, slots),
        None => view.bars(),
    }
    view.signs(state);
    view.counts();
    view.compass(state);
    view.empty_slots(shown, slots, state.opened.elapsed());
    state.preview = state.player.map(|rect| {
        view.elements.push(MenuElement::PictureInPicture);
        (panel.rect(rect), panel.scale)
    });
    // Those over a list are described, with what they do, in the mod's file.
    let eyes = view.eyes(state);
    view.links(state);
    if state.list.is_none() {
        view.buttons(state, slots);
    }
    view.station(state, slots);
    view.sort_button(state, slots);
    for (&[x, y], stack) in &state.ghosts {
        view.item(x as f32, y as f32, stack);
    }
    match state.tools.kind {
        Some(kind) => view.tools(state, kind, slots, &made),
        None => view.choices(state, &made),
    }
    view.stock(state);
    let shift = view.scrolled(state);
    // Over the slots, so it waits for them.
    let below = std::mem::take(view.elements);
    view.upgrades(state, (screen_h / panel.scale).ceil(), slots);
    let above = std::mem::replace(view.elements, below);
    let View {
        used,
        mut pointer,
        tooltip,
        elements,
        ..
    } = view;

    let own = shown.slots.iter().filter(|slot| slot.inventory.is_none());
    let window = own.filter(|slot| slot.active).map(|slot| slot.y);
    let window = window.fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
    let mut ctx = SlotCtx::new(elements, &panel, cursor, kind, slots, cursor_item, drag);
    for (num, slot) in shown.slots.iter().enumerate() {
        let Ok(num) = u16::try_from(num) else {
            break;
        };
        // One scrolled into the window shows whatever it did before.
        let y = match slot.inventory {
            None => slot.y + shift,
            Some(_) => slot.y,
        };
        let moved = shift != 0.0 && slot.inventory.is_none();
        let active = match moved {
            true => (window.0..=window.1).contains(&y),
            false => slot.active,
        };
        if active {
            let item = slots.get(usize::from(num)).unwrap_or(&ItemStack::Empty);
            match shown.player_menu_slot(usize::from(num)) {
                Some(place @ 9..45) => ctx.player_slot(slot.x, y, item, num, place),
                _ => {
                    let empty = state.eyes.empty(usize::from(num), slot);
                    ctx.slot(slot.x, y, item, empty, num);
                }
            }
        }
    }
    let (hovered, shown_cursor) = ctx.finish(cursor_item);
    for eye in &eyes {
        eye.push(elements, &panel);
    }
    elements.extend(above);
    push_cursor_stack(elements, cursor, panel.scale, &shown_cursor);
    let named = hovered.filter(|&at| slots.get(usize::from(at)).is_none_or(ItemStack::is_empty));
    let covered = tooltip.is_some();
    let tooltip = tooltip.or_else(|| state.eyes.name(named?.into()));
    if let Some(lines) = tooltip.filter(|_| cursor_item.is_empty()) {
        common::push_tooltip_lines(elements, cursor, screen_w, screen_h, gs, lines);
    }
    // A press something took is not one on a slot, nor outside.
    let quiet = ContainerInput {
        left_pressed: input.left_pressed && !used,
        right_pressed: input.right_pressed && !used,
        middle_pressed: input.middle_pressed && !used,
        mouse_pressed: input.mouse_pressed && !used,
        ..*input
    };
    let mut result = gesture_result(
        &quiet,
        hovered,
        &panel,
        cursor,
        kind,
        slots,
        cursor_item,
        drag,
        last_click,
    );
    // A window beside the main one is part of the screen.
    let mut images = shown.images.iter();
    result.clicked_outside &= !images.any(|image| panel.holds(cursor, image.rect));
    if covered {
        // What is said of it hides what would be of the item.
        result.hovered = None;
    }
    pointer |= result.pointer;
    result.pointer = pointer;
    result
}

/// One frame's drawing.
struct View<'a> {
    elements: &'a mut Vec<MenuElement>,
    panel: &'a Panel,
    cursor: (f32, f32),
    input: &'a ContainerInput,
    around: &'a Around<'a>,
    cursor_item: &'a ItemStack,
    screen: &'static RecordedScreen,
    numbers: &'a [i16],
    title: &'a str,
    /// The frame's click was for something here.
    used: bool,
    pointer: bool,
    tooltip: Option<Vec<TooltipLine>>,
}

impl View<'_> {
    fn images(
        &mut self,
        images: &[Image],
        scroll: Option<(&scroll::Scroll, usize)>,
        slots: &[ItemStack],
    ) {
        for (index, image) in images.iter().enumerate() {
            // The picture in an empty slot goes when it is filled.
            let mut taken = self.screen.slots.iter().zip(slots);
            if taken.any(|(slot, stack)| {
                image.rect == [slot.x, slot.y, SLOT_SIZE, SLOT_SIZE] && !stack.is_empty()
            }) {
                continue;
            }
            let down = scroll.map_or(0.0, |(scroll, at)| scroll.moved(index, at, self.numbers));
            match down == 0.0 {
                true => image.push(self.elements, self.panel),
                false => image.moved(0.0, down).push(self.elements, self.panel),
            }
        }
    }

    fn bars(&mut self) {
        for bar in &self.screen.bars {
            if let Some([x0, y0, x1, y1, u0, v0, u1, v1]) = bar.edges(self.numbers) {
                let image = Image {
                    texture: bar.texture,
                    rect: [x0, y0, x1 - x0, y1 - y0],
                    uv: [u0, v0, u1, v1],
                };
                image.push(self.elements, self.panel);
            }
        }
    }

    fn texts(&mut self, texts: &[Text], state: &State) {
        let recorded = &self.screen.title;
        for text in texts {
            let [mut x, y, _, _] = self.panel.rect([text.x, text.y, 0.0, 0.0]);
            let said = text.fact.as_ref().and_then(|fact| state.said.get(fact));
            if let Some(name) = &text.name {
                let scale = FONT_SIZE * self.panel.scale;
                let color = crate::ui::text::argb32(text.color as u32);
                // Until the block says it, better none than another's.
                let spans: Vec<_> = said
                    .map(|said| name.span(said, color))
                    .into_iter()
                    .collect();
                let [right, _, _, _] = self.panel.rect([name.right, 0.0, 0.0, 0.0]);
                self.elements.push(MenuElement::TextSpans {
                    x: right - (self.around.spans_width)(&spans, scale),
                    y,
                    spans,
                    scale,
                    centered: false,
                });
                continue;
            }
            let said = said.map(|value| text.said(value));
            if let Some(said) = said.as_ref().filter(|_| text.centred || text.right) {
                let width = |text| (self.around.width)(text, FONT_SIZE * self.panel.scale);
                let more = width(&text.text) - width(said);
                x += if text.right { more } else { more / 2.0 };
            }
            if state.offers.hides(&text.text, [text.x, text.y]) {
                continue;
            }
            let other = state.tools.says([text.x, text.y], self.input.shift);
            if let Some(other) = other {
                let width = |text| (self.around.width)(text, FONT_SIZE * self.panel.scale);
                x += (width(&text.text) - width(other)) / 2.0;
            }
            let shown = match text.text.as_str() {
                _ if other.is_some() => other.unwrap_or_default(),
                _ if said.is_some() => said.as_deref().unwrap_or_default(),
                text if !recorded.is_empty() && text == recorded => self.title,
                "Inventory" => crate::lang::translate("container.inventory").unwrap_or("Inventory"),
                text => text,
            };
            // As vanilla's `Font.adjustColor`, no alpha means opaque.
            let color = text.color as u32;
            let color = if color & 0xFC00_0000 == 0 {
                color | 0xFF00_0000
            } else {
                color
            };
            let scale = FONT_SIZE * self.panel.scale;
            let color = crate::ui::text::argb32(color);
            let shown = shown.to_owned();
            if text.italic {
                let span = TextSpan {
                    italic: true,
                    shadow_color: Some([0.0; 4]),
                    ..TextSpan::new(shown, color)
                };
                self.elements.push(MenuElement::TextSpans {
                    x,
                    y,
                    spans: vec![span],
                    scale,
                    centered: false,
                });
                continue;
            }
            self.elements.push(if text.shadow {
                MenuElement::Text {
                    x,
                    y,
                    text: shown,
                    scale,
                    color,
                    centered: false,
                }
            } else {
                MenuElement::TextFlat {
                    x,
                    y,
                    text: shown,
                    scale,
                    color,
                }
            });
        }
    }

    /// An item where there is no slot; whether the cursor is over it.
    fn item(&mut self, x: f32, y: f32, stack: &ItemStack) -> bool {
        let scale = self.panel.scale;
        let [x, y, _, _] = self.panel.rect([x, y, 0.0, 0.0]);
        let size = SLOT_SIZE * scale;
        let over = common::push_slot(self.elements, x, y, size, scale, self.cursor, stack, None);
        if over && let ItemStack::Present(data) = stack {
            let (registries, advanced) = (self.around.registries, self.around.advanced);
            self.tooltip = Some(super::chat::stack_tooltip_lines(data, registries, advanced));
        }
        over
    }

    /// The press on something under the cursor, which it uses up: whether it
    /// was with the right button.
    fn press(&mut self) -> Option<bool> {
        let right = self.input.right_pressed;
        let pressed = !self.used && (self.input.left_pressed || right);
        self.used |= pressed;
        pressed.then_some(right)
    }

    fn fill<'a>(
        &'a self,
        state: &'a State,
        choice: Option<(usize, &'a ItemStack)>,
        right: bool,
    ) -> Fill<'a> {
        Fill {
            menu: self.around.menu,
            block: state.block,
            entity: state.entity,
            player: self.around.player,
            cursor: self.cursor_item,
            choice,
            right,
            shift: self.input.shift,
            control: self.around.control,
            settings: &state.stock.settings,
        }
    }

    fn buttons(&mut self, state: &mut State, slots: &[ItemStack]) {
        let shown = state.shown(self.screen);
        let over = shown.buttons.iter().find(|button| {
            self.panel.holds(self.cursor, button.rect)
                && !state.eyes.replaces(button.rect)
                && button.slot.is_none_or(|slot| {
                    self.cursor_item.is_empty() && slots.get(slot).is_none_or(ItemStack::is_empty)
                })
        });
        let Some(button) = over else {
            return;
        };
        for image in &button.hover {
            image.push(self.elements, self.panel);
        }
        if !button.hover.is_empty() {
            // What is written on it stays readable.
            let [x, y, w, h] = button.rect;
            let on = |text: &&Text| (x..x + w).contains(&text.x) && (y..y + h).contains(&text.y);
            let texts: Vec<Text> = shown.texts.iter().filter(on).cloned().collect();
            self.texts(&texts, state);
        }
        if !button.tips.is_empty() {
            let line = |line: &String| {
                let span = super::text::TextSpan::new(line.clone(), common::WHITE);
                TooltipLine::from_spans(vec![span])
            };
            self.tooltip = Some(button.tips.iter().map(line).collect());
        }
        // What they do there is the list's own business.
        if state.tools.kind.is_some() {
            self.pointer = true;
            return;
        }
        // Those that take no item work whatever the cursor holds.
        let taking = button.slot.is_some() || button.ghost.is_some() || button.put.is_some();
        let ItemStack::Present(cursor) = (match taking {
            true => self.cursor_item,
            false => &ItemStack::Empty,
        }) else {
            self.pointer |= button.slot.is_none();
            // A press that does nothing here may be for a list's own button.
            let idle = button.send.is_empty() && button.to.is_none();
            if idle && !button.closes && button.ghost.is_none() {
                return;
            }
            if self.input.left_pressed && self.press().is_some() {
                let packets = self.fill(state, None, false).messages(&button.send);
                state.outbox.extend(packets);
                state.pressed |= button.slot.is_none() && button.ghost.is_none();
                state.closing |= button.closes;
                if button.ghost.is_some() {
                    state.ghosts.remove(&corner(button.rect));
                }
                if let Some(to) = button.to.filter(|&to| to <= self.screen.looks.len()) {
                    state.look = to;
                }
            }
            return;
        };
        if let Some(put) = &button.put
            && let Some(right) = self.press()
        {
            let packets = self.fill(state, None, right).messages(put);
            state.outbox.extend(packets);
            if let Some(ghost) = button.ghost {
                let mut shown = cursor.clone();
                if ghost == Ghost::One {
                    shown.count = 1;
                }
                state.put_ghost(corner(button.rect), ItemStack::Present(shown));
            }
        }
    }

    /// What there is to choose from now.
    fn list_of_choices(&mut self, state: &mut State, slots: &[ItemStack]) -> Vec<ItemStack> {
        let Some(choices) = &self.screen.choices else {
            return Vec::new();
        };
        let slot = match choices.slot {
            Some(slot) => Some(slot),
            None => {
                let mut all = self.screen.slots.iter();
                let over = all.position(|slot| {
                    slot.active
                        && self
                            .panel
                            .is_hovering(self.cursor, [slot.x, slot.y, 16.0, 16.0])
                });
                // The server has to hear of the click as well, so it stays one.
                let pressed = !self.used && self.input.left_pressed;
                if over.is_some() && self.cursor_item.is_empty() && pressed {
                    let taken = over.filter(|&at| slots.get(at).is_some_and(|s| !s.is_empty()));
                    if state.tools.kind.is_some() {
                        let stack = taken.and_then(|at| slots.get(at));
                        state.tools.pick(stack.unwrap_or(&ItemStack::Empty));
                        state.choices.pointed = taken;
                    }
                    state.choices.pointed = taken.or(state.choices.pointed);
                }
                state.choices.pointed
            }
        };
        let stack = slot.and_then(|slot| slots.get(slot));
        let stack = stack.unwrap_or(&ItemStack::Empty);
        state.choices.show(stack);
        let mut made = choices.of(stack, state.choices.block.as_deref());
        state.tools.find(&mut made);
        made
    }

    fn choices(&mut self, state: &mut State, made: &[ItemStack]) {
        let Some(choices) = self.screen.choices.as_ref().filter(|_| !made.is_empty()) else {
            return;
        };
        if let Some(number) = choices.number {
            let told = self.numbers.get(number).copied().unwrap_or(-1);
            state.choices.chosen = usize::try_from(told).ok().filter(|&at| at < made.len());
        }
        let layout = choices.layout(made.len());
        let last = layout.rows_below(made.len());
        state.choices.row = turned(state.choices.row, self.around.wheel, last);
        let from = state.choices.row * layout.columns();
        for (at, (stack, &[x, y])) in made.iter().skip(from).zip(&layout.cells).enumerate() {
            let at = from + at;
            let over = self.panel.is_hovering(self.cursor, [x, y, 16.0, 16.0]);
            let look = match (state.choices.chosen == Some(at), over) {
                (true, _) => 2,
                (false, true) => 1,
                (false, false) => 0,
            };
            for image in &layout.cell[look] {
                image.moved(x, y).push(self.elements, self.panel);
            }
            self.item(x, y, stack);
            if over && self.press().is_some() {
                state.choices.chosen = Some(at);
                state.pressed = true;
                let packets = self.fill(state, Some((at, stack)), false);
                state.outbox.extend(packets.messages(&choices.send));
            }
        }
        for take in &choices.take {
            if self.panel.holds(self.cursor, take.rect) {
                self.pointer = true;
                if let Some(at) = state.choices.chosen
                    && let Some(stack) = made.get(at)
                    && self.press().is_some()
                {
                    state.pressed = true;
                    let packets = self.fill(state, Some((at, stack)), false);
                    state.outbox.extend(packets.messages(&take.send));
                    // The server forgets what was pointed at.
                    state.choices.pointed = None;
                }
            }
        }
    }

    /// The list a mod's server sends, over the recording's empty one.
    fn stock(&mut self, state: &mut State) {
        let Some((kind, layout)) = state.list else {
            return;
        };
        if !std::mem::replace(&mut state.stock.asked, true) {
            state.stock.typing = state.stock.setting("focus") != 0;
            let ask = self.fill(state, None, false).messages(&kind.ask);
            state.outbox.extend(ask);
        }
        self.settings(state, kind, layout);
        self.search(state, kind, layout);
        let (registries, advanced) = (self.around.registries, self.around.advanced);
        let tooltip = |stack: &ItemStack| {
            let lines = stack.as_present();
            let lines =
                lines.map(|data| super::chat::stack_tooltip_lines(data, registries, advanced));
            let lines = lines.unwrap_or_default();
            let lines: Vec<_> = lines.iter().map(plain_text).collect();
            lines.join(" ")
        };
        let words = stock::Words {
            tags: self.around.tags,
            tooltip: &tooltip,
        };
        let wheel = self.around.wheel;
        if wheel != 0.0 {
            // `arrange` keeps it within the list.
            state.stock.row = turned(state.stock.row, wheel, usize::MAX);
        }
        state.stock.arrange(kind, layout, &words);
        let mut taken = None;
        let scale = self.panel.scale;
        for (at, (stack, count)) in state.stock.window(layout).enumerate() {
            let x = layout.at[0] + (at % layout.columns) as f32 * SLOT_STRIDE;
            let y = layout.at[1] + (at / layout.columns) as f32 * SLOT_STRIDE;
            if self.item(x, y, stack) && self.cursor_item.is_empty() {
                taken = Some((stack.clone(), *count));
            }
            if *count > 1 {
                let text = match self.input.shift {
                    true => count.to_string(),
                    false => stock::short_count(*count),
                };
                // The mod draws them at 85%, moved in by three.
                let size = FONT_SIZE * scale * 0.85;
                let [px, py, _, _] = self.panel.rect([x + 3.0, y + 3.0, 0.0, 0.0]);
                let right = px + 17.0 * 0.85 * scale;
                self.elements.push(MenuElement::Text {
                    x: right - (self.around.width)(&text, size),
                    y: py + 9.0 * 0.85 * scale,
                    text,
                    scale: size,
                    color: common::WHITE,
                    centered: false,
                });
            }
        }
        if let Some((stack, count)) = taken {
            if let Some(right) = self.press() {
                let mut asked = stack;
                if let ItemStack::Present(data) = &mut asked {
                    data.count = count.min(64);
                }
                let take = self
                    .fill(state, Some((0, &asked)), right)
                    .messages(&kind.take);
                state.outbox.extend(take);
            }
        } else if !self.cursor_item.is_empty()
            && self.panel.holds(self.cursor, layout.put)
            && let Some(right) = self.press()
        {
            let put = self.fill(state, None, right).messages(&kind.put);
            state.outbox.extend(put);
        }
    }

    /// A mod's button with a picture of ours; whether it was pressed.
    fn own_button(&mut self, rect: [f32; 4], tip: &str, image: Option<Image>) -> bool {
        let over = self.panel.holds(self.cursor, rect);
        let screen = self.screen;
        let recorded = screen.buttons.iter().find(|button| button.rect == rect);
        if let Some(recorded) = recorded.filter(|_| over) {
            for image in &recorded.hover {
                image.push(self.elements, self.panel);
            }
        }
        if let Some(image) = image {
            image.push(self.elements, self.panel);
        }
        if !over {
            return false;
        }
        let tip = crate::lang::translate(tip).unwrap_or(tip).to_owned();
        let span = super::text::TextSpan::new(tip, common::WHITE);
        self.tooltip = Some(vec![TooltipLine::from_spans(vec![span])]);
        self.pointer = true;
        self.input.left_pressed && self.press().is_some()
    }

    /// The buttons over the list.
    fn settings(&mut self, state: &mut State, kind: &stock::Kind, layout: &stock::Layout) {
        for (setting, &[x, y]) in kind.settings.iter().zip(&layout.settings) {
            let [w, h] = setting.size;
            let Some(face) = setting.faces.get(state.stock.setting(&setting.name)) else {
                continue;
            };
            let image = place_of(&setting.texture).map(|texture| Image {
                texture,
                rect: [x, y, w, h],
                uv: setting.uv(face),
            });
            if self.own_button([x, y, w, h], &face.tip, image) {
                state.stock.turn(setting, layout.held);
                state.pressed = true;
                let set = if layout.held {
                    &kind.set_held
                } else {
                    &kind.set
                };
                let set = self.fill(state, None, false).messages(set);
                state.outbox.extend(set);
            }
        }
        if let Some(clear) = &layout.clear
            && self.own_button(clear.rect, &clear.tip, None)
        {
            state.pressed = true;
            let send = self.fill(state, None, false).messages(&clear.send);
            state.outbox.extend(send);
        }
    }

    fn search(&mut self, state: &mut State, kind: &stock::Kind, layout: &stock::Layout) {
        let w = layout.search[2];
        if self.input.left_pressed || self.input.right_pressed {
            state.stock.typing = self.panel.holds(self.cursor, layout.search);
            if state.stock.typing && self.press() == Some(true) {
                state.stock.search.clear();
            }
        }
        if state.stock.typing && self.typed(&mut state.stock.search, w) {
            state.stock.row = 0;
            let ask = self.fill(state, None, false).messages(&kind.ask);
            state.outbox.extend(ask);
        }
        self.field(&state.stock.search, layout.search, state.stock.typing);
    }

    /// Has `field` take what was typed; whether that changed it.
    fn typed(&self, field: &mut TextFieldState, w: f32) -> bool {
        let width = |text: &str| (self.around.width)(text, FONT_SIZE);
        let mut clipboard = SystemClipboard;
        let mut changed = false;
        for event in self.around.typed {
            changed |= field.handle(event, &mut clipboard, w, &width);
        }
        changed
    }

    /// Draws a text field with no border.
    fn field(&mut self, field: &TextFieldState, [x, y, w, _]: [f32; 4], typing: bool) {
        let around = self.around;
        let width = |text: &str| (around.width)(text, FONT_SIZE);
        let info = field.render_info(w, typing, &width);
        let value = &field.value()[info.display_start..info.display_end];
        let scale = FONT_SIZE * self.panel.scale;
        let [px, py, _, _] = self.panel.rect([x, y, 0.0, 0.0]);
        let mut text = |x: f32, text: &str| {
            self.elements.push(MenuElement::Text {
                x,
                y: py,
                text: text.to_owned(),
                scale,
                color: common::WHITE,
                centered: false,
            });
        };
        if typing && info.caret_visible {
            let before = (around.width)(&value[..info.caret_byte], scale);
            text(px + before, "_");
        }
        text(px, value);
    }

    /// Follows the wheel; how far that has moved the slots.
    fn scrolled(&mut self, state: &mut State) -> f32 {
        let Some(scroll) = &self.screen.scroll else {
            return 0.0;
        };
        let last = scroll.steps(self.numbers);
        let was = state.scroll;
        state.scroll = turned(was, self.around.wheel, last);
        let way = if state.scroll > was {
            &scroll.down
        } else {
            &scroll.up
        };
        for _ in 0..was.abs_diff(state.scroll).min(8) {
            let turn = self.fill(state, None, false).messages(way);
            state.outbox.extend(turn);
        }
        scroll.shift * state.scroll as f32
    }
}

/// Where a list at row `from` is after the wheel, with `last` the furthest.
fn turned(from: usize, wheel: f32, last: usize) -> usize {
    let rows = wheel.abs().ceil().min(8.0) as usize;
    let to = match wheel > 0.0 {
        true => from.saturating_sub(rows),
        false => from.saturating_add(rows),
    };
    to.min(last)
}

fn plain_text(line: &TooltipLine) -> String {
    line.spans.iter().map(|span| span.text.as_str()).collect()
}

/// An image of a window beside the main one, as Curios has it for its slots:
/// that is only as high as the rows it has without those in `left`.
fn beside(image: &Image, width: f32, kept: &[Slot], left: &[Slot]) -> Option<Image> {
    let mut image = image.clone();
    let outside = |x: f32| x < 0.0 || x >= width;
    let [x, y, w, h] = image.rect;
    if !outside(x) || !outside(x + w) || !left.iter().all(|slot| outside(slot.x)) {
        return Some(image);
    }
    let column = |slot: &&Slot| w == SLOT_STRIDE && slot.x == x + 1.0 && slot.y >= y;
    let end = |slots: &[Slot]| {
        let slots = slots.iter().filter(|slot| outside(slot.x));
        slots.map(|slot| slot.y).fold(f32::MIN, f32::max)
    };
    let shorter = match (end(kept), end(left)) {
        (f32::MIN, _) => 0.0,
        (kept, left) => (left - kept).max(0.0),
    };
    let high = if h <= SLOT_STRIDE {
        // The lower edge.
        if y > end(left) {
            image.rect[1] -= shorter;
        }
        h
    } else if left.iter().any(|slot| column(&slot)) {
        SLOT_STRIDE * kept.iter().filter(column).count() as f32
    } else if w == SLOT_STRIDE {
        h
    } else {
        h - shorter
    };
    image.rect[3] = high;
    image.uv[3] = image.uv[1] + (image.uv[3] - image.uv[1]) * high / h;
    (high > 0.0).then_some(image)
}

fn corner([x, y, _, _]: [f32; 4]) -> [i32; 2] {
    [x as i32, y as i32]
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::{NbtCompound, NbtList};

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

    fn read(json: &str) -> RecordedScreen {
        RecordedScreen::new(serde_json::from_str(json).unwrap(), &mut Vec::new()).unwrap()
    }

    #[test]
    fn what_divides_is_not_a_row_of_lights() {
        let bars = |extra: &str| {
            let screen = read(&format!(
                r#"{{"width":100,"height":100,"slots":[[0,0,-1,true]],"images":[],"texts":[],
                  "bars":[{{"texture":"a:b","value":2,"max":3,"full":[9,9,30,20,0,0,1,1]}}{extra}]}}"#
            ));
            screen.bars.len()
        };
        let light = |value: usize, bit: u32, right: f32| {
            format!(
                r#",{{"texture":"a:b","value":{value},"bit":{bit},"full":[9,9,{right},20,0,0,1,1]}}"#
            )
        };
        // Two lights of their own number stay, those of the divisor don't.
        assert_eq!(bars(&(light(0, 0, 20.0) + &light(0, 1, 30.0))), 3);
        assert_eq!(bars(&(light(3, 0, 20.0) + &light(3, 1, 30.0))), 1);
        // Neither do any of a number with one far outside the window.
        assert_eq!(bars(&(light(0, 0, 20.0) + &light(0, 1, 900.0))), 1);
    }

    #[test]
    fn a_bit_lights_its_own_image() {
        let row = r#"{"texture":"a:b","value":0,"bit":3,"full":[1,2,3,4,0,0,1,1]}"#;
        let light = Bar::new(&serde_json::from_str(row).unwrap(), 0).unwrap();
        assert!(light.edges(&[8]).is_some());
        assert!(light.edges(&[7]).is_none());
        assert!(light.edges(&[]).is_none());
    }

    #[test]
    fn a_look_follows_the_world_once_it_says_something_new() {
        let screen = read(
            r#"{"width":10,"height":10,"slots":[[0,0,-1,true]],"images":[],"texts":[],
              "when":{"number.0":"0"},
              "buttons":[{"rect":[1,1,5,5],"send":[{"button":1}],"to":1}],
              "looks":[{"width":10,"height":10,"images":[],"texts":[],"when":{"number.0":"1"}}]}"#,
        );
        assert_eq!(screen.looks[0].slot_count(), 1);
        let mut state = State::default();
        let follow = |state: &mut State, number| {
            state.follow(&screen, &Place::default(), &[number], &[]);
            state.look
        };
        assert_eq!(follow(&mut state, 1), 1);
        assert_eq!(follow(&mut state, 0), 0);
        // A button's look stays until the number says otherwise.
        state.look = 1;
        assert_eq!(follow(&mut state, 0), 1);
        // One no look is for changes nothing.
        assert_eq!(follow(&mut state, 7), 1);
    }

    #[test]
    fn a_block_tells_its_numbers_and_what_its_places_keep() {
        let screen = read(
            r#"{"width":10,"height":10,"slots":[[0,0,-1,true]],"images":[],
              "texts":[{"text":"0","x":1,"y":1,"color":0,"shadow":false,"fact":"tag.priority"}],
              "ghosts":"tag.filter.Items",
              "buttons":[{"rect":[1,1,16,16],"send":[{"button":1}],"ghost":"whole"},
                         {"rect":[19,1,16,16],"send":[{"button":2}],"ghost":"whole"}]}"#,
        );
        let mut state = State::default();
        let mut follow = |slot: i32, priority: i32| {
            let mut stone = NbtCompound::new();
            stone.insert("Slot", slot);
            stone.insert("id", "minecraft:stone");
            stone.insert("Count", 3i8);
            let mut filter = NbtCompound::new();
            filter.insert("Items", NbtList::Compound(vec![stone]));
            let mut tag = NbtCompound::new();
            tag.insert("filter", filter);
            tag.insert("priority", priority);
            let place = Place {
                tag: Some(&tag),
                ..Default::default()
            };
            state.follow(&screen, &place, &[], &[]);
            let ghosts = state.ghosts.iter();
            let ghosts: Vec<_> = ghosts.map(|(at, stack)| (*at, stack.count())).collect();
            (state.said.get("tag.priority").cloned(), ghosts)
        };
        assert_eq!(follow(1, 4), (Some("4".into()), vec![([19, 1], 3)]));
        assert_eq!(follow(0, -2), (Some("-2".into()), vec![([1, 1], 3)]));
        // A place the screen doesn't have.
        assert_eq!(follow(9, 0).1, vec![]);
        assert_eq!(follow(-1, 0).1, vec![]);
    }

    #[test]
    fn a_choice_is_drawn_where_it_was_recorded() {
        let screen = read(
            r#"{"width":99,"height":99,"slots":[[0,0,-1,true]],"images":[],"texts":[],
              "choices":{"slot":0,"number":0,"send":[{"button":0}],
                "lists":{"stone":[["cobblestone",1],["stone_slab",2]]},
                "layouts":[{"from":1,"cells":[[20,10],[36,10],[20,28],[36,28]],"texts":[],
                  "images":[{"texture":"a:b","rect":[0,0,99,99],"uv":[0,0,1,1]},
                            {"texture":"a:b","rect":[20,10,16,18],"uv":[0,0,0.1,0.1]},
                            {"texture":"a:b","rect":[36,10,16,18],"uv":[0,0,0.1,0.1]}],
                  "hover":[{"texture":"a:b","rect":[36,10,16,18],"uv":[0,0.1,0.1,0.2]}],"chosen":[]}]}}"#,
        );
        let choices = screen.choices.unwrap();
        let layout = choices.layout(2);
        assert_eq!((layout.images.len(), layout.columns()), (1, 2));
        assert_eq!(layout.cell[1][0].rect, [0.0, 0.0, 16.0, 18.0]);
        assert_eq!(layout.cell[1][0].uv[1], 0.1);
        assert_eq!([2, 5].map(|count| layout.rows_below(count)), [0, 1]);
        let stone = ItemStack::new(pomme_registry::builtin::ItemKind::Stone, 3);
        let made = choices.of(&stone, None);
        assert_eq!((made.len(), made[1].count()), (2, 2));
        assert!(choices.of(&ItemStack::Empty, None).is_empty());
    }

    #[test]
    fn a_menu_of_another_size_takes_its_own_recording() {
        let screen: &'static _ = Box::leak(Box::new(read(
            r#"{"width":10,"height":10,"slots":[[0,0,-1,true]],"images":[],"texts":[],
              "sizes":[{"width":20,"height":10,"slots":[[0,0,-1,true],[9,0,-1,true]],"images":[],"texts":[]}]}"#,
        )));
        assert!(screen.sized_for(1).is_none());
        assert_eq!(screen.sized_for(2).map(RecordedScreen::width), Some(20.0));
    }

    #[test]
    fn a_menu_with_fewer_slots_of_its_own_leaves_the_last_out() {
        let screen: &'static _ = Box::leak(Box::new(read(
            r#"{"width":50,"height":10,"slots":[[0,0,0,true],[-20,0,-1,true],[-20,18,-1,true]],"texts":[],
              "images":[{"texture":"a:b","rect":[0,0,50,10],"uv":[0,0,1,1]},
                        {"texture":"a:b","rect":[-9,15,8,8],"uv":[0,0,1,1]},
                        {"texture":"a:b","rect":[-9,-3,8,8],"uv":[0,0,1,1]}]}"#,
        )));
        let fewer = screen.sized_for(2).unwrap();
        assert_eq!(
            (fewer.slot_count(), fewer.width(), fewer.images.len()),
            (2, 50.0, 2)
        );
        assert!(screen.sized_for(2) == Some(fewer));
        // The last one left would be the inventory's.
        assert!(screen.shortened(0).is_none());
    }

    #[test]
    fn a_window_beside_the_screen_is_as_high_as_its_rows() {
        let slots: Vec<String> = (0..15)
            .map(|at| format!("[{},{},-1,true]", [-43, -25][at % 2], 8 + 18 * (at / 2)))
            .collect();
        let screen: &'static _ = Box::leak(Box::new(read(&format!(
            r#"{{"width":176,"height":166,"slots":[[8,84,0,true],{}],"texts":[],
              "images":[{{"texture":"a:b","rect":[0,0,176,166],"uv":[0,0,1,1]}},
                        {{"texture":"a:b","rect":[-51,0,25,151],"uv":[0,0,1,0.755]}},
                        {{"texture":"a:b","rect":[-51,151,25,7],"uv":[0,0.8,1,0.835]}},
                        {{"texture":"a:b","rect":[-44,7,18,144],"uv":[0,0,1,0.72]}},
                        {{"texture":"a:b","rect":[-26,7,18,126],"uv":[0,0,1,0.63]}}]}}"#,
            slots.join(",")
        ))));
        let rects = |slots: usize| -> Vec<[f32; 4]> {
            let sized = screen.sized_for(slots).unwrap();
            sized.images.iter().map(|image| image.rect).collect()
        };
        let main = [0.0, 0.0, 176.0, 166.0];
        let thirteen = [
            main,
            [-51.0, 0.0, 25.0, 133.0],
            [-51.0, 133.0, 25.0, 7.0],
            [-44.0, 7.0, 18.0, 126.0],
            [-26.0, 7.0, 18.0, 108.0],
        ];
        assert_eq!(rects(14), thirteen);
        assert_eq!(
            rects(15)[1..3],
            [[-51.0, 0.0, 25.0, 133.0], [-51.0, 133.0, 25.0, 7.0]]
        );
        let uv = screen.sized_for(14).unwrap().images[3].uv;
        assert!((uv[3] - 0.63).abs() < 1e-4);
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
