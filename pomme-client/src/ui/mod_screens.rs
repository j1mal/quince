//! Screens Quince adds for a mod pack, such as the quest book.
//! They lie over the game like a server dialog and share this drawing layer,
//! which counts in GUI units.

use pomme_item::ItemStackData;
use pomme_registry::builtin::ItemKind;

use super::advancements::Advancements;
use super::common::{self, FONT_SIZE, LINE_HEIGHT, WHITE};
use super::mod_map::Map;
use super::mod_map::screen::Shown;
use super::quest_board::Board;
use super::quest_book::QuestBook;
use super::quest_party::Party;
use super::recipe_viewer::RecipeViewer;
use super::text::{TextSpan, legacy_format_spans};
use super::text_edit::TextInputEvent;
use super::waystones::{Here, Waystones};
use super::{quest_guild, quest_jobs};
use crate::net::registry_holder::RegistryHolder;
use crate::net::waybound::Journal;
use crate::player::recipe_fill::{Bench, Grid};
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId, TooltipLine};

pub const GRAY: [f32; 4] = [0.67, 0.67, 0.67, 1.0];
pub const YELLOW: [f32; 4] = [1.0, 0.85, 0.3, 1.0];

#[derive(Default)]
pub struct ModScreens {
    pub map: Map,
    pub jade: super::jade::Jade,
    pub quests: QuestBook,
    pub quests_open: bool,
    pub board: Option<Board>,
    /// Over the quest book.
    pub party: Option<Party>,
    /// Over the board or the party it was opened from.
    pub guild: Option<quest_guild::Window>,
    /// Over the board it was opened from.
    pub jobs: Option<quest_jobs::Window>,
    pub ready: super::quest_ready::Ready,
    pub boards: super::quest_way::Boards,
    pub advancements: Advancements,
    pub inventory_buttons: super::recorded_screen::links::State,
    pub recipes: RecipeViewer,
    pub old_recipes: crate::net::old_recipes::Waiting,
    pub dialogue: Option<super::dialogue::Conversation>,
    /// Over the open menu that it shows.
    pub waystones: Option<Waystones>,
    /// The same of a lectern's, or the one in hand.
    pub book: Option<super::book::Book>,
}

/// What a screen wants done outside it.
pub enum Action {
    Send(pomme_protocol::serverbound::GamePacket),
    /// Lay these ingredients in the open crafting grid.
    Fill(Box<Grid>),
    CloseMenu,
    Waystones(crate::net::waystones::Message),
    Sound(&'static str),
    /// A line over the hotbar.
    Say(String),
}

impl ModScreens {
    pub fn is_open(&self) -> bool {
        self.map.screen.is_some()
            || self.quests_open
            || self.board.is_some()
            || self.party.is_some()
            || self.guild.is_some()
            || self.jobs.is_some()
            || self.advancements.open
            || self.recipes.is_open()
            || self.dialogue.is_some()
            || self.waystones.is_some()
            || self.book.is_some()
    }

    /// Escape: closes the screen on top.
    pub fn escape(&mut self) {
        if self.map.screen.take().is_some() {
        } else if let Some(book) = &mut self.book {
            book.leaving = true;
        } else if self.recipes.is_open() {
            self.recipes.close();
        } else if let Some(dialogue) = &mut self.dialogue {
            dialogue.leaving = true;
        } else if let Some(waystones) = &mut self.waystones {
            waystones.leaving = true;
        } else if let Some(jobs) = &mut self.jobs {
            jobs.back();
        } else if let Some(guild) = &mut self.guild {
            guild.back();
        } else if let Some(board) = &mut self.board {
            board.back();
        } else if let Some(party) = &mut self.party {
            party.back();
        } else if self.advancements.open {
            self.advancements.open = false;
        } else {
            self.quests_open = self.quests.back();
        }
    }

