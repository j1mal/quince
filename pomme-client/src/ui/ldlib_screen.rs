//! Screens of mods built on LDLib, GregTech's machines above all. Such a mod
//! builds a tree of widgets on both sides, so the server only sends what the
//! widgets show. The trees come from the pack's `widgets.json`
//! (docs/modded/pack-format.md), what they show from [`wire`], and [`draw`]
//! puts the two on the screen.

mod draw;
mod filled;
mod finds;
mod fluids;
mod limits;
pub mod scene;
mod wire;

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use parking_lot::Mutex;
use pomme_item::components::{CustomData, Nbt};
use pomme_item::{ItemStack, ItemStackData};
use serde::Deserialize;
use serde_json::{Map, Value};
use simdnbt::owned::NbtTag;

pub use self::draw::build;
use self::draw::title::{Stands, Style};
use self::limits::Limits;
pub use self::wire::{Message, State, event};
use super::recorded_screen::RecordedScreen;
use super::text::{TextSpan, argb32, component_from_json, format_component_spans};
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::resources::ResourceId;

/// The deepest tree, and the most widgets and slots, a screen may have.
const MAX_DEPTH: usize = 32;
const MAX_WIDGETS: usize = 8192;
const MAX_SLOTS: usize = 2048;
/// The most places beside its window that it may have.
const MAX_AREAS: usize = 256;
/// The room under each icon beside the window.
const NOTE_GAP: f32 = 2.0;
/// The deepest a picture may be made of others.
const MAX_LAYERS: usize = 8;
/// The most filters that fit in one screen.
const MAX_FILTERS: usize = 16;
/// The most values of a button, or lines of a text.
const MAX_CHOICES: usize = 64;
/// The most images the screens may use.
const MAX_IMAGES: usize = 4096;
/// The longest text typed into a field.
const MAX_TYPED: usize = 256;
const WHITE: [f32; 4] = [1.0; 4];

/// The export's `widgets.json`.
#[derive(Deserialize, Default)]
struct Raw {
    /// By block, its place in `screens`.
    #[serde(default)]
    blocks: HashMap<String, usize>,
    /// The same by the name of a cover on a block.
    #[serde(default)]
    covers: HashMap<String, usize>,
    /// The same by the item in the hand.
    #[serde(default)]
    items: HashMap<String, usize>,
    /// Blocks that are item pipes.
    #[serde(default)]
    item_pipes: HashSet<String>,
    #[serde(default)]
    screens: Vec<RawScreen>,
    /// Widgets found in many places, which name them by number.
    #[serde(default)]
    groups: Vec<Value>,
    #[serde(default)]
    pictures: Vec<Value>,
    /// By class, what a widget has if it doesn't say otherwise.
    #[serde(default)]
    usual: HashMap<String, Map<String, Value>>,
    /// By class, its full name and those of its parents.
    #[serde(default)]
    classes: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct RawScreen {
    root: Value,
    /// The same behind each side tab.
    #[serde(default)]
    pages: Vec<Value>,
    /// The places of the same with each filter that fits in it.
    #[serde(default)]
    with: Vec<usize>,
}

static RAW: LazyLock<Raw> = LazyLock::new(|| {
    pomme_modpack::active()
        .and_then(|pack| pack.optional_table("widgets"))
        .unwrap_or_default()
});

pub fn is_item_pipe(block: &str) -> bool {
    RAW.item_pipes.contains(block)
}

/// The images of these screens, which are added to the recorded ones.
pub fn textures() -> Vec<ResourceId> {
    let names = RAW.pictures.iter();
    let names = names.filter_map(|picture| picture.get("imageLocation")?.as_str());
    let names = names.map(str::to_owned).chain(fluids::images());
    let names: std::collections::BTreeSet<String> = names.collect();
    let parse = |name: &str| {
        let (namespace, path) = name.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    };
    names
        .iter()
        .filter_map(|name| parse(name))
        .take(MAX_IMAGES)
        .collect()
}

/// The screen of the block `name`, as it opens.
pub fn of_block(name: &str) -> Option<&'static Screen> {
    opening(&RAW.blocks, name)
}

/// The screen of the cover `name`.
pub fn of_cover(name: &str) -> Option<&'static Screen> {
    opening(&RAW.covers, name)
}

/// The screen of the held item `name`.
pub fn of_item(name: &str) -> Option<&'static Screen> {
    opening(&RAW.items, name)
}

fn opening(places: &HashMap<String, usize>, name: &str) -> Option<&'static Screen> {
    let screen = page(*places.get(name)?, 0);
    if screen.is_none() {
        tracing::warn!("The screen of {name} is unusable");
    }
    screen
}

/// Keeps what is made once.
fn kept(screen: Screen) -> &'static Screen {
    Box::leak(Box::new(screen))
}

/// A page of a screen: the first, or the one behind a tab. Each is made once
/// and kept.
fn page(place: usize, page: usize) -> Option<&'static Screen> {
    type Made = HashMap<(usize, usize), Option<&'static Screen>>;
    static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Default::default);
    let raw = RAW.screens.get(place)?;
    let root = match page {
        0 => &raw.root,
        _ => raw.pages.get(page - 1)?,
    };
    *MADE.lock().entry((place, page)).or_insert_with(|| {
        let mut screen = Screen::new(&RAW, root)?;
        (screen.place, screen.page) = (place, page);
        if page == 0 {
            screen.with = raw.with.len().min(MAX_FILTERS);
        }
        Some(kept(screen))
    })
}

/// How much of a picture shows as something fills up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Fills {
    #[default]
    Whole,
    Right,
    Left,
    Down,
    Up,
}

