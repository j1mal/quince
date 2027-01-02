//! The game's own screens that no pack records and Pomme lacks: beacons,
//! looms, grindstones and cartography tables. Their slots and pictures are
//! rows like a recording's; what else they do is here.

use std::sync::LazyLock;

use pomme_item::ItemStack;
use pomme_protocol::serverbound::GamePacket;
use serde_json::{Value, json};

use super::{Image, MAX_PARTS, View};
use crate::renderer::pipelines::entity_renderer::dye_color_tint;
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::resources::ResourceId;
use crate::ui::common::{self, FONT_SIZE, SLOT_SIZE};
use crate::ui::mod_screens::stack;
use crate::world::block::banner_items;
use crate::world::block_entity::DYE_COLOR_NAMES;

/// `BeaconBlockEntity.BEACON_EFFECTS`: each tier's, with the numbers the menu
/// has for them (`MobEffect.getId`).
const POWERS: [&[(i16, &str)]; 3] = [
    &[(1, "speed"), (3, "haste")],
    &[(11, "resistance"), (8, "jump_boost")],
    &[(5, "strength")],
];
/// The powers a mod adds: the tier and the effect, `beacon_powers` of its file.
static MORE_POWERS: LazyLock<Vec<(usize, String)>> = LazyLock::new(|| {
    let files = crate::ui::pack_tooltips::sections::<Vec<(usize, String)>>("beacon_powers");
    files.flatten().collect()
});
const REGENERATION: (i16, &str) = (10, "regeneration");
/// A tier's powers by their whole names.
fn powers_of(tier: usize) -> Vec<(i16, String)> {
    let own = POWERS.get(tier).copied().unwrap_or_default().iter();
    let own = own.map(|&(id, name)| (id, format!("minecraft:{name}")));
    let more = MORE_POWERS.iter().filter(|(of, _)| *of == tier);
    let more = more.filter_map(|(_, name)| {
        let id = crate::mob_effect::modded_menu_id(name)?;
        Some((id, name.clone()))
    });
    own.chain(more).collect()
}

/// What a beacon takes, and how far to the right it is shown.
const PAYMENTS: [(&str, f32); 5] = [
    ("minecraft:netherite_ingot", 20.0),
    ("minecraft:emerald", 41.0),
    ("minecraft:diamond", 63.0),
    ("minecraft:gold_ingot", 86.0),
    ("minecraft:iron_ingot", 108.0),
];

/// The tag `no_item_required`, in its order, which the buttons count by.
// TODO: patterns that a mod or a data pack adds to it.
const PATTERNS: &str = "square_bottom_left square_bottom_right square_top_left square_top_right \
    stripe_bottom stripe_top stripe_left stripe_right stripe_center stripe_middle \
    stripe_downright stripe_downleft small_stripes cross straight_cross triangle_bottom \
    triangle_top triangles_bottom triangles_top diagonal_left diagonal_up_right \
    diagonal_up_left diagonal_right circle rhombus half_vertical half_horizontal \
    half_vertical_right half_horizontal_bottom border curly_border gradient gradient_up bricks";
/// A loom's list: four by four cells of 14.
const SIDE: usize = 4;
const CELL: f32 = 14.0;
const LIST: (f32, f32) = (60.0, 13.0);
const LIST_HEIGHT: f32 = 56.0;
/// The most patterns a loom puts on a banner.
const MAX_PATTERNS: usize = 6;
/// The flag in a banner's texture.
const FLAG: [f32; 4] = [1.0 / 64.0, 1.0 / 64.0, 21.0 / 64.0, 41.0 / 64.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Beacon,
    Loom,
    Grindstone,
    Cartography,
}

#[derive(Default)]
pub struct State {
    kind: Option<Kind>,
    /// The beacon's numbers as last heard, and the powers picked since.
    heard: Option<[i16; 3]>,
    picked: [i16; 2],
    /// The loom's first row shown, and whether its scroller is held.
    row: usize,
    held: bool,
    pub sound: Option<&'static str>,
}

impl State {
    pub fn of_menu(menu: &str) -> Self {
        let kind = match menu {
            "minecraft:beacon" => Some(Kind::Beacon),
            "minecraft:loom" => Some(Kind::Loom),
            "minecraft:grindstone" => Some(Kind::Grindstone),
            "minecraft:cartography_table" => Some(Kind::Cartography),
            _ => None,
        };
        Self {
            kind,
            ..Self::default()
        }
    }
}

