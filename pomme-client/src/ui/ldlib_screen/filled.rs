//! A filter in a cover or machine, which brings its own controls to the screen
//! while it is open. The export has each screen once with every filter that
//! fits; the server only says that there is something new in the group.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::Mutex;
use pomme_item::ItemStack;
use pomme_protocol::codec::Reader;
use serde_json::Value;

use super::wire::State;
use super::{Kind, MAX_DEPTH, RAW, Raw, Screen, kept, page, raw_child};
use crate::ui::recorded_screen::RecordedScreen;

/// Which of the filters that fit are in a screen, and were when it opened.
/// The menu numbers its slots by the second.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Form {
    now: Option<Fit>,
    opened: Option<Fit>,
}

/// One of the filters that fit in a screen.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Fit {
    filter: usize,
    /// GregTech loads a filter when it is first asked for. If that is as the
    /// screen opens, it adds the controls once more.
    twice: bool,
}

/// The screen `row` with a filter's controls in it twice. The slots from the
/// second on have later numbers, by `later`.
fn doubled(raw: &Raw, row: &Value, later: &mut u64, depth: usize) -> Option<Value> {
    if depth > MAX_DEPTH {
        return None;
    }
    let mut copy = row.as_object()?.clone();
    let slot = copy.get_mut("slotReference");
    if let Some(index) = slot.and_then(|slot| slot.get_mut("index")) {
        *index = index.as_u64()?.checked_add(*later)?.into();
    }
    let count = row.get("children").and_then(Value::as_array);
    let count = count.map_or(0, Vec::len);
    let mut children = Vec::with_capacity(count);
    for at in 0..count {
        children.push(doubled(raw, raw_child(raw, row, at)?, later, depth + 1)?);
    }
    if row.get("filled").and_then(Value::as_bool) == Some(true) {
        *later += children.iter().map(slots_in).sum::<u64>();
        for at in 0..count {
            children.push(doubled(raw, raw_child(raw, row, at)?, later, depth + 1)?);
        }
    }
    if count > 0 {
        copy.insert("children".to_owned(), children.into());
    }
    Some(copy.into())
}

/// How many menu slots a tree without numbered groups has.
fn slots_in(row: &Value) -> u64 {
    let below = row.get("children").and_then(Value::as_array);
    let below = below.into_iter().flatten().map(slots_in).sum::<u64>();
    u64::from(row.get("slotReference").is_some()) + below
}

/// Where a filter's controls are.
#[derive(Clone, Copy)]
pub struct Filled {
    /// The group, and the widget after the last in it.
    pub group: usize,
    pub end: usize,
    /// The menu slot the filter goes in.
    pub filter: Option<usize>,
}

impl Filled {
    fn has(&self, at: usize) -> bool {
        (self.group + 1..self.end).contains(&at)
    }
}