impl Fills {
    fn new(name: Option<&Value>) -> Self {
        match name.and_then(Value::as_str) {
            Some("LEFT_TO_RIGHT") => Self::Right,
            Some("RIGHT_TO_LEFT") => Self::Left,
            Some("UP_TO_DOWN") => Self::Down,
            Some("DOWN_TO_UP") => Self::Up,
            _ => Self::Whole,
        }
    }

    /// The shown part, `[x, y, w, h]` of 1.
    fn part(self, full: f32) -> [f32; 4] {
        let full = full.clamp(0.0, 1.0);
        match self {
            Self::Whole => [0.0, 0.0, 1.0, 1.0],
            Self::Right => [0.0, 0.0, full, 1.0],
            Self::Left => [1.0 - full, 0.0, full, 1.0],
            Self::Down => [0.0, 0.0, 1.0, full],
            Self::Up => [0.0, 1.0 - full, 1.0, full],
        }
    }
}

enum Picture {
    Image {
        sprite: SpriteId,
        /// `[u, v, width, height]` as parts of the image.
        area: [f32; 4],
        color: [f32; 4],
        scale: f32,
    },
    /// An image whose edges keep their size.
    Framed {
        sprite: SpriteId,
        /// The edge in GUI units, and as part of the image.
        border: [f32; 2],
        edge: [f32; 2],
        color: [f32; 4],
    },
    Layers(Vec<Picture>),
    Progress {
        fills: Fills,
        empty: Option<Box<Picture>>,
        full: Option<Box<Picture>>,
    },
    Item {
        stack: ItemStack,
        scale: f32,
    },
    /// What the widget says, or whatever the page is called.
    Title {
        style: Style,
        /// Its own words, where the export has them.
        text: Option<Spans>,
    },
    Filled([f32; 4]),
    Border {
        color: [f32; 4],
        width: f32,
    },
}

fn number(row: &Map<String, Value>, name: &str) -> Option<f32> {
    let number = row.get(name)?.as_f64()? as f32;
    number.is_finite().then_some(number)
}

fn numbers<const N: usize>(row: &Map<String, Value>, name: &str) -> Option<[f32; N]> {
    let list = row.get(name)?.as_array()?;
    let mut all = [0.0; N];
    for (at, value) in all.iter_mut().enumerate() {
        *value = list.get(at)?.as_f64()? as f32;
    }
    all.iter().all(|value| value.is_finite()).then_some(all)
}

fn color(row: &Map<String, Value>, name: &str) -> [f32; 4] {
    // Java's colours are signed, alpha first.
    row.get(name)
        .and_then(Value::as_i64)
        .map_or(WHITE, |color| argb32(color as u32))
}

/// The colour of a text. The font draws one that is all but clear as solid.
fn text_color(row: &Map<String, Value>, name: &str) -> [f32; 4] {
    let [r, g, b, a] = color(row, name);
    [r, g, b, if a < 4.0 / 255.0 { 1.0 } else { a }]
}

fn truth(row: &Map<String, Value>, name: &str) -> bool {
    row.get(name).and_then(Value::as_bool).unwrap_or(false)
}

impl Picture {
    fn at(raw: &Raw, place: &Value, depth: usize) -> Option<Self> {
        let place = usize::try_from(place.as_u64()?).ok()?;
        let row = raw.pictures.get(place)?.as_object()?;
        if depth >= MAX_LAYERS {
            return None;
        }
        let sprite = || super::recorded_screen::texture(row.get("imageLocation")?.as_str()?);
        let part = |name: &str| Self::at(raw, row.get(name)?, depth + 1);
        // LDLib scales an image once if it draws a part of it.
        let once = |mut picture: Self| {
            if let Self::Image { scale, .. } = &mut picture {
                *scale = scale.sqrt();
            }
            Box::new(picture)
        };
        Some(match row.get("class")?.as_str()? {
            "ResourceTexture" => Self::Image {
                sprite: sprite()?,
                area: [
                    number(row, "offsetX").unwrap_or(0.0),
                    number(row, "offsetY").unwrap_or(0.0),
                    number(row, "imageWidth").unwrap_or(1.0),
                    number(row, "imageHeight").unwrap_or(1.0),
                ],
                color: color(row, "color"),
                // `drawInternal` goes through `drawSubArea`, which scales
                // again.
                scale: number(row, "scale").unwrap_or(1.0).powi(2),
            },
            "ResourceBorderTexture" => {
                let border: [f32; 2] = numbers(row, "borderSize")?;
                let image: [f32; 2] = numbers(row, "imageSize")?;
                if image.iter().any(|&side| side <= 0.0) {
                    return None;
                }
                Self::Framed {
                    sprite: sprite()?,
                    border,
                    edge: [border[0] / image[0], border[1] / image[1]],
                    color: color(row, "color"),
                }
            }
            "GuiTextureGroup" => {
                let layers = row.get("textures")?.as_array()?.iter();
                let layers = layers.filter_map(|layer| Self::at(raw, layer, depth + 1));
                Self::Layers(layers.collect())
            }
            "ProgressTexture" => Self::Progress {
                fills: Fills::new(row.get("fillDirection")),
                empty: part("emptyBarArea").map(Box::new),
                full: part("filledBarArea").map(once),
            },
            "ItemStackTexture" => Self::Item {
                stack: stack(row.get("items")?.as_array()?.first()?)?,
                scale: number(row, "scale").unwrap_or(1.0),
            },
            "TextTexture" => Self::Title {
                text: row.get("text").map(|text| spans(text, WHITE)),
                style: Style {
                    color: color(row, "color"),
                    shadow: truth(row, "dropShadow"),
                    stands: Stands::named(row.get("type").and_then(Value::as_str)?),
                    limit: number(row, "width").unwrap_or(0.0),
                    speed: number(row, "rollSpeed").unwrap_or(1.0),
                },
            },
            "ColorRectTexture" => Self::Filled(color(row, "color")),
            "ColorBorderTexture" => Self::Border {
                color: color(row, "color"),
                width: number(row, "border").unwrap_or(1.0),
            },
            _ => return None,
        })
    }
}