    pub fn close(&mut self) {
        self.map.screen = None;
        self.recipes.close();
        self.quests_open = false;
        self.board = None;
        self.party = None;
        self.guild = None;
        self.jobs = None;
        self.advancements.open = false;
        self.dialogue = None;
        self.waystones = None;
        self.book = None;
    }

    /// Whether typing goes to the screen on top.
    pub fn wants_text(&self) -> bool {
        if let Some(book) = &self.book {
            return book.wants_text();
        }
        if self.recipes.is_open() {
            return self.recipes.typing();
        }
        if self.dialogue.is_none()
            && self.waystones.is_none()
            && let Some(jobs) = &self.jobs
        {
            return self.map.wants_text() || jobs.wants_text();
        }
        if self.dialogue.is_none()
            && self.waystones.is_none()
            && let Some(guild) = &self.guild
        {
            return self.map.wants_text() || guild.wants_text();
        }
        if self.dialogue.is_none() && self.waystones.is_none() && self.board.is_none() {
            let quests = self.party.is_none() && self.quests_open && self.quests.wants_text();
            let party = self.party.as_ref().is_some_and(Party::wants_text);
            return self.map.wants_text() || party || quests;
        }
        self.map.wants_text() || self.dialogue.is_none() && self.waystones.is_some()
    }

    pub fn build(
        &mut self,
        frame: &mut Frame,
        here: &Here,
        shown: &Shown,
        journal: &mut Journal,
        bench: Option<&Bench>,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.map.screen.is_some() {
            self.map.build_screen(frame, shown);
            self.finish(frame);
            return actions;
        }
        if self.book.is_none() && self.recipes.is_open() {
            let (w, h) = (frame.w * frame.gs, frame.h * frame.gs);
            super::container::push_transparent_background(frame.elements, w, h);
            self.recipes.build(frame, bench, &mut actions);
            self.finish(frame);
            return actions;
        }
        let others = self.book.is_some() || self.dialogue.is_some() || self.waystones.is_some();
        let picks = !others && self.jobs.as_ref().is_some_and(quest_jobs::Window::picks);
        if !self.advancements.open && !picks {
            frame.elements.push(MenuElement::BlurBackground);
        }
        // `Screen.renderBackground`, which Waybound draws over its blur.
        let over = self.board.is_some() || self.party.is_some() || self.advancements.open;
        let over = over || self.guild.is_some() || self.jobs.is_some();
        let journal_map = self.quests_open && !over && self.quests.has_map();
        if !others && !picks && !journal_map {
            let (w, h) = (frame.w * frame.gs, frame.h * frame.gs);
            super::container::push_transparent_background(frame.elements, w, h);
        }
        if let Some(book) = &mut self.book {
            if !book.build(frame, &mut actions) {
                self.book = None;
            }
        } else if let Some(dialogue) = &mut self.dialogue {
            if !dialogue.build(frame, &mut actions) {
                self.dialogue = None;
            }
        } else if let Some(waystones) = &mut self.waystones {
            waystones.build(frame, here, &mut actions);
        } else if let Some(jobs) = &mut self.jobs {
            if !jobs.build(frame, &mut actions) {
                // The server took the visit to the board for this one.
                self.jobs = None;
                self.board = None;
            }
        } else if let Some(guild) = &mut self.guild {
            if !guild.build(frame, journal, &mut actions) {
                self.guild = None;
            } else if std::mem::take(&mut guild.to_board) {
                if let Some(hall) = guild.hall() {
                    let board = super::quest_way::unpack(hall);
                    self.boards.remember(here.dimension, board);
                }
                if self.boards.show(here.dimension, here.at) {
                    self.close();
                } else {
                    let words = super::quest_board::t("guild.no_board", &[]);
                    actions.push(Action::Say(words));
                }
            }
        } else if let Some(board) = &mut self.board {
            if !board.build(frame, journal, &mut actions) {
                self.board = None;
            } else if std::mem::take(&mut board.to_guild) {
                self.guild = Some(quest_guild::Window::new(Some(board.position())));
            } else if std::mem::take(&mut board.to_jobs) {
                self.jobs = Some(quest_jobs::Window::new(board.session()));
            }
        } else if let Some(party) = &mut self.party {
            if !party.build(frame, journal, &mut actions) {
                self.party = None;
            } else if std::mem::take(&mut party.to_guild) {
                self.guild = Some(quest_guild::Window::new(None));
            }
        } else if self.advancements.open {
            self.advancements.build(frame);
        } else if self.quests_open {
            self.quests_open = self.quests.build(frame, journal, &mut actions);
            if std::mem::take(&mut self.quests.to_party) {
                self.party = Some(Party::new(journal.parties.version));
            }
        }
        self.finish(frame);
        actions
    }