impl Screen {
    /// The same screen as it is in another form.
    fn formed(&self, form: Form) -> Option<&'static Screen> {
        type Made = HashMap<(usize, Form), Option<&'static Screen>>;
        static MADE: LazyLock<Mutex<Made>> = LazyLock::new(Default::default);
        if form == Form::default() {
            return page(self.place, 0);
        }
        if self.page != 0 {
            return None;
        }
        let root = |fit: Option<Fit>| {
            let screens = &RAW.screens;
            let Some(fit) = fit else {
                return Some(Cow::Borrowed(&screens.get(self.place)?.root));
            };
            let with = *screens.get(self.place)?.with.get(fit.filter)?;
            let root = &screens.get(with)?.root;
            match fit.twice {
                true => doubled(&RAW, root, &mut 0, 0).map(Cow::Owned),
                false => Some(Cow::Borrowed(root)),
            }
        };
        let made = |fit| Screen::new(&RAW, root(fit)?.as_ref());
        *MADE.lock().entry((self.place, form)).or_insert_with(|| {
            let mut screen = made(form.now)?;
            screen.number_as(&made(form.now)?, &made(form.opened)?);
            (screen.place, screen.with, screen.form) = (self.place, self.with, form);
            Some(kept(screen))
        })
    }

    /// The menu slots of its widgets, before and in the filter's controls.
    fn numbers(&self) -> [Vec<u16>; 2] {
        let mut numbers = [Vec::new(), Vec::new()];
        for (at, widget) in self.widgets.iter().enumerate() {
            if let Some(number) = widget.kind.slot() {
                let inside = self.filled.is_some_and(|filled| filled.has(at));
                numbers[usize::from(inside)].push(number);
            }
        }
        numbers
    }

    /// Gives its slots the numbers they have in a menu that `opened` so. The
    /// slots of a filter that came later take the places of one that went, or
    /// else follow the others. `own` is this screen with its own numbers.
    fn number_as(&mut self, own: &Screen, opened: &Screen) {
        let [outside, inside] = opened.numbers();
        let count = opened.menu.slot_count();
        let mut outside = outside.into_iter();
        let mut inside = inside.into_iter().chain(count as u16..);
        let mut slots = vec![None; count];
        let filled = self.filled;
        let filter = filled.and_then(|filled| filled.filter);
        let mut goes = None;
        for (at, widget) in self.widgets.iter_mut().enumerate() {
            let (Kind::Slot(number) | Kind::Forgets(number)) = &mut widget.kind else {
                continue;
            };
            let given = match filled.is_some_and(|filled| filled.has(at)) {
                true => inside.next(),
                false => outside.next(),
            };
            let Some(given) = given else { continue };
            let (old, new) = (usize::from(*number), usize::from(given));
            if slots.len() <= new {
                slots.resize(new + 1, None);
            }
            slots[new] = own.menu.inventory_of(old);
            if filter == Some(old) {
                goes = Some(new);
            }
            *number = given;
        }
        if let Some(filled) = &mut self.filled {
            filled.filter = goes;
        }
        let [w, h] = self.size;
        self.menu = RecordedScreen::of_slots(w, h, slots);
    }

    fn forms(&self) -> impl Iterator<Item = &'static Screen> {
        let opened = self.form.opened;
        (0..self.with).filter_map(move |filter| {
            let twice = false;
            let now = Some(Fit { filter, twice });
            self.formed(Form { now, opened })
        })
    }
}

impl State {
    /// The screen as it opens with `data`, which tells if a filter is in it.
    pub fn opened(screen: &'static Screen, data: &[u8]) -> (&'static Screen, Self) {
        if let Some(state) = Self::whole(screen, data) {
            return (screen, state);
        }
        let fits = [false, true].into_iter().flat_map(|twice| {
            let filters = 0..screen.with;
            filters.map(move |filter| Fit { filter, twice })
        });
        let with = fits.filter_map(|fit| {
            let (now, opened) = (Some(fit), Some(fit));
            let screen = screen.formed(Form { now, opened })?;
            Some((screen, Self::whole(screen, data)?))
        });
        let mut with = with;
        with.next()
            .unwrap_or_else(|| (screen, Self::new(screen, data)))
    }

    /// The same if `data` is all there is to this screen, and no more.
    fn whole(screen: &Screen, data: &[u8]) -> Option<Self> {
        let mut state = Self::empty(screen);
        let mut data = Reader::new(data);
        state.first(screen, 0, &mut data)?;
        (data.remaining() == 0).then_some(state)
    }

    /// Something new in the group `at`, as its child `number`: the controls of
    /// a filter, if they are what `data` is about.
    pub(super) fn refill(
        &mut self,
        screen: &Screen,
        at: usize,
        number: usize,
        data: &[u8],
    ) -> Option<()> {
        for next in screen.forms() {
            let mut state = self.moved(screen, next);
            let Some(&child) = (next.widgets.get(at)).and_then(|it| it.children.get(number)) else {
                continue;
            };
            let mut data = Reader::new(data);
            if state.first(next, child, &mut data).is_some() && data.remaining() == 0 {
                state.outbox = std::mem::take(&mut self.outbox);
                state.next = Some(next);
                *self = state;
                return Some(());
            }
        }
        None
    }

    /// Takes the filter's controls away once it is no longer in its slot.
    pub fn watch_filter(&mut self, screen: &Screen, slots: &[ItemStack]) {
        let filter = screen.filled.and_then(|filled| slots.get(filled.filter?));
        let (Some(filter), Some(_)) = (filter, screen.form.now) else {
            return;
        };
        if !filter.is_empty() {
            self.filter_seen = true;
        } else if self.filter_seen {
            let opened = screen.form.opened;
            if let Some(next) = screen.formed(Form { now: None, opened }) {
                let outbox = std::mem::take(&mut self.outbox);
                *self = self.moved(screen, next);
                (self.outbox, self.next) = (outbox, Some(next));
            }
        }
    }