/// An item by its name, or with its tag.
fn stack(row: &Value) -> Option<ItemStack> {
    let name = row.as_str().or_else(|| row.get("id")?.as_str())?;
    let mut stack = ItemStackData::new(crate::recipe_table::item_named(name)?, 1);
    if let Some(tag) = row.get("tag").and_then(Value::as_str) {
        let nbt = Nbt::new(&NbtTag::Compound(super::snbt::read(tag)?));
        stack = stack.with(&CustomData { nbt });
    }
    Some(ItemStack::Present(stack))
}

type Spans = Vec<TextSpan>;

/// A side button, tab or note of GregTech's frame.
struct Extra {
    icon: Option<Picture>,
    /// The icon while it is switched off, and on.
    states: Option<[Picture; 2]>,
    tips: Vec<Spans>,
    /// What it says while it is on.
    tips_on: Vec<Spans>,
    hidden: bool,
    /// The machine's synced field that says why it waits; it shows if so.
    waits: Option<String>,
    /// It shows and sets the machine's programmed circuit.
    circuit: bool,
    /// The machine's synced field that it goes through the values of, their
    /// names, and what it shows for each.
    field: Option<String>,
    names: Vec<String>,
    choices: Vec<Extra>,
}

impl Extra {
    /// Whether it shows beside the window, by whether the machine waits.
    fn shows(&self, waits: bool) -> bool {
        match self.waits {
            Some(_) => waits,
            None => !self.hidden,
        }
    }

    fn new(raw: &Raw, row: &Value) -> Option<Self> {
        let row = row.as_object()?;
        let picture = |name: &str| Picture::at(raw, row.get(name)?, 0);
        let list = |name: &str| {
            let list = row.get(name).and_then(Value::as_array);
            list.into_iter().flatten().take(MAX_CHOICES)
        };
        Some(Self {
            icon: picture("icon"),
            states: picture("base").and_then(|base| Some([base, picture("pressed")?])),
            tips: tips(row, "tips"),
            tips_on: tips(row, "tips_on"),
            hidden: truth(row, "hidden"),
            waits: row.get("waits").and_then(Value::as_str).map(str::to_owned),
            circuit: row.get("class").and_then(Value::as_str) == Some("CircuitFancyConfigurator"),
            field: row.get("field").and_then(Value::as_str).map(str::to_owned),
            names: list("names")
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect(),
            // Only a button has them, not what is in one.
            choices: list("choices")
                .filter(|choice| choice.get("choices").is_none())
                .filter_map(|choice| Self::new(raw, choice))
                .collect(),
        })
    }
}

fn tips(row: &Map<String, Value>, name: &str) -> Vec<Spans> {
    let lines = row.get(name).and_then(Value::as_array);
    let lines = lines.into_iter().flatten();
    lines.map(|line| spans(line, WHITE)).collect()
}

/// GregTech's texts: `name`, or for some `name.0`, `name.1` and so on.
fn says(name: &str, many: bool) -> Vec<Spans> {
    let line = |name: String| spans(&serde_json::json!({ "translate": name }), WHITE);
    if !many {
        return vec![line(name.to_owned())];
    }
    let names = (0..MAX_DEPTH).map(|at| format!("{name}.{at}"));
    let known = names.take_while(|name| crate::lang::translate(name).is_some());
    known.map(line).collect()
}

/// A text with breaks in it, as the lines they make.
fn lines_of(text: &Spans) -> Vec<Spans> {
    let mut lines = vec![Spans::new()];
    for span in text {
        for (at, part) in span.text.split('\n').enumerate() {
            if at > 0 {
                lines.push(Spans::new());
            }
            if let Some(line) = lines.last_mut() {
                line.push(span.with_text(part.to_owned()));
            }
        }
    }
    lines
}

/// A text that the server sent as JSON.
pub fn line(json: &str) -> Option<Vec<TextSpan>> {
    line_in(json, WHITE)
}

/// The same, `color` where it says none.
pub fn line_in(json: &str, color: [f32; 4]) -> Option<Vec<TextSpan>> {
    Some(spans(&serde_json::from_str(json).ok()?, color))
}

fn spans(component: &Value, color: [f32; 4]) -> Spans {
    format_component_spans(&component_from_json(component), color)
}