/// The screens, as the pack's export would have them.
pub fn rows() -> [(&'static str, Value); 5] {
    let own = |id: &str, own: &[(f32, f32)], title_y: f32, extra: &[Value]| {
        let mut slots: Vec<Value> = own.iter().map(|&(x, y)| json!([x, y, -1, true])).collect();
        slots.extend(inventory(8.0, 84.0));
        let mut images = vec![image(
            &format!("container/{id}"),
            [0.0, 0.0, 176.0, 166.0],
            [0.0, 0.0, 0.6875, 0.648_437_5],
        )];
        images.extend_from_slice(extra);
        json!({
            "width": 176, "height": 166, "title": "Title", "slots": slots, "images": images,
            "texts": [
                {"text": "Title", "x": 8, "y": title_y, "color": 0x40_4040},
                {"text": "Inventory", "x": 8, "y": 72, "color": 0x40_4040},
            ],
        })
    };
    let empty = |name: &str, x: f32, y: f32| {
        let name = format!("sprites/container/loom/{name}_slot");
        image(&name, [x, y, SLOT_SIZE, SLOT_SIZE], WHOLE)
    };
    let mut beacon = vec![json!([136, 110, -1, true])];
    beacon.extend(inventory(36.0, 137.0));
    let loom = [
        empty("banner", 13.0, 26.0),
        empty("dye", 33.0, 26.0),
        empty("pattern", 23.0, 45.0),
    ];
    [
        (
            "minecraft:beacon",
            json!({
                "width": 230, "height": 219, "slots": beacon, "texts": [],
                "images": [image(
                    "container/beacon",
                    [0.0, 0.0, 230.0, 219.0],
                    [0.0, 0.0, 230.0 / 256.0, 219.0 / 256.0],
                )],
            }),
        ),
        (
            "minecraft:loom",
            own(
                "loom",
                &[(13.0, 26.0), (33.0, 26.0), (23.0, 45.0), (143.0, 57.0)],
                4.0,
                &loom,
            ),
        ),
        (
            "minecraft:grindstone",
            own(
                "grindstone",
                &[(49.0, 19.0), (49.0, 40.0), (129.0, 34.0)],
                6.0,
                &[],
            ),
        ),
        (
            "minecraft:cartography_table",
            own(
                "cartography_table",
                &[(15.0, 15.0), (15.0, 52.0), (145.0, 39.0)],
                4.0,
                &[],
            ),
        ),
        // The book lies over it.
        (
            "minecraft:lectern",
            json!({
                "width": 176, "height": 166, "slots": [[0, 0, -1, false]], "images": [],
                "texts": [],
            }),
        ),
    ]
}

const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

fn path(name: &str) -> String {
    format!("minecraft:textures/gui/{name}.png")
}

fn image(name: &str, rect: [f32; 4], uv: [f32; 4]) -> Value {
    json!({"texture": path(name), "rect": rect, "uv": uv})
}

fn inventory(x: f32, y: f32) -> impl Iterator<Item = Value> {
    (0..36).map(move |i: u8| {
        let (row, hotbar) = (i / 9, i >= 27);
        let y = y + f32::from(row) * 18.0 + if hotbar { 4.0 } else { 0.0 };
        let index = if hotbar { i - 27 } else { i + 9 };
        json!([x + f32::from(i % 9) * 18.0, y, index, true])
    })
}

/// The images drawn here, for the screens' own list of them.
pub fn textures() -> Vec<ResourceId> {
    let sprites = [
        "beacon/button",
        "beacon/button_disabled",
        "beacon/button_highlighted",
        "beacon/button_selected",
        "beacon/cancel",
        "beacon/confirm",
        "cartography_table/duplicated_map",
        "cartography_table/locked",
        "cartography_table/map",
        "cartography_table/scaled_map",
        "grindstone/error",
        "loom/error",
        "loom/pattern",
        "loom/pattern_highlighted",
        "loom/pattern_selected",
        "loom/scroller",
        "loom/scroller_disabled",
    ];
    let powers = POWERS.iter().copied().flatten().chain([&REGENERATION]);
    let powers = powers.map(|(_, name)| format!("minecraft:{name}"));
    let powers = powers.chain(MORE_POWERS.iter().map(|(_, name)| name.clone()));
    let names = sprites
        .iter()
        .map(|name| path(&format!("sprites/container/{name}")))
        .chain(powers.map(|name| effect(&name)))
        .chain([flag("base")])
        .chain(banner_items::patterns().map(|id| flag(&id.to_string())));
    names
        .filter_map(|name| {
            let (namespace, path) = name.split_once(':')?;
            ResourceId::from_parts(namespace, path).ok()
        })
        .take(MAX_PARTS)
        .collect()
}

fn effect(name: &str) -> String {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    format!("{namespace}:textures/mob_effect/{path}.png")
}

fn flag(id: &str) -> String {
    let (namespace, name) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("{namespace}:textures/entity/banner/{name}.png")
}

/// What a loom offers for what is in it.
fn patterns(slots: &[ItemStack]) -> Vec<String> {
    let [banner, dye, pattern, ..] = slots else {
        return Vec::new();
    };
    if banner.is_empty() || dye.is_empty() {
        return Vec::new();
    }
    let Some(item) = pattern.as_present() else {
        let all = PATTERNS.split_whitespace();
        return all.map(|name| format!("minecraft:{name}")).collect();
    };
    let wanted = item.kind.to_str().strip_suffix("_banner_pattern");
    let known = |wanted: &&str| banner_items::patterns().any(|id| id.to_string() == **wanted);
    wanted
        .filter(known)
        .map(str::to_owned)
        .into_iter()
        .collect()
}

/// The number of the dye a banner is made with, and its patterns.
fn banner(stack: &ItemStack) -> Option<(u8, Vec<(String, u8)>)> {
    let data = stack.as_present()?;
    let name = data.kind.to_str().strip_prefix("minecraft:")?;
    let color = name.strip_suffix("_banner")?;
    let color = DYE_COLOR_NAMES.iter().position(|dye| *dye == color)?;
    let layers = banner_items::item_layers(data);
    Some((u8::try_from(color).ok()?, layers))
}

fn has(stack: Option<&ItemStack>) -> bool {
    stack.is_some_and(|stack| !stack.is_empty())
}

impl View<'_> {
    pub fn station(&mut self, state: &mut super::State, slots: &[ItemStack]) {
        match state.station.kind {
            Some(Kind::Beacon) => self.beacon(state, slots),
            Some(Kind::Loom) => self.loom(state, slots),
            // `GrindstoneScreen`'s cross: nothing comes of what is in it.
            Some(Kind::Grindstone) => {
                let filled = has(slots.first()) || has(slots.get(1));
                if filled && !has(slots.get(2)) {
                    self.sprite("grindstone/error", [92.0, 31.0, 28.0, 21.0]);
                }
            }
            Some(Kind::Cartography) => self.cartography(slots),
            None => {}
        }
    }

    fn sprite(&mut self, name: &str, rect: [f32; 4]) {
        let name = path(&format!("sprites/container/{name}"));
        self.tinted(&name, rect, WHOLE, [1.0; 4]);
    }

    fn tinted(&mut self, name: &str, rect: [f32; 4], uv: [f32; 4], tint: [f32; 4]) {
        let Some(texture) = super::place_of(name) else {
            return;
        };
        let image = Image { texture, rect, uv };
        image.push(self.elements, self.panel);
        if let Some(MenuElement::SubImage { tint: drawn, .. }) = self.elements.last_mut() {
            *drawn = tint;
        }
    }

    /// A banner's flag with its patterns.
    fn flag(&mut self, rect: [f32; 4], base: u8, layers: &[(String, u8)]) {
        self.tinted(&flag("base"), rect, FLAG, dye_color_tint(base));
        for (id, color) in layers {
            self.tinted(&flag(id), rect, FLAG, dye_color_tint(*color));
        }
    }

    // TODO: the picture of the map itself, and the cross over one that can't
    // be changed any more.
    fn cartography(&mut self, slots: &[ItemStack]) {
        let item = |at: usize| slots.get(at).and_then(ItemStack::as_present);
        let adds = item(1).map(|stack| stack.kind.to_str());
        match adds.filter(|_| item(0).is_some()) {
            Some("minecraft:paper") => {
                self.sprite("cartography_table/scaled_map", [67.0, 13.0, 66.0, 66.0]);
            }
            Some("minecraft:map") => {
                for (x, y) in [(83.0, 13.0), (67.0, 29.0)] {
                    self.sprite("cartography_table/duplicated_map", [x, y, 50.0, 66.0]);
                }
            }
            adds => {
                self.sprite("cartography_table/map", [67.0, 13.0, 66.0, 66.0]);
                if adds == Some("minecraft:glass_pane") {
                    self.sprite("cartography_table/locked", [118.0, 60.0, 10.0, 14.0]);
                }
            }
        }
    }

    fn loom(&mut self, state: &mut super::State, slots: &[ItemStack]) {
        let station = &mut state.station;
        let offered = patterns(slots);
        let full = slots
            .first()
            .and_then(banner)
            .is_some_and(|(_, layers)| layers.len() >= MAX_PATTERNS);
        let hidden = offered.len().div_ceil(SIDE).saturating_sub(SIDE);
        let (x, y) = LIST;
        // `mouseScrolled` and `mouseDragged`.
        station.held &= !self.input.mouse_released;
        if hidden > 0 && !full {
            if self.input.left_pressed
                && self
                    .panel
                    .holds(self.cursor, [119.0, 9.0, 12.0, LIST_HEIGHT])
            {
                station.held = true;
                self.used = true;
            }
            if station.held {
                let [_, top, _, height] = self.panel.rect([0.0, y, 0.0, LIST_HEIGHT]);
                let grip = 7.5 * self.panel.scale;
                let along = (self.cursor.1 - top - grip) / (height - 2.0 * grip);
                station.row = (along.clamp(0.0, 1.0) * hidden as f32).round() as usize;
            }
            station.row = super::turned(station.row, self.around.wheel, hidden);
        } else {
            station.row = 0;
        }
        let row = station.row.min(hidden);
        let along = row as f32 / hidden.max(1) as f32;
        let scroller = if hidden > 0 && !full {
            "loom/scroller"
        } else {
            "loom/scroller_disabled"
        };
        self.sprite(scroller, [119.0, y + (41.0 * along).trunc(), 12.0, 15.0]);
        if full {
            self.sprite("loom/error", [141.0, 55.0, 17.0, 16.0]);
            return;
        }
        if let Some((base, layers)) = slots.get(3).and_then(banner) {
            self.flag([141.0, 8.0, 20.0, 40.0], base, &layers);
        }
        let chosen = self.numbers.first().copied().unwrap_or(-1);
        let shown = offered.iter().enumerate().skip(row * SIDE);
        for (place, (index, id)) in shown.take(SIDE * SIDE).enumerate() {
            let at = [
                x + (place % SIDE) as f32 * CELL,
                y + (place / SIDE) as f32 * CELL,
                CELL,
                CELL,
            ];
            let over = self.panel.holds(self.cursor, at);
            let chosen = usize::try_from(chosen) == Ok(index);
            self.sprite(
                match (chosen, over) {
                    (true, _) => "loom/pattern_selected",
                    (_, true) => "loom/pattern_highlighted",
                    _ => "loom/pattern",
                },
                at,
            );
            // Gray, with the pattern in white.
            let flag = [at[0] + 4.5, at[1] + 2.0, 5.0, 10.0];
            self.flag(flag, 7, &[(id.clone(), 0)]);
            self.pointer |= over;
            if over && !chosen && self.press().is_some() {
                state.station.sound = Some("ui.loom.select_pattern");
                state.outbox.push(GamePacket::ContainerButtonClick {
                    container_id: self.around.menu,
                    button_id: index as i32,
                });
            }
        }
    }

    fn beacon(&mut self, state: &mut super::State, slots: &[ItemStack]) {
        let number = |at: usize| self.numbers.get(at).copied().unwrap_or(0);
        let heard = [number(0), number(1), number(2)];
        let station = &mut state.station;
        if station.heard.replace(heard) != Some(heard) {
            station.picked = [heard[1], heard[2]];
        }
        let levels = heard[0];
        for (x, key) in [(62.0, "primary"), (169.0, "secondary")] {
            let key = format!("block.minecraft.beacon.{key}");
            let text = crate::lang::translate(&key).unwrap_or_default();
            self.centred(x, 10.0, text);
        }
        for (name, x) in PAYMENTS {
            if let Some(stack) = stack(name, 1) {
                let [x, y, size, _] = self.panel.rect([x, 109.0, SLOT_SIZE, SLOT_SIZE]);
                let scale = self.panel.scale;
                common::push_item_icon(self.elements, x, y, size, scale, &stack);
            }
        }
        let [primary, secondary] = state.station.picked;
        let all: Vec<_> = (0..POWERS.len()).map(powers_of).collect();
        for (tier, powers) in all.iter().enumerate() {
            let left = 76.0 - (powers.len() as f32 * 24.0 - 2.0) / 2.0;
            for (place, (id, name)) in powers.iter().enumerate() {
                let id = *id;
                let at = (left + place as f32 * 24.0, 22.0 + tier as f32 * 25.0);
                let active = (tier as i16) < levels;
                if self.power(at, &effect(name), active, id == primary) {
                    state.station.picked[0] = id;
                }
                self.tell(at, name, "");
            }
        }
        let (regeneration, name) = REGENERATION;
        let name = &format!("minecraft:{name}");
        let at = (144.0, 47.0);
        if self.power(at, &effect(name), levels > 3, secondary == regeneration) {
            state.station.picked[1] = regeneration;
        }
        self.tell(at, name, "");
        // The power picked again, twice as strong.
        if let Some((id, name)) = all.iter().flatten().find(|(id, _)| *id == primary) {
            let id = *id;
            let at = (168.0, 47.0);
            if self.power(at, &effect(name), levels > 3, secondary == id) {
                state.station.picked[1] = id;
            }
            self.tell(at, name, " II");
        }
        let pays = has(slots.first()) && primary > 0;
        let button = |name: &str| path(&format!("sprites/container/beacon/{name}"));
        if self.power((164.0, 107.0), &button("confirm"), pays, false) {
            let [primary, secondary] = state.station.picked;
            state.outbox.push(GamePacket::SetBeacon {
                primary: wire_id(primary),
                secondary: wire_id(secondary),
            });
            state.closing = true;
            state.pressed = true;
        }
        if self.power((190.0, 107.0), &button("cancel"), true, false) {
            state.closing = true;
            state.pressed = true;
        }
        state.pressed |= state.station.picked != [primary, secondary];
    }

    /// One of a beacon's buttons; whether it was pressed.
    fn power(&mut self, (x, y): (f32, f32), icon: &str, active: bool, chosen: bool) -> bool {
        let rect = [x, y, 22.0, 22.0];
        let over = self.panel.holds(self.cursor, rect);
        self.sprite(
            match (active, chosen, over) {
                (false, ..) => "beacon/button_disabled",
                (_, true, _) => "beacon/button_selected",
                (.., true) => "beacon/button_highlighted",
                _ => "beacon/button",
            },
            rect,
        );
        self.tinted(icon, [x + 2.0, y + 2.0, 18.0, 18.0], WHOLE, [1.0; 4]);
        self.pointer |= over && active;
        over && active && !chosen && self.press().is_some()
    }

    fn tell(&mut self, (x, y): (f32, f32), effect: &str, more: &str) {
        if self.panel.holds(self.cursor, [x, y, 22.0, 22.0]) {
            let key = format!("effect.{}", effect.replace(':', "."));
            let name = crate::lang::translate(&key).unwrap_or(effect);
            let line = TooltipLine::new(format!("{name}{more}"), common::WHITE);
            self.tooltip = Some(vec![line]);
        }
    }

    fn centred(&mut self, x: f32, y: f32, text: &str) {
        let scale = FONT_SIZE * self.panel.scale;
        let width = (self.around.width)(text, scale);
        let [x, y, ..] = self.panel.rect([x, y, 0.0, 0.0]);
        self.elements.push(MenuElement::Text {
            x: x - width / 2.0,
            y,
            text: text.to_owned(),
            scale,
            color: common::rgb(0xE0_E0E0),
            centered: false,
        });
    }
}

