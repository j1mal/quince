//! The buttons and tabs mods put on the player's inventory, and those that
//! lead back to it from their own screens: `inventory_buttons` in the mods'
//! data files. No recording has them, as the inventory is the game's own
//! screen, and what they do there is up to the client.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

use pomme_item::ItemStack;
use pomme_protocol::serverbound::GamePacket;

use super::press::{Fill, Message};
use super::{Image, View, place_of};
use crate::renderer::pipelines::menu_overlay::{MenuElement, TooltipLine};
use crate::resources::ResourceId;
use crate::ui::container::{ContainerInput, Panel};
use crate::ui::text::TextSpan;
use crate::ui::{common, pack_tooltips};

/// The player's own inventory among the screens.
pub const INVENTORY: &str = "inventory";
/// How long a tab takes to slide out.
const SLIDE_MS: f32 = 180.0;

#[derive(serde::Deserialize)]
struct Row {
    /// Where it is on each screen that has it.
    at: HashMap<String, [f32; 4]>,
    /// The menu it opens, on whose screen it leads back instead.
    to: String,
    /// What tells the server.
    #[serde(default)]
    opens: Vec<Message>,
    #[serde(default)]
    back: Vec<Message>,
    #[serde(flatten)]
    look: Look,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Look {
    /// Places in the texture, in its pixels: `from` as it is and pointed at.
    Picture {
        texture: String,
        size: [f32; 2],
        from: [[f32; 2]; 2],
    },
    /// Hangs out from under the window: all of it on its own screen, and on
    /// others when pointed at; else only its last `shows` pixels.
    Tab {
        texture: String,
        size: [f32; 2],
        /// Where its picture on its own screen and on others starts.
        tab: [[f32; 2]; 2],
        shows: f32,
    },
    /// A plain button with an item on it.
    Item { item: String, tips: Vec<String> },
}

static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    pack_tooltips::sections::<Vec<Row>>("inventory_buttons")
        .flatten()
        .collect()
});

/// The images drawn here, for the screens' own list of them.
pub fn textures() -> Vec<ResourceId> {
    let ids = ROWS.iter().filter_map(|row| match &row.look {
        Look::Picture { texture, .. } | Look::Tab { texture, .. } => {
            let (namespace, path) = texture.split_once(':')?;
            ResourceId::from_parts(namespace, path).ok()
        }
        Look::Item { .. } => None,
    });
    ids.collect()
}

/// Where a pressed one leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
    /// To a menu the server opens.
    Away,
    /// To the inventory.
    Back,
    /// To the quest book, which is the client's.
    Quests,
}

/// The menu `to` names, if it is the quest book.
const QUESTS: &str = "quests";

struct Link {
    row: &'static Row,
    rect: [f32; 4],
    /// How far out a tab is, from 0 to 1.
    out: f32,
}

/// The buttons of one screen.
#[derive(Default)]
pub struct State {
    screen: String,
    links: Vec<Link>,
    drawn: Option<Instant>,
}

/// What a frame's pointer did to them.
#[derive(Default)]
pub struct Pointed {
    pub over: bool,
    pub pressed: Option<(Leads, Vec<GamePacket>)>,
    pub tooltip: Option<Vec<TooltipLine>>,
}

impl State {
    pub fn of_screen(name: &str) -> Self {
        let links = ROWS.iter().filter_map(|row| {
            let rect = *row.at.get(name)?;
            let sound = rect.iter().all(|edge| edge.abs() <= 4096.0);
            sound.then_some(Link {
                row,
                rect,
                out: 0.0,
            })
        });
        Self {
            links: links.collect(),
            screen: name.to_owned(),
            drawn: None,
        }
    }

    /// Draws them; one pressed is not pressed for anything behind it.
    fn build(
        &mut self,
        elements: &mut Vec<MenuElement>,
        panel: &Panel,
        cursor: (f32, f32),
        pressed: bool,
        fill: &Fill,
    ) -> Pointed {
        let now = Instant::now();
        let since = self.drawn.replace(now);
        let since = since.map_or(0.0, |then| (now - then).as_secs_f32() * 1000.0);
        let mut pointed = Pointed::default();
        for link in &mut self.links {
            let row = link.row;
            let own = row.to == self.screen;
            let over = panel.holds(cursor, link.rect);
            let way = if over { since } else { -since };
            link.out = (link.out + way / SLIDE_MS).clamp(0.0, 1.0);
            let tooltip = link.push(elements, panel, cursor, own, over);
            if !over {
                continue;
            }
            pointed.over = true;
            pointed.tooltip = tooltip;
            // The tab of the open screen does nothing.
            let idle = own && matches!(row.look, Look::Tab { .. });
            if pressed && !idle {
                let (leads, messages) = match row.to.as_str() {
                    QUESTS => (Leads::Quests, &row.opens),
                    INVENTORY => (Leads::Back, &row.back),
                    _ if own => (Leads::Back, &row.back),
                    _ => (Leads::Away, &row.opens),
                };
                pointed.pressed = Some((leads, fill.messages(messages)));
            }
        }
        pointed
    }
}

