//! What a Trading Post adds to the merchant screen: a search box, the seller
//! of the trade that is picked, and trades whose seller has gone.

use super::common::{FONT_SIZE, WHITE, hit_test, push_field_text};
use super::container::Panel;
use super::text_edit::{SystemClipboard, TextFieldState, TextInputEvent};
use crate::net::registry_holder::RegistryHolder;
use crate::net::translate::trading_post::Trader;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::trade::Offer;

/// Where the box is on the screen, and on the creative inventory's image that
/// it is cut from.
const BOX: [f32; 4] = [11.0, 4.0, 90.0, 12.0];
const BOX_IMAGE: [f32; 4] = [80.0, 4.0, 170.0, 16.0];
const IMAGE_SIZE: (f32, f32) = (195.0, 136.0);
const TEXT: (f32, f32) = (13.0, 6.0);
const TEXT_WIDTH: f32 = 80.0;
const MAX_LENGTH: usize = 50;
/// Over a trade whose seller has gone, under and above its items.
pub const GONE_UNDER: [f32; 4] = [1.0, 0.0, 0.0, 0.188];
pub const GONE_OVER: [f32; 4] = [1.0, 1.0, 1.0, 0.188];

pub struct Post {
    traders: Vec<Trader>,
    gone: Vec<i32>,
    /// Every offer, of which the screen lists those searched for. `None`
    /// until they come.
    all: Option<Vec<Offer>>,
    field: TextFieldState,
    pub focused: bool,
    /// The offer picked last, by its index in the server's list.
    pub picked: Option<i32>,
}

impl Post {
    pub fn new(traders: Vec<Trader>) -> Self {
        Self {
            traders,
            gone: Vec::new(),
            all: None,
            field: TextFieldState::new(MAX_LENGTH),
            focused: false,
            picked: None,
        }
    }

    /// Keeps the list that belongs to the post; whether `offers` was it. A
    /// later one is a single villager's news, which the mod ignores too.
    pub fn take_offers(&mut self, offers: &[Offer]) -> bool {
        let first = self.all.is_none();
        if first {
            self.all = Some(offers.to_vec());
        }
        first
    }

    pub fn lose(&mut self, gone: Vec<i32>) {
        self.gone.extend(gone);
    }

    /// Who sells the offer at `index` of the server's list.
    fn seller(&self, index: i32) -> Option<usize> {
        let mut end = 0;
        self.traders.iter().position(|trader| {
            end += trader.offers;
            index < end
        })
    }

    pub fn trader(&self, index: i32) -> Option<&Trader> {
        self.traders
            .get(self.seller(index)?)
            .filter(|trader| !self.gone.contains(&trader.id))
    }

    pub fn has_gone(&self, offer: &Offer) -> bool {
        self.trader(offer.index).is_none()
    }

    /// `notifyTrade`: the seller learns from it.
    pub fn sold(&mut self, index: i32, xp: i32) {
        if let Some(at) = self.seller(index) {
            self.traders[at].xp = self.traders[at].xp.saturating_add(xp);
        }
    }

    /// This frame's typing; the offers to list if it changed the search.
    /// `shown` has the uses counted since.
    pub fn typed(
        &mut self,
        events: &[TextInputEvent],
        shown: &[Offer],
        registries: &RegistryHolder,
        width_fn: &dyn Fn(&str) -> f32,
    ) -> Option<Vec<Offer>> {
        if !self.focused {
            return None;
        }
        let before = self.query();
        for event in events {
            self.field
                .handle(event, &mut SystemClipboard, TEXT_WIDTH, width_fn);
        }
        let query = self.query();
        if query == before {
            return None;
        }
        let all = self.all.as_mut()?;
        for offer in shown {
            if let Some(kept) = all.iter_mut().find(|kept| kept.index == offer.index) {
                kept.uses = offer.uses;
            }
        }
        let found = |offer: &&Offer| query.is_empty() || sells(offer, &query, registries);
        Some(all.iter().filter(found).cloned().collect())
    }

    fn query(&self) -> String {
        self.field.value().trim().to_lowercase()
    }

    /// A press anywhere moves the focus into the box or out of it.
    pub fn press(&mut self, panel: &Panel, cursor: (f32, f32)) {
        let [x, y, ..] = BOX;
        let focused = hit_test(cursor, panel.rect([x, y, TEXT_WIDTH + 2.0, BOX[3]]));
        if focused != self.focused {
            self.focused = focused;
            self.field.set_focused(focused);
        }
    }

    pub fn draw_search(
        &self,
        elements: &mut Vec<MenuElement>,
        panel: &Panel,
        text_width: &dyn Fn(&str, f32) -> f32,
    ) {
        let [x, y, w, h] = panel.rect(BOX);
        let (iw, ih) = IMAGE_SIZE;
        let [u0, v0, u1, v1] = BOX_IMAGE;
        elements.push(MenuElement::SubImage {
            x,
            y,
            w,
            h,
            sprite: SpriteId::CreativeSearchBackground,
            src_rect: [u0 / iw, v0 / ih, u1 / iw, v1 / ih],
            tint: WHITE,
        });
        if let Some(glass) = super::recorded_screen::search_icon() {
            panel.image(elements, glass, 0.0, 4.0, 16.0, 16.0);
        }
        let s = panel.scale;
        let fs = FONT_SIZE * s;
        let width = |text: &str| text_width(text, fs);
        let info = self.field.render_info(TEXT_WIDTH * s, self.focused, &width);
        let shown = &self.field.value()[info.display_start..info.display_end];
        let [tx, ty, tw, _] = panel.rect([TEXT.0, TEXT.1, TEXT_WIDTH, 0.0]);
        elements.push(MenuElement::ScissorPush { x: tx, y, w: tw, h });
        push_field_text(
            elements, &info, shown, None, tx, ty, fs, s, s, WHITE, None, &width,
        );
        elements.push(MenuElement::ScissorPop);
    }
}

/// Whether what `offer` takes or gives says `query` in its tooltip or its id.
fn sells(offer: &Offer, query: &str, registries: &RegistryHolder) -> bool {
    [offer.cost_a(), offer.cost_b(), offer.result.clone()]
        .iter()
        .filter_map(|stack| stack.as_present())
        .any(|stack| {
            stack.kind.to_str().contains(query)
                || super::chat::stack_tooltip_lines(stack, registries, false)
                    .iter()
                    .any(|line| {
                        let text: String = line.spans.iter().map(|span| &*span.text).collect();
                        text.to_lowercase().contains(query)
                    })
        })
}