/// An effect as the server reads it: by its own number up to 1.20.1, by its
/// place in the registry, one less, after.
fn wire_id(id: i16) -> Option<u32> {
    let id = u32::try_from(id).ok().filter(|id| *id > 0)?;
    Some(match crate::version::session_protocol() {
        ..=763 => id,
        _ => id - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_reads_as_a_screen() {
        for (name, row) in rows() {
            let row: super::super::Row = serde_json::from_value(row).unwrap();
            let slots = row.slots.len();
            let screen = super::super::RecordedScreen::new(row, &mut Vec::new());
            assert_eq!(screen.unwrap().slot_count(), slots, "{name}");
        }
    }

    #[test]
    fn the_hotbar_is_below_the_inventory() {
        let slots: Vec<_> = inventory(8.0, 84.0).collect();
        assert_eq!(slots[0], json!([8.0, 84.0, 9, true]));
        assert_eq!(slots[35], json!([152.0, 142.0, 8, true]));
    }

    #[test]
    fn a_loom_offers_nothing_without_a_dye() {
        use pomme_registry::builtin::ItemKind;
        let banner = ItemStack::new(ItemKind::WhiteBanner, 1);
        let dye = ItemStack::new(ItemKind::RedDye, 1);
        let none = ItemStack::Empty;
        assert!(patterns(&[banner.clone(), none.clone(), none.clone()]).is_empty());
        assert_eq!(patterns(&[banner, dye, none]).len(), 34);
    }
}