impl Link {
    fn push(
        &self,
        elements: &mut Vec<MenuElement>,
        panel: &Panel,
        cursor: (f32, f32),
        own: bool,
        over: bool,
    ) -> Option<Vec<TooltipLine>> {
        let [x, y, w, h] = self.rect;
        let mut picture = |texture: &str, [tw, th]: [f32; 2], [u, v]: [f32; 2], h: f32| {
            let uv = [u / tw, v / th, (u + w) / tw, (v + h) / th];
            if let Some(texture) = place_of(texture) {
                let rect = [x, y, w, h];
                Image { texture, rect, uv }.push(elements, panel);
            }
        };
        match &self.row.look {
            Look::Picture {
                texture,
                size,
                from,
            } => picture(texture, *size, from[usize::from(over)], h),
            Look::Tab {
                texture,
                size,
                tab,
                shows,
            } => {
                let [u, v] = tab[usize::from(!own)];
                // It comes out from behind the window, its lower edge first.
                let shown = if own {
                    h
                } else {
                    tab_height(h, *shows, self.out)
                };
                picture(texture, *size, [u, v + h - shown], shown);
            }
            Look::Item { item, tips } => {
                let [x, y, w, h] = panel.rect(self.rect);
                let scale = panel.scale;
                common::push_button(elements, cursor, x, y, w, h, scale, 0.0, "", true);
                if let Some(stack) = crate::ui::mod_screens::stack(item, 1) {
                    let (x, y, size) = (x + 2.0 * scale, y + scale, 16.0 * scale);
                    common::push_item_icon(elements, x, y, size, scale, &stack);
                }
                let line = |tip: &String| {
                    let says = crate::lang::translate(tip).unwrap_or(tip);
                    TooltipLine::from_spans(vec![TextSpan::new(says.to_owned(), common::WHITE)])
                };
                return over.then(|| tips.iter().map(line).collect());
            }
        }
        None
    }
}

/// How much of a tab `h` high shows while it is `out`, in whole pixels.
fn tab_height(h: f32, shows: f32, out: f32) -> f32 {
    shows + ((h - shows) * out).trunc()
}

/// `input` without its presses.
pub(super) fn quiet(input: &ContainerInput) -> ContainerInput {
    ContainerInput {
        left_pressed: false,
        right_pressed: false,
        middle_pressed: false,
        mouse_pressed: false,
        ..*input
    }
}

/// Those on the player's own inventory, whose window is `panel`. A press they
/// take is gone from `input`.
pub fn on_inventory(
    state: &mut State,
    elements: &mut Vec<MenuElement>,
    panel: &Panel,
    cursor: (f32, f32),
    input: &mut ContainerInput,
    player: (uuid::Uuid, &str),
    carried: &ItemStack,
) -> Pointed {
    if state.screen != INVENTORY {
        *state = State::of_screen(INVENTORY);
    }
    let settings = HashMap::new();
    let fill = Fill {
        menu: 0,
        block: None,
        entity: None,
        player,
        cursor: carried,
        choice: None,
        right: false,
        shift: input.shift,
        control: false,
        settings: &settings,
    };
    let pointed = state.build(elements, panel, cursor, input.left_pressed, &fill);
    if pointed.over {
        *input = quiet(input);
    }
    pointed
}

impl View<'_> {
    /// Those on a mod's own screen.
    pub(super) fn links(&mut self, state: &mut super::State) {
        let pressed = self.input.left_pressed && !self.used;
        let mut links = std::mem::take(&mut state.links);
        let mut elements = std::mem::take(self.elements);
        let fill = self.fill(state, None, false);
        let pointed = links.build(&mut elements, self.panel, self.cursor, pressed, &fill);
        *self.elements = elements;
        state.links = links;
        self.pointer |= pointed.over;
        if let Some((leads, packets)) = pointed.pressed {
            self.used = true;
            state.pressed = true;
            state.back |= leads == Leads::Back;
            state.outbox.extend(packets);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::FILES;

    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        inventory_buttons: Vec<Row>,
    }

    fn rows(name: &str) -> Vec<Row> {
        let (_, json) = FILES.iter().find(|(id, _)| *id == name).unwrap();
        serde_json::from_str::<File>(json)
            .unwrap()
            .inventory_buttons
    }

    #[test]
    fn nothing_is_added_without_a_pack() {
        assert!(State::of_screen(INVENTORY).links.is_empty());
        assert!(textures().is_empty());
    }

    #[test]
    fn each_leads_to_a_menu_and_back() {
        for name in ["curios", "aether"] {
            let rows = rows(name);
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert!(row.at.contains_key(INVENTORY) && row.at.contains_key(&row.to));
            assert!(!row.opens.is_empty() && !row.back.is_empty());
        }
        let tabs = rows("blue_skies");
        assert_eq!(tabs[0].to, INVENTORY);
        assert!(tabs.iter().all(|tab| matches!(tab.look, Look::Tab { .. })));
        assert_eq!(rows("waybound")[0].to, QUESTS);
    }

    #[test]
    fn a_tab_slides_out_in_whole_pixels() {
        assert_eq!(tab_height(22.0, 4.0, 0.0), 4.0);
        assert_eq!(tab_height(22.0, 4.0, 0.51), 13.0);
        assert_eq!(tab_height(22.0, 4.0, 1.0), 22.0);
    }
}