    /// What is shown of `old`, for `new`, where only the filter's controls
    /// are others. What was being typed is left.
    pub(super) fn moved(&self, old: &Screen, new: &Screen) -> Self {
        let place = |at: usize| match (old.filled, new.filled) {
            (Some(old), _) if old.has(at) => None,
            (Some(old), Some(new)) if at >= old.end => Some(at - old.end + new.end),
            _ => Some(at),
        };
        let mut state = Self::empty(new);
        for (at, shows) in self.shows.iter().enumerate() {
            if let Some(own) = place(at).and_then(|at| state.shows.get_mut(at)) {
                *own = shows.clone();
            }
        }
        let scrolled = self.scrolled.iter();
        state.scrolled = scrolled
            .filter_map(|(&at, &down)| Some((place(at)?, down)))
            .collect();
        state.open = self.open.and_then(place);
        Self {
            cursor_count: self.cursor_count,
            pressed: self.pressed,
            before: self.before.clone(),
            block: self.block,
            side: self.side,
            channels: self.channels.clone(),
            listed: self.listed,
            channel: self.channel.clone(),
            scene: self.scene.clone(),
            fields: self.fields.clone(),
            waits: self.waits.clone(),
            ..state
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::screen;

    /// A slot for a filter, what it brings, and a slot of the player's.
    fn with(brings: &str, last: usize) -> super::Screen {
        let slot = r#""class": "SlotWidget", "rect": [0, 0, 18, 18]"#;
        screen(&format!(
            r#"{{"class": "WidgetGroup", "rect": [0, 0, 176, 166], "children": [
                {{{slot}, "slotReference": {{"index": 0, "place": 0}}, "filter": true}},
                {{"class": "WidgetGroup", "rect": [0, 0, 60, 60], "filled": true, "children": [{brings}]}},
                {{{slot}, "slotReference": {{"index": {last}, "place": 7}}, "isPlayerContainer": true}}]}}"#
        ))
    }
    const OWN: &str = r#"{"class": "SlotWidget", "rect": [0, 0, 18, 18],
        "slotReference": {"index": 1, "place": 0}}"#;

    #[test]
    fn a_filter_that_comes_later_has_the_last_slots() {
        let (bare, full) = (with("", 1), with(OWN, 2));
        let mut now = with(OWN, 2);
        now.number_as(&full, &bare);
        assert_eq!(now.numbers(), [vec![0, 1], vec![2]]);
        assert_eq!(now.menu.slot_count(), 3);
        assert_eq!(now.menu.slot_of_inventory(7), Some(1));
        assert_eq!(now.filled.unwrap().filter, Some(0));
    }

    #[test]
    fn a_filter_loaded_late_has_its_controls_twice() {
        let raw: super::Raw = serde_json::from_str(
            r#"{"groups": [{"slotReference": {"index": 1}}, {"children": [0, {"id": 1}]}]}"#,
        )
        .unwrap();
        let root = serde_json::json!({"children": [
            {"slotReference": {"index": 0}}, {"filled": true, "children": [1]},
            {"slotReference": {"index": 2, "place": 7}}]});
        let root = super::doubled(&raw, &root, &mut 0, 0).unwrap();
        let brings = |index: u32| serde_json::json!({"children": [{"slotReference": {"index": index}}, {"id": 1}]});
        let right = serde_json::json!({"children": [
            {"slotReference": {"index": 0}},
            {"filled": true, "children": [brings(1), brings(2)]},
            {"slotReference": {"index": 3, "place": 7}}]});
        assert_eq!(root, right);
    }

    #[test]
    fn a_filter_that_went_leaves_the_others_their_numbers() {
        let (bare, full) = (with("", 1), with(OWN, 2));
        let mut now = with("", 1);
        now.number_as(&bare, &full);
        assert_eq!(now.numbers(), [vec![0, 2], vec![]]);
        assert_eq!(now.menu.slot_of_inventory(7), Some(2));
    }
}