/// What a widget is, as far as it matters here.
enum Kind {
    /// One that draws its picture and says nothing.
    Plain,
    /// One this client can't read the messages of.
    Unknown,
    Group,
    /// What scrolls when its content is higher than it is.
    Scrolled {
        /// The bar's width, what is behind it, and the bar.
        bar: f32,
        behind: Option<Picture>,
        slider: Option<Picture>,
    },
    /// The buttons beside the window, one of which may be folded out.
    Sides,
    /// A machine's modes: a button and a picture for each.
    Modes,
    /// A group that ends its first message with a text, or a number.
    NamedGroup,
    CountedGroup,
    /// A button with the chosen text, a picture of it, and the list to choose
    /// from.
    Selector,
    /// A text in such a list.
    Choice(String),
    Progress(Option<Picture>),
    Label {
        color: [f32; 4],
        shadow: bool,
    },
    Lines {
        limit: f32,
        space: f32,
        centred: bool,
    },
    Field {
        color: [f32; 4],
        bordered: bool,
        length: usize,
        /// The wheel changes its number.
        wheel: bool,
    },
    Tank {
        fills: Fills,
        /// Whether it is written over the fluid, and in the tooltip.
        amount: bool,
        shown: bool,
        clicked: bool,
        /// It only names a fluid: a click sets the one that is held, and the
        /// wheel how much of it, where that can be.
        phantom: bool,
        turned: bool,
    },
    Switch {
        base: Option<Picture>,
        pressed: Option<Picture>,
        /// What it says while it is off, and on.
        says: Option<[Vec<Spans>; 2]>,
    },
    /// A button that goes through values, with a picture and tips for each.
    Cycle {
        range: u32,
        looks: Vec<Option<Picture>>,
        tips: Vec<Vec<Spans>>,
    },
    /// Lines that are always the same, and their size.
    Said {
        lines: Vec<Spans>,
        size: f32,
        step: f32,
        centred: bool,
        shadow: bool,
    },
    /// A text that the server sends, drawn by a picture.
    Drawn(Option<Picture>),
    /// The colour that is typed in the field beside it.
    Colour,
    /// A prospector's map, with the list of what is on it.
    Chart(finds::Chart),
    /// An ender link's controls, or in their place the list of channels.
    Channels {
        /// The button that forgets what one is called.
        clear: Option<Picture>,
        /// What is behind the item or fluid in one.
        slot: Option<Picture>,
        /// What a channel's whole name has before its colour.
        prefix: String,
    },
    /// A picture or button that may be hidden.
    Shown {
        button: bool,
    },
    Button,
    /// The machine itself, whose sides can be chosen.
    Scene,
    Slot(u16),
    /// A slot that only names an item, which a right click forgets.
    Forgets(u16),
    Side(Extra),
    Tabs {
        tabs: Vec<Extra>,
        tab: Option<Picture>,
        chosen: Option<Picture>,
    },
    Notes(Vec<Extra>),
}

impl Kind {
    fn slot(&self) -> Option<u16> {
        match self {
            Self::Slot(number) | Self::Forgets(number) => Some(*number),
            _ => None,
        }
    }
}

/// A button or label for the side a machine puts out at.
struct Output {
    /// The synced fields with the side, and whether it does so by itself.
    side: String,
    auto: String,
    /// The button for another side, for this one, and if it does so by itself.
    looks: Option<[Picture; 3]>,
    /// What it says: with no side chosen, then for each look.
    tips: [Vec<Spans>; 4],
}

impl Output {
    fn new(raw: &Raw, row: &Value) -> Option<Self> {
        let row = row.as_object()?;
        let text = |name: &str| row.get(name)?.as_str();
        let look = |at: usize| Picture::at(raw, row.get("looks")?.get(at)?, 0);
        let looks = || Some([look(0)?, look(1)?, look(2)?]);
        let tips = |end: &str, many: bool| match text("tips") {
            Some(name) => says(&format!("{name}.{end}"), many),
            None => Vec::new(),
        };
        Some(Self {
            side: text("side")?.to_owned(),
            auto: text("auto")?.to_owned(),
            looks: looks(),
            tips: [
                tips("unselected", true),
                tips("other_direction", true),
                tips("disabled", false),
                tips("enabled", false),
            ],
        })
    }
}

/// The pictures that go with the values of a cover's synced field, which the
/// server doesn't send with the screen.
struct By {
    /// The field's number among the cover's.
    field: usize,
    names: Vec<String>,
    /// One for each name, and one more for no value.
    looks: Vec<Option<Picture>>,
}

impl By {
    fn new(raw: &Raw, row: &Value) -> Option<Self> {
        let list = |name: &str| Some(row.get(name)?.as_array()?.iter().take(MAX_CHOICES));
        Some(Self {
            field: usize::try_from(row.get("field")?.as_u64()?).ok()?,
            names: list("names")?
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            looks: list("looks")?
                .map(|look| Picture::at(raw, look, 0))
                .collect(),
        })
    }
}

struct Widget {
    kind: Kind,
    /// Where it is in its parent.
    rect: [f32; 4],
    children: Vec<usize>,
    /// The numbers of the children that lead to it.
    path: Vec<u32>,
    background: Option<Picture>,
    overlay: Option<Picture>,
    hover: Option<Picture>,
    tips: Vec<Spans>,
    /// The text of its pictures.
    says: Option<Spans>,
    /// It shows where the machine puts things out.
    output: Option<Output>,
    /// It leads to the page before.
    back: bool,
    /// It puts this page in the place of its own, and the server does the same.
    turn: Option<usize>,
    hidden: bool,
    inactive: bool,
    /// The server knows nothing of it.
    client: bool,
    /// For each value of a selector, the widgets it shows and hides.
    shows: Vec<[Vec<usize>; 2]>,
    /// What may be written in it.
    limits: Option<Limits>,
    /// For each value of a selector, what may be written in which fields.
    limited: Vec<Vec<(usize, Limits)>>,
    /// The switch that says where an item pipe must be for it to show.
    beside_pipe: Option<usize>,
    /// What it says while it is on, if that is something else.
    tips_on: Vec<Spans>,
    /// Its picture is by a field of the cover.
    by: Option<By>,
}

pub struct Screen {
    /// Its place in the export, and which page it is.
    place: usize,
    page: usize,
    size: [f32; 2],
    /// The first is the root.
    widgets: Vec<Widget>,
    /// How many filters fit in it, and how it is with one.
    with: usize,
    form: filled::Form,
    filled: Option<filled::Filled>,
    /// The menu as the shared code for clicks on slots knows it.
    menu: RecordedScreen,
    /// Where widgets are outside the window.
    outside: Vec<[f32; 4]>,
    /// The icons beside the window that say something: their widget, their
    /// corner and how large one is.
    notes: Vec<(usize, [f32; 3])>,
}