    /// The item list beside an open inventory; true when it has the pointer.
    pub fn build_list(
        &mut self,
        frame: &mut Frame,
        panel_w: f32,
        taken: &[[f32; 4]],
        typed: &[TextInputEvent],
    ) -> bool {
        let over = self.recipes.build_list(frame, panel_w, taken, typed);
        self.finish(frame);
        over
    }

    fn finish(&mut self, frame: &mut Frame) {
        frame.finish();
        if let Some((kind, uses)) = frame.show.take() {
            self.recipes.show(kind, uses);
        }
    }
}

/// The pointer, over one frame.
#[derive(Clone, Copy, Default)]
pub struct Pointer {
    /// In GUI units.
    pub at: (f32, f32),
    pub clicked: bool,
    pub right_clicked: bool,
    pub held: bool,
    pub shift: bool,
    pub scroll: f32,
    /// The keys for an item's recipes and its uses.
    pub recipes: bool,
    pub uses: bool,
    /// The key that keeps an item or a recipe.
    pub marks: bool,
}

/// One frame's drawing, in GUI units.
pub struct Frame<'a> {
    pub elements: &'a mut Vec<MenuElement>,
    pub w: f32,
    pub h: f32,
    pub gs: f32,
    pub pointer: Pointer,
    pub registries: &'a RegistryHolder,
    pub advanced: bool,
    pub spans_width: &'a dyn Fn(&[TextSpan], f32) -> f32,
    /// What was typed since the last frame.
    pub typed: &'a [TextInputEvent],
    /// A click that something took, for its sound.
    pub pressed: bool,
    /// The item whose recipes, or uses, were asked for.
    show: Option<(ItemKind, bool)>,
    /// The item the key for bookmarks was pressed on.
    mark: Option<ItemStackData>,
    /// What is drawn is cut to this; so is the pointer's reach.
    clip: Option<[f32; 4]>,
    tooltip: Option<Vec<TooltipLine>>,
}