/// Each block's screen is made once.
impl PartialEq for Screen {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Screen {}

impl Screen {
    pub fn width(&self) -> f32 {
        self.size[0]
    }

    /// Where it lies beside its window, on a screen of `w` by `h`. The list of
    /// items keeps clear of it. Whether the machine waits adds an icon.
    pub fn outside(&self, w: f32, h: f32, waits: bool) -> Vec<[f32; 4]> {
        let [left, top] = [(w - self.size[0]) / 2.0, (h - self.size[1]) / 2.0];
        // The mod makes their place as high as the icons it drew in it.
        let notes = self.notes.iter().filter_map(|&(at, [x, y, wide])| {
            let Kind::Notes(notes) = &self.widgets.get(at)?.kind else {
                return None;
            };
            let count = notes.iter().filter(|note| note.shows(waits)).count();
            (count > 0).then_some([x, y, wide, count as f32 * (wide + NOTE_GAP)])
        });
        let all = self.outside.iter().copied().chain(notes);
        all.map(|[x, y, w, h]| [left + x, top + y, w, h]).collect()
    }

    /// Another page of the same screen.
    pub fn page(&self, number: usize) -> Option<&'static Screen> {
        page(self.place, number)
    }

    /// The synced fields that its buttons and labels show.
    pub fn fields(&self) -> impl Iterator<Item = &str> {
        let outputs = self.widgets.iter().filter_map(|it| it.output.as_ref());
        outputs.flat_map(|output| [output.side.as_str(), &output.auto])
    }

    /// The widgets with a picture for each value of a field of the cover: their
    /// place, the field's number and the values' names.
    pub fn by_fields(&self) -> impl Iterator<Item = (usize, usize, &[String])> {
        let all = self.widgets.iter().enumerate();
        all.filter_map(|(at, widget)| {
            let by = widget.by.as_ref()?;
            Some((at, by.field, by.names.as_slice()))
        })
    }

    /// The widgets that only show if there is an item pipe where the cover
    /// puts items, or where it is itself while the switch that comes second is
    /// on.
    pub fn beside_pipes(&self) -> impl Iterator<Item = (usize, usize)> {
        let all = self.widgets.iter().enumerate();
        all.filter_map(|(at, widget)| Some((at, widget.beside_pipe?)))
    }

    /// The side buttons that go through the values of a field of the machine:
    /// the widget, the field's name, and its values'.
    pub fn chosen(&self) -> impl Iterator<Item = (usize, &str, &[String])> {
        let all = self.widgets.iter().enumerate();
        all.filter_map(|(at, widget)| match &widget.kind {
            Kind::Side(side) => Some((at, side.field.as_deref()?, side.names.as_slice())),
            _ => None,
        })
    }

    /// The synced field that says why the machine waits.
    pub fn waits(&self) -> Option<&str> {
        let notes = self.widgets.iter().filter_map(|widget| match &widget.kind {
            Kind::Notes(notes) => Some(notes),
            _ => None,
        });
        notes.flatten().find_map(|note| note.waits.as_deref())
    }

    /// The colour of what is shown at the side that field names.
    pub fn outputs(&self) -> impl Iterator<Item = (&str, &str, [f32; 4])> {
        self.widgets.iter().filter_map(|widget| {
            let (Kind::Label { color, .. }, Some(output)) = (&widget.kind, &widget.output) else {
                return None;
            };
            Some((output.side.as_str(), output.auto.as_str(), *color))
        })
    }

    pub fn menu(&'static self) -> &'static RecordedScreen {
        &self.menu
    }

    fn new(raw: &Raw, root: &Value) -> Option<Self> {
        // Screens that differ elsewhere may share their first page.
        let root = match root.as_u64() {
            Some(group) => raw.groups.get(usize::try_from(group).ok()?)?,
            None => root,
        };
        let mut maker = Maker {
            raw,
            widgets: Vec::new(),
            slots: Vec::new(),
            filled: None,
            filter: None,
            shows: Vec::new(),
            besides: Vec::new(),
        };
        maker.add(root, &[])?;
        maker.choices();
        let Maker {
            widgets,
            slots,
            filled,
            filter,
            ..
        } = maker;
        // GregTech's frame sizes the window after itself.
        let inner = widgets.first()?.children.first();
        let framed = inner.and_then(|&at| widgets.get(at)).filter(|_| {
            let class = raw_child(raw, root, 0).and_then(|row| row.get("class")?.as_str());
            class == Some("FancyMachineUIWidget")
        });
        let [_, _, w, h] = framed.or(widgets.first())?.rect;
        let slots = slots.into_iter().map(Option::flatten).collect();
        let (outside, notes) = outside(&widgets, [w, h]);
        Some(Self {
            place: 0,
            page: 0,
            size: [w, h],
            with: 0,
            form: filled::Form::default(),
            filled: filled.map(|(group, end)| filled::Filled { group, end, filter }),
            menu: RecordedScreen::of_slots(w, h, slots),
            outside,
            notes,
            widgets,
        })
    }
}

/// Places beside a window, and the icons there that say something.
type Beside = (Vec<[f32; 4]>, Vec<(usize, [f32; 3])>);

/// LDLib's `getGuiExtraAreas`: every widget that isn't all in the window.
fn outside(widgets: &[Widget], [w, h]: [f32; 2]) -> Beside {
    let (mut areas, mut notes) = (Vec::new(), Vec::new());
    let mut open = vec![(0, [0.0, 0.0])];
    while let Some((at, [left, top])) = open.pop() {
        let Some(widget) = widgets.get(at) else {
            continue;
        };
        let [x, y, wide, high] = widget.rect;
        let (x, y) = (left + x, top + y);
        let area = [x, y, wide, high];
        let out = x < 0.0 || y < 0.0 || x + wide > w || y + high > h;
        if out && wide > 0.0 && high > 0.0 && !areas.contains(&area) && areas.len() < MAX_AREAS {
            areas.push(area);
        }
        if out && matches!(widget.kind, Kind::Notes(_)) && notes.len() < MAX_AREAS {
            notes.push((at, [x, y, wide]));
        }
        // What is scrolled stays in its group.
        if !matches!(widget.kind, Kind::Scrolled { .. }) {
            open.extend(widget.children.iter().map(|&child| (child, [x, y])));
        }
    }
    (areas, notes)
}

/// The child `at` of a widget, whether it is written there or a group's.
fn raw_child<'a>(raw: &'a Raw, row: &'a Value, at: usize) -> Option<&'a Value> {
    let child = row.get("children")?.get(at)?;
    match child.as_u64() {
        Some(group) => raw.groups.get(usize::try_from(group).ok()?),
        None => Some(child),
    }
}

struct Maker<'a> {
    raw: &'a Raw,
    widgets: Vec<Widget>,
    /// By menu slot, whether there is one, and its player inventory index.
    slots: Vec<Option<Option<usize>>>,
    /// The group with a filter's controls and the end of what is in it, and
    /// the menu slot of the filter.
    filled: Option<(usize, usize)>,
    filter: Option<usize>,
    /// The selectors that show and hide others, with the rows that say so.
    shows: Vec<(usize, Value)>,
    /// What only shows beside a pipe, with the way to its switch.
    besides: Vec<(usize, Value)>,
}

impl Maker<'_> {
    fn add(&mut self, row: &Value, path: &[u32]) -> Option<usize> {
        if path.len() >= MAX_DEPTH || self.widgets.len() >= MAX_WIDGETS {
            return None;
        }
        let given = row.as_object()?;
        let class = given.get("class")?.as_str()?;
        let mut whole = self.raw.usual.get(class).cloned().unwrap_or_default();
        whole.extend(
            given
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        let picture = |name: &str| Picture::at(self.raw, whole.get(name)?, 0);
        let kind = self.kind(class, &whole);
        if let Some(number) = kind.slot() {
            let number = usize::from(number);
            if self.slots.len() <= number {
                self.slots.resize(number + 1, None);
            }
            let place = whole
                .get("slotReference")
                .and_then(|slot| slot.get("place"));
            let place = place.and_then(Value::as_u64);
            let place = place.and_then(|place| usize::try_from(place).ok());
            let player = truth(&whole, "isPlayerContainer");
            self.slots[number] = Some(place.filter(|&place| player && place < 36));
            if truth(&whole, "filter") {
                self.filter = Some(number);
            }
        }
        let widget = Widget {
            kind,
            rect: numbers(&whole, "rect")?,
            children: Vec::new(),
            path: path.to_vec(),
            background: picture("backgroundTexture"),
            overlay: picture("overlay"),
            hover: picture("hoverTexture"),
            tips: tips(&whole, "tips"),
            says: whole.get("says").map(|says| spans(says, WHITE)),
            output: whole
                .get("output")
                .and_then(|row| Output::new(self.raw, row)),
            back: truth(&whole, "back"),
            turn: (whole.get("turn").and_then(Value::as_u64))
                .and_then(|page| usize::try_from(page).ok()),
            hidden: truth(&whole, "hidden"),
            inactive: truth(&whole, "inactive"),
            client: truth(&whole, "client"),
            shows: Vec::new(),
            limits: whole.get("hover").and_then(Limits::new),
            limited: Vec::new(),
            beside_pipe: None,
            tips_on: tips(&whole, "tips_on"),
            by: whole.get("by").and_then(|by| By::new(self.raw, by)),
        };
        let place = self.widgets.len();
        self.widgets.push(widget);
        let count = row.get("children").and_then(Value::as_array);
        for at in 0..count.map_or(0, Vec::len) {
            let mut below = path.to_vec();
            below.push(u32::try_from(at).ok()?);
            // A lost child would give the ones after it the wrong number.
            let child = self.add(raw_child(self.raw, row, at)?, &below)?;
            self.widgets[place].children.push(child);
        }
        if truth(&whole, "filled") {
            self.filled = Some((place, self.widgets.len()));
        }
        if let Some(switch) = whole.get("beside_pipe") {
            self.besides.push((place, switch.clone()));
        }
        if let (Some(shows), Some(&button)) =
            (whole.get("shows"), self.widgets[place].children.first())
        {
            self.shows.push((button, shows.clone()));
        }
        Some(place)
    }

    /// Finds the widgets that each selector shows and hides. Its button is what
    /// says which value is chosen.
    fn choices(&mut self) {
        let places: HashMap<&[u32], usize> = (self.widgets.iter().enumerate())
            .map(|(at, widget)| (widget.path.as_slice(), at))
            .collect();
        let besides = self.besides.iter().filter_map(|(at, switch)| {
            let path = serde_json::from_value::<Vec<u32>>(switch.clone()).ok()?;
            Some((*at, *places.get(path.as_slice())?))
        });
        let besides = besides.collect::<Vec<_>>();
        let found = self.shows.iter().filter_map(|(button, rows)| {
            let named = |row: &Value, name: &str| {
                let paths = row.get(name).and_then(Value::as_array);
                let paths = paths.into_iter().flatten().filter_map(|path| {
                    let path: Vec<u32> = serde_json::from_value(path.clone()).ok()?;
                    places.get(path.as_slice()).copied()
                });
                paths.collect::<Vec<_>>()
            };
            let rows = rows.as_array()?.iter().take(MAX_CHOICES);
            let limited = rows.clone().map(|row| {
                let fields = row.get("limits").and_then(Value::as_array);
                let fields = fields.into_iter().flatten().filter_map(|field| {
                    let path = serde_json::from_value::<Vec<u32>>(field.get("field")?.clone());
                    let at = places.get(path.ok()?.as_slice())?;
                    Some((*at, Limits::new(field.get("hover")?)?))
                });
                fields.collect::<Vec<_>>()
            });
            let limited = limited.collect::<Vec<_>>();
            let rows = rows.map(|row| {
                let tip = row.get("tips").and_then(Value::as_str);
                let mut tip = tip.map_or(Vec::new(), |name| match says(name, true) {
                    many if many.is_empty() => says(name, false),
                    many => many,
                });
                // A text may have lines of its own.
                tip = tip.iter().flat_map(lines_of).collect();
                ([named(row, "show"), named(row, "hide")], tip)
            });
            Some((*button, rows.unzip::<_, _, Vec<_>, Vec<_>>(), limited))
        });
        let found = found.collect::<Vec<_>>();
        for (at, switch) in besides {
            self.widgets[at].beside_pipe = Some(switch);
        }
        for (button, (shows, said), limited) in found {
            self.widgets[button].shows = shows;
            self.widgets[button].limited = limited;
            if let Kind::Cycle { tips, .. } = &mut self.widgets[button].kind {
                *tips = said;
            }
        }
    }

    /// The words of the only picture in a group, as the mod names them.
    fn choice(&self, row: &Map<String, Value>) -> Option<String> {
        let row = Value::Object(row.clone());
        let child = raw_child(self.raw, &row, 0)?;
        let picture = child.get("backgroundTexture")?.as_u64()?;
        let picture = self.raw.pictures.get(usize::try_from(picture).ok()?)?;
        Some(picture.get("text")?.get("translate")?.as_str()?.to_owned())
    }

    fn kind(&self, class: &str, row: &Map<String, Value>) -> Kind {
        let raw = self.raw;
        let picture = |name: &str| Picture::at(raw, row.get(name)?, 0);
        let extras = |name: &str| {
            let list = row.get(name).and_then(Value::as_array);
            let list = list.into_iter().flatten();
            list.filter_map(|row| Extra::new(raw, row)).collect()
        };
        let names = raw.classes.get(class);
        for name in names.into_iter().flatten() {
            let short = name.rsplit('.').next().unwrap_or(name);
            return match short {
                "NumberInputWidget" => Kind::NamedGroup,
                "SelectorWidget" => Kind::Selector,
                "SelectableWidgetGroup" => self.choice(row).map_or(Kind::Group, Kind::Choice),
                "EnumSelectorWidget" => Kind::CountedGroup,
                "ConfiguratorPanel$Tab" => row
                    .get("button")
                    .and_then(|button| Extra::new(raw, button))
                    .map_or(Kind::Unknown, Kind::Side),
                "MachineModeFancyConfigurator$MachineModeConfigurator" => Kind::Modes,
                "ConfiguratorPanel" => Kind::Sides,
                "DraggableScrollableWidgetGroup" => Kind::Scrolled {
                    bar: number(row, "yBarWidth").unwrap_or(0.0),
                    behind: picture("yBarB"),
                    slider: picture("yBarF"),
                },
                "SceneWidget" => Kind::Scene,
                "ProspectingMapWidget" => Kind::Chart(finds::Chart::new(raw, row)),
                "AbstractEnderLinkCover$VirtualEntryWidget" => Kind::Channels {
                    clear: picture("clear"),
                    slot: picture("slot"),
                    prefix: (row.get("identifier").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_owned(),
                },
                "WidgetGroup" => Kind::Group,
                "ProgressWidget" => Kind::Progress(picture("progressTexture")),
                "LabelWidget" => Kind::Label {
                    color: text_color(row, "color"),
                    shadow: truth(row, "dropShadow"),
                },
                "ComponentPanelWidget" => Kind::Lines {
                    limit: number(row, "maxWidthLimit").unwrap_or(0.0),
                    space: number(row, "space").unwrap_or(0.0),
                    centred: truth(row, "isCenter"),
                },
                "TextFieldWidget" => Kind::Field {
                    color: text_color(row, "textColor"),
                    bordered: truth(row, "isBordered"),
                    wheel: number(row, "wheelDur").is_some_and(|by| by > 0.0),
                    length: (row.get("maxStringLength").and_then(Value::as_u64))
                        .map_or(MAX_TYPED, |length| MAX_TYPED.min(length as usize)),
                },
                "TankWidget" => Kind::Tank {
                    fills: Fills::new(row.get("fillDirection")),
                    amount: truth(row, "showAmount") && truth(row, "showAmountOverlay"),
                    shown: truth(row, "showAmount"),
                    clicked: truth(row, "allowClickFilled") || truth(row, "allowClickDrained"),
                    phantom: class.ends_with("PhantomFluidWidget"),
                    turned: class == "ScrollablePhantomFluidWidget",
                },
                "SwitchWidget" => Kind::Switch {
                    base: picture("baseTexture"),
                    pressed: picture("pressedTexture"),
                    says: row.get("tooltipText").and_then(Value::as_str).map(|name| {
                        let many = truth(row, "isMultiLang");
                        ["disabled", "enabled"].map(|end| says(&format!("{name}.{end}"), many))
                    }),
                },
                "CycleButtonWidget" => {
                    let looks = row.get("looks").and_then(Value::as_array);
                    let looks = looks.into_iter().flatten().take(MAX_CHOICES);
                    Kind::Cycle {
                        range: number(row, "range").map_or(1, |range| range.max(1.0) as u32),
                        looks: looks.map(|look| Picture::at(raw, look, 0)).collect(),
                        tips: Vec::new(),
                    }
                }
                "TextBoxWidget" => {
                    let color = text_color(row, "fontColor");
                    let lines = row.get("lines").and_then(Value::as_array);
                    let lines = lines.into_iter().flatten().filter_map(Value::as_str);
                    let size = number(row, "fontSize").unwrap_or(9.0);
                    Kind::Said {
                        lines: (lines.take(MAX_CHOICES))
                            .map(|line| spans(&serde_json::json!({ "translate": line }), color))
                            .collect(),
                        // The font is drawn nine high at eight.
                        size: size * 8.0 / 9.0,
                        step: size + number(row, "space").unwrap_or(1.0),
                        centred: truth(row, "isCenter"),
                        shadow: truth(row, "isShadow"),
                    }
                }
                "ColorBlockWidget" => Kind::Colour,
                "TextTextureWidget" => Kind::Drawn(picture("textTexture")),
                "PredicatedImageWidget" => Kind::Shown { button: false },
                "PredicatedButtonWidget" => Kind::Shown { button: true },
                "ButtonWidget" => Kind::Button,
                "SlotWidget" => {
                    let index = row.get("slotReference").and_then(|slot| slot.get("index"));
                    let index = index.and_then(Value::as_u64);
                    let index = index.filter(|&index| index < MAX_SLOTS as u64);
                    let forgets = truth(row, "clearSlotOnRightClick");
                    let kind = if forgets { Kind::Forgets } else { Kind::Slot };
                    index.map_or(Kind::Plain, |index| kind(index as u16))
                }
                "TabsWidget" => Kind::Tabs {
                    tabs: extras("tabs"),
                    tab: picture("tabTexture"),
                    chosen: picture("tabPressedTexture"),
                },
                "TooltipsPanel" => Kind::Notes(extras("notes")),
                "ImageWidget" => Kind::Plain,
                "SearchComponentWidget" | "HsbColorWidget" => Kind::Unknown,
                _ => continue,
            };
        }
        Kind::Plain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn screen(root: &str) -> Screen {
        let raw: Raw = serde_json::from_str(
            r#"{"groups": [{"class": "ButtonWidget", "rect": [1, 2, 3, 4]}],
                "usual": {"LabelWidget": {"color": -16711936}},
                "classes": {
                    "WidgetGroup": ["a.WidgetGroup"], "Own": ["b.Own", "a.WidgetGroup"],
                    "ButtonWidget": ["a.ButtonWidget"], "LabelWidget": ["a.LabelWidget"],
                    "ProgressWidget": ["a.ProgressWidget"], "SwitchWidget": ["a.SwitchWidget"],
                    "SlotWidget": ["a.SlotWidget"], "TankWidget": ["a.TankWidget"],
                    "SearchComponentWidget": ["a.SearchComponentWidget"],
                    "EnumSelectorWidget": ["a.EnumSelectorWidget", "a.WidgetGroup"],
                    "TooltipsPanel": ["a.TooltipsPanel"],
                    "CycleButtonWidget": ["a.CycleButtonWidget"]}}"#,
        )
        .unwrap();
        Screen::new(&raw, &serde_json::from_str(root).unwrap()).unwrap()
    }

    #[test]
    fn a_tree_keeps_its_numbers_and_defaults() {
        let screen = screen(
            r#"{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {"class": "Own", "rect": [5, 5, 9, 9], "children": [0, {"class": "LabelWidget", "rect": [0, 0, 1, 1]}]},
                {"class": "SlotWidget", "rect": [0, 0, 18, 18], "slotReference": {"index": 1, "place": 7},
                 "isPlayerContainer": true}]}"#,
        );
        assert_eq!(screen.widgets.len(), 5);
        assert!(matches!(screen.widgets[1].kind, Kind::Group));
        assert!(matches!(screen.widgets[2].kind, Kind::Button));
        assert_eq!(screen.widgets[2].path, [0, 0]);
        let Kind::Label { color, .. } = screen.widgets[3].kind else {
            panic!("no label");
        };
        assert_eq!(color, argb32(0xFF00_FF00));
        assert_eq!(screen.menu.slot_count(), 2);
        assert_eq!(screen.menu.slot_of_inventory(7), Some(1));
    }

    #[test]
    fn a_side_button_has_something_for_each_choice() {
        let row = r#"{"class": "FancySelectorConfigurator", "field": "voidingMode", "names": ["none", "all"],
            "tips": [{"text": "none"}], "choices": [{"tips": [{"text": "none"}]},
            {"tips": [{"text": "all"}]}, {"choices": [{"choices": []}]}]}"#;
        let raw: Raw = serde_json::from_str("{}").unwrap();
        let side = Extra::new(&raw, &serde_json::from_str(row).unwrap()).unwrap();
        assert_eq!(side.field.as_deref(), Some("voidingMode"));
        assert_eq!(side.names, ["none", "all"]);
        // One that has choices of its own is left out.
        assert_eq!(side.choices.len(), 2);
        assert_eq!(side.choices[1].tips[0][0].text, "all");
    }

    #[test]
    fn bars_fill_their_own_way() {
        assert_eq!(Fills::Up.part(0.25), [0.0, 0.75, 1.0, 0.25]);
        assert_eq!(Fills::Left.part(7.0), [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn a_tree_too_deep_is_refused() {
        let mut row = r#"{"class": "WidgetGroup", "rect": [0, 0, 1, 1]}"#.to_owned();
        for _ in 0..MAX_DEPTH {
            row =
                format!(r#"{{"class": "WidgetGroup", "rect": [0, 0, 1, 1], "children": [{row}]}}"#);
        }
        let root = serde_json::from_str(&row).unwrap();
        assert!(Screen::new(&Raw::default(), &root).is_none());
    }
}