impl<'a> Frame<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        elements: &'a mut Vec<MenuElement>,
        (sw, sh, gs): (f32, f32, f32),
        mut pointer: Pointer,
        registries: &'a RegistryHolder,
        advanced: bool,
        spans_width: &'a dyn Fn(&[TextSpan], f32) -> f32,
    ) -> Self {
        pointer.at = (pointer.at.0 / gs, pointer.at.1 / gs);
        Self {
            elements,
            w: sw / gs,
            h: sh / gs,
            gs,
            pointer,
            registries,
            advanced,
            spans_width,
            typed: &[],
            pressed: false,
            show: None,
            mark: None,
            clip: None,
            tooltip: None,
        }
    }

    pub fn hovers(&self, rect: [f32; 4]) -> bool {
        common::hit_test(self.pointer.at, rect)
            && self
                .clip
                .is_none_or(|clip| common::hit_test(self.pointer.at, clip))
    }

    /// A click inside `rect`, which it uses up.
    pub fn clicks(&mut self, rect: [f32; 4]) -> bool {
        let clicked = self.pointer.clicked && self.hovers(rect);
        if clicked {
            self.pointer.clicked = false;
            self.pressed = true;
        }
        clicked
    }

    pub fn rect(&mut self, [x, y, w, h]: [f32; 4], color: [f32; 4]) {
        let gs = self.gs;
        self.elements.push(MenuElement::Rect {
            x: x * gs,
            y: y * gs,
            w: w * gs,
            h: h * gs,
            corner_radius: 0.0,
            color,
        });
    }

    /// A filled box with a one unit border.
    pub fn panel(&mut self, rect: [f32; 4], fill: [f32; 4], border: [f32; 4]) {
        let [x, y, w, h] = rect;
        self.rect(rect, border);
        self.rect([x + 1.0, y + 1.0, w - 2.0, h - 2.0], fill);
    }

    pub fn clipped(&mut self, rect: [f32; 4], draw: impl FnOnce(&mut Self)) {
        let gs = self.gs;
        let [x, y, w, h] = rect.map(|v| v * gs);
        self.elements.push(MenuElement::ScissorPush { x, y, w, h });
        let outer = self.clip.replace(rect);
        draw(self);
        self.clip = outer;
        self.elements.push(MenuElement::ScissorPop);
    }

    pub fn spans(&mut self, x: f32, y: f32, spans: Vec<TextSpan>) {
        self.elements.push(MenuElement::TextSpans {
            x: x * self.gs,
            y: y * self.gs,
            spans,
            scale: FONT_SIZE * self.gs,
            centered: false,
        });
    }

    /// One line, cut with dots to `max_w`.
    pub fn text(&mut self, x: f32, y: f32, max_w: f32, text: &str, color: [f32; 4]) {
        let mut line = legacy_format_spans(&[TextSpan::new(text.to_owned(), color)], true);
        let width = |line: &[TextSpan]| (self.spans_width)(line, FONT_SIZE);
        if width(&line) > max_w {
            while width(&line) > max_w - 6.0 {
                let Some(last) = line.last_mut() else {
                    break;
                };
                if last.text.pop().is_none() {
                    line.pop();
                }
            }
            match line.last_mut() {
                Some(last) => last.text.push_str("..."),
                None => return,
            }
        }
        self.spans(x, y, line);
    }

    /// One line in the game's own lettering, as a recording has it.
    pub fn line(&mut self, x: f32, y: f32, text: &str, color: [f32; 4], shadow: bool) {
        let spans = legacy_format_spans(&[TextSpan::new(text.to_owned(), color)], true);
        self.elements.push(MenuElement::McText {
            x: x * self.gs,
            y: y * self.gs,
            spans,
            scale: FONT_SIZE * self.gs,
            centered: false,
            shadow,
        });
    }

    /// A line with its shadow in the middle of `rect`, cut off there.
    pub fn centered(&mut self, rect: [f32; 4], text: &str, color: [f32; 4]) {
        let [x, y, w, h] = rect;
        let spans = [TextSpan::new(text.to_owned(), color)];
        let left = (w - (self.spans_width)(&spans, FONT_SIZE)) / 2.0;
        let down = ((h - 9.0) / 2.0).round();
        self.clipped(rect, |frame| {
            frame.line(x + left.max(0.0).floor(), y + down, text, color, true);
        });
    }

    /// The part `uv` of a picture, over `rect`.
    pub fn picture(&mut self, sprite: SpriteId, rect: [f32; 4], uv: [f32; 4]) {
        self.tinted(sprite, rect, uv, WHITE);
    }

    pub fn tinted(&mut self, sprite: SpriteId, rect: [f32; 4], uv: [f32; 4], tint: [f32; 4]) {
        let [x, y, w, h] = rect;
        let gs = self.gs;
        self.elements.push(MenuElement::SubImage {
            x: x * gs,
            y: y * gs,
            w: w * gs,
            h: h * gs,
            sprite,
            src_rect: uv,
            tint,
        });
    }

    /// Text over as many lines as it needs; returns the height they took.
    pub fn paragraph(&mut self, x: f32, y: f32, w: f32, text: &str, color: [f32; 4]) -> f32 {
        let mut height = 0.0;
        for part in text.split('\n') {
            for line in self.wrap(part, w, color) {
                self.spans(x, y + height, line);
                height += LINE_HEIGHT as f32;
            }
        }
        height
    }

    /// The lines `text` takes at a width of `w`.
    pub fn broken(&self, text: &str, w: f32) -> Vec<String> {
        let lines = self.wrap(text, w, WHITE).into_iter();
        let words = |line: Vec<TextSpan>| line.into_iter().map(|span| span.text).collect();
        lines.map(words).collect()
    }

    /// Never empty.
    pub fn wrap(&self, text: &str, w: f32, color: [f32; 4]) -> Vec<Vec<TextSpan>> {
        let spans = legacy_format_spans(&[TextSpan::new(text.to_owned(), color)], true);
        super::chat::wrap_spans(&spans, w, &|spans| (self.spans_width)(spans, FONT_SIZE))
    }

    pub fn icon(&mut self, x: f32, y: f32, size: f32, stack: &ItemStackData) {
        let gs = self.gs;
        common::push_item_icon(
            self.elements,
            x * gs,
            y * gs,
            size * gs,
            gs * size / 16.0,
            stack,
        );
    }

    /// An item with its tooltip, its recipes a click away.
    pub fn item(&mut self, x: f32, y: f32, stack: &ItemStackData) {
        let rect = [x, y, 16.0, 16.0];
        self.icon(x, y, 16.0, stack);
        if self.hovers(rect) {
            self.rect(rect, [1.0, 1.0, 1.0, 0.25]);
            self.tooltip = Some(super::chat::stack_tooltip_lines(
                stack,
                self.registries,
                self.advanced,
            ));
            if self.pointer.uses || self.pointer.right_clicked {
                self.show = Some((stack.kind, true));
            } else if self.pointer.recipes || self.pointer.clicked {
                self.show = Some((stack.kind, false));
            }
            self.pressed |= self.show.is_some();
            if self.pointer.marks {
                self.mark = Some(stack.clone());
            }
        }
        self.clicks(rect);
    }

    /// The item to keep, for the first that asks.
    pub fn take_mark(&mut self) -> Option<ItemStackData> {
        self.mark.take()
    }

    /// More lines for the tooltip there is.
    pub fn add_tooltip<'t>(&mut self, lines: impl Iterator<Item = &'t str>, color: [f32; 4]) {
        for line in lines {
            let spans = self.wrap(line, 200.0, color);
            let tooltip = self.tooltip.get_or_insert_default();
            tooltip.extend(spans.into_iter().map(TooltipLine::from_spans));
        }
    }

    pub fn tooltip(&mut self, lines: &[(&str, [f32; 4])]) {
        let mut out = Vec::new();
        for (text, color) in lines {
            for spans in self.wrap(text, 200.0, *color) {
                out.push(TooltipLine::from_spans(spans));
            }
        }
        self.tooltip = Some(out);
    }

    pub fn button(&mut self, [x, y, w, h]: [f32; 4], label: &str, enabled: bool) -> bool {
        let gs = self.gs;
        let at = (self.pointer.at.0 * gs, self.pointer.at.1 * gs);
        common::push_button(
            self.elements,
            at,
            x * gs,
            y * gs,
            w * gs,
            h * gs,
            gs,
            FONT_SIZE * gs,
            label,
            enabled,
        );
        enabled && self.clicks([x, y, w, h])
    }

    fn finish(&mut self) {
        if let Some(lines) = self.tooltip.take() {
            let gs = self.gs;
            let at = (self.pointer.at.0 * gs, self.pointer.at.1 * gs);
            let (w, h) = (self.w * gs, self.h * gs);
            common::push_tooltip_lines(self.elements, at, w, h, gs, lines);
        }
    }
}

/// `count` of the item called `name`, if the game has it.
pub fn stack(name: &str, count: i32) -> Option<ItemStackData> {
    let kind: ItemKind = name.parse().ok()?;
    (kind != ItemKind::Air).then(|| ItemStackData::new(kind, count.max(1)))
}

pub const TITLE: [f32; 4] = WHITE;
