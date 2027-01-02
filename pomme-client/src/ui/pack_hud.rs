//! The status bars and effects as two mods show them, for a pack that has
//! them: Overflowing Bars, which stacks hearts and armour past one row in
//! colours and adds a toughness bar, and Stylish Effects, which lists the
//! effects with their time. Laid out as with Better MC's settings; the
//! pictures are the mods' own, from the pack.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::ItemStackData;

use super::common::{FONT_SIZE, SpansWidthFn, WHITE};
use super::pack_tooltips::armor_pictures;
use super::recorded_screen;
use super::text::TextSpan;
use crate::attribute::AttributeKind;
use crate::mob_effect::{self, ActiveMobEffects, MobEffectInstance};
use crate::pack_features::Feature;
use crate::player::LocalPlayer;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId, TooltipLine};
use crate::resources::ResourceId;
use crate::util::JavaRandom;

/// In the order of [`Sheet`].
const TEXTURES: [&str; 6] = [
    "minecraft:textures/gui/icons.png",
    "overflowingbars:textures/gui/icons.png",
    "overflowingbars:textures/font/tiny_numbers.png",
    "stylisheffects:textures/gui/mob_effect_background.png",
    "stylisheffects:textures/font/tiny_numbers.png",
    "farmersdelight:textures/gui/fd_icons.png",
];

/// Images of this module, which are added to the recorded screens'.
pub fn textures() -> Vec<ResourceId> {
    let mut worn: Vec<&str> = armor_pictures().values().map(String::as_str).collect();
    worn.sort_unstable();
    worn.dedup();
    let parse = |name: &str| {
        let (namespace, path) = name.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    };
    let sheets = TEXTURES.into_iter().chain(worn);
    let sheets = sheets.chain([super::shulker_tooltip::TEXTURE, super::item_marks::TEXTURE]);
    sheets.filter_map(parse).collect()
}

/// The picture of a worn item.
fn worn_picture(stack: &ItemStackData) -> Option<SpriteId> {
    static ALL: LazyLock<HashMap<&str, SpriteId>> = LazyLock::new(|| {
        let pictures = armor_pictures().iter();
        let sprite = |(item, name): (&'static String, &'static String)| {
            Some((item.as_str(), recorded_screen::texture(name)?))
        };
        pictures.filter_map(sprite).collect()
    });
    if ALL.is_empty() {
        return None;
    }
    let name = stack.kind.to_str();
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    ALL.get(name).copied()
}

#[derive(Clone, Copy)]
enum Sheet {
    /// 1.20.1's status icons.
    Icons,
    BarIcons,
    BarDigits,
    EffectBackground,
    EffectDigits,
    /// Farmer's Delight's gilded food.
    GildedFood,
}

impl Sheet {
    /// `None` without a pack's client export.
    fn sprite(self) -> Option<SpriteId> {
        static ALL: LazyLock<[Option<SpriteId>; 6]> =
            LazyLock::new(|| TEXTURES.map(recorded_screen::texture));
        ALL[self as usize]
    }
}

/// All of them are this wide and high.
const SHEET: f32 = 256.0;

const GRAY: [f32; 4] = [0.667, 0.667, 0.667, 1.0];
const ORANGE: [f32; 4] = [1.0, 0.647, 0.0, 1.0];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const ICON: f32 = 9.0;
const STRIDE: f32 = 8.0;
const ROW: f32 = 10.0;
/// Hearts, or half as many points, in a row.
const IN_ROW: i32 = 10;

const EFFECT_W: f32 = 29.0;
const EFFECT_H: f32 = 24.0;
/// Where the pack puts the effects while playing, and how opaque.
const HUD_EFFECTS_Y: f32 = 126.0;
const HUD_ALPHA: f32 = 0.85;
/// Ticks from which an effect's time isn't shown.
// TODO: a guess, from an effect of 80000 that has none.
const ENDLESS: i32 = 32767;

/// Whether the pack lists the effects itself.
pub fn lists_effects() -> bool {
    Feature::EffectList.is_on() && Sheet::EffectBackground.sprite().is_some()
}

/// `move_chat_above_armor` of Overflowing Bars: ten pixels for each row over
/// the hearts, also while none are shown (`ChatOffsetHelper`).
pub fn chat_lift(player: &LocalPlayer) -> f32 {
    if !Feature::Bars.is_on() {
        return 0.0;
    }
    let absorption = player.absorption;
    let two_hearts = absorption > 0.0 && player.max_health + absorption > 20.0;
    let mut rows = u8::from(two_hearts) + u8::from(player.armor > 0);
    // Toughness is on the other side, but starts at the same height.
    let toughness = player.attributes.value(AttributeKind::ArmorToughness);
    if rows == 0 && toughness.unwrap_or(0.0) >= 1.0 {
        rows = 1;
    }
    f32::from(rows) * 10.0
}

/// How the hearts look.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hearts {
    Normal,
    Poisoned,
    Withered,
}

/// What the bars show beyond vanilla's.
#[derive(Clone, Copy)]
pub struct Bars {
    toughness: i32,
    hearts: Hearts,
    hungry: bool,
    nourished: bool,
    /// Whether food heals now.
    healing: bool,
    saturation: f32,
    /// The worn armour's pictures, and how whole each is.
    worn: [Option<(SpriteId, f32)>; 4],
}

impl Bars {
    /// `None` without the mod.
    pub fn of_pack(player: &LocalPlayer) -> Option<Self> {
        if !Feature::Bars.is_on() {
            return None;
        }
        Sheet::BarIcons.sprite()?;
        Sheet::Icons.sprite()?;
        let has = |name: &str| {
            let effects = player.effects.sorted();
            let mut names = effects.iter().filter_map(|e| mob_effect::info(e.effect_id));
            names.any(|info| info.name == name)
        };
        let mut worn = [None; 4];
        for (place, stack) in worn.iter_mut().zip(player.inventory.armor_slots()) {
            *place = stack.as_present().and_then(|stack| {
                let whole = match stack.durability() {
                    Some((damage, max)) if max > 0 => 1.0 - damage as f32 / max as f32,
                    _ => 1.0,
                };
                Some((worn_picture(stack)?, whole))
            });
        }
        let toughness = player.attributes.value(AttributeKind::ArmorToughness);
        Some(Self {
            toughness: toughness.unwrap_or(0.0) as i32,
            hearts: if has("poison") {
                Hearts::Poisoned
            } else if has("wither") {
                Hearts::Withered
            } else {
                Hearts::Normal
            },
            hungry: has("hunger"),
            nourished: has("farmersdelight:nourishment"),
            healing: player.health > 0.0
                && player.health < player.max_health
                && player.saturation > 0.0,
            saturation: player.saturation,
            worn,
        })
    }

    /// Draws all but the food. `x` and `right` are the hotbar's edges and `y`
    /// the bottom of the lowest row, in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        self,
        elements: &mut Vec<MenuElement>,
        [x, right, y]: [f32; 3],
        (health, max_health, absorption): (f32, f32, f32),
        armor: i32,
        hardcore: bool,
        bubbles: bool,
        rng: &mut JavaRandom,
        gs: f32,
    ) {
        let mut pen = Pen { elements, gs };
        let points = |value: f32| value.ceil().clamp(0.0, 1e6) as i32;
        let (health, absorption) = (points(health), points(absorption));
        let top = y / gs - ICON;
        let left = x / gs;
        let shakes = health + absorption <= 4;
        let v = if hardcore { 45.0 } else { 0.0 };
        let half = |value: i32, i: i32| (value - i * 2).clamp(0, 2);

        let (above, below) = layers(health);
        let hearts = ((points(max_health) + 1) / 2).clamp(1, IN_ROW);
        for i in (0..hearts).rev() {
            let jump = if shakes { rng.next_int(2) as f32 } else { 0.0 };
            let at = [left + i as f32 * STRIDE, top + jump];
            pen.icon(Sheet::Icons, [16.0, v], at);
            self.heart(&mut pen, half(below, i), v, at);
            if self.hearts == Hearts::Normal {
                let v = if hardcore { 36.0 } else { 27.0 };
                match half(above, i) {
                    2 => pen.icon(Sheet::BarIcons, [0.0, v], at),
                    1 => pen.icon(Sheet::BarIcons, [9.0, v], at),
                    _ => {}
                }
            }
        }
        pen.rows(health, left, top);

        let mut top = top - ROW;
        if absorption > 0 {
            for i in 0..((absorption + 1) / 2).min(IN_ROW) {
                let at = [left + i as f32 * STRIDE, top];
                pen.icon(Sheet::Icons, [16.0, v], at);
                let half = half(absorption, i);
                if self.hearts == Hearts::Normal {
                    pen.icon(Sheet::Icons, [if half == 2 { 160.0 } else { 169.0 }, v], at);
                } else {
                    self.heart(&mut pen, half, v, at);
                }
            }
            pen.rows(absorption, left, top);
            top -= ROW;
        }

        pen.points(armor, 18.0, |i| [left + i * STRIDE, top]);
        pen.rows(armor, left, top);
        if armor > 0 {
            top -= ROW;
        }
        pen.worn(&self.worn, left, top);
        let above_food = y / gs - ICON - if bubbles { 2.0 * ROW } else { ROW };
        let right = right / gs - ICON;
        pen.points(self.toughness, 0.0, |i| [right - i * STRIDE, above_food]);
    }

    /// Draws the food, up to the hotbar's edge `right`.
    pub fn food(
        self,
        elements: &mut Vec<MenuElement>,
        [right, y]: [f32; 2],
        food: u32,
        tick: u64,
        rng: &mut JavaRandom,
        gs: f32,
    ) {
        let mut pen = Pen { elements, gs };
        let food = food.min(20) as i32;
        let at = |i: i32, jump: i32| {
            let x = right / gs - ICON - i as f32 * STRIDE;
            [x, y / gs - ICON + jump as f32]
        };
        let shakes = self.saturation <= 0.0 && tick.is_multiple_of(food as u64 * 3 + 1);
        let jump = |rng: &mut JavaRandom| if shakes { rng.next_int(3) - 1 } else { 0 };
        let (empty, full) = if self.hungry {
            (133.0, 88.0)
        } else {
            (16.0, 52.0)
        };
        let half = |i: i32| (food - i * 2).clamp(0, 2);
        for i in 0..IN_ROW {
            let at = at(i, jump(rng));
            pen.icon(Sheet::Icons, [empty, 27.0], at);
            match half(i) {
                2 => pen.icon(Sheet::Icons, [full, 27.0], at),
                1 => pen.icon(Sheet::Icons, [full + ICON, 27.0], at),
                _ => {}
            }
        }
        if !self.nourished {
            return;
        }
        // The mod shakes its own by itself. Regenerating by food, which it
        // marks, is on in this pack; a client isn't told that rule.
        let mut rng = JavaRandom::new((tick as i32).wrapping_mul(312871).into());
        let glow = if self.healing { 18.0 } else { 0.0 };
        for i in 0..IN_ROW {
            let at = at(i, jump(&mut rng));
            pen.icon(Sheet::GildedFood, [0.0, 0.0], at);
            match half(i) {
                2 => pen.icon(Sheet::GildedFood, [18.0 + glow, 0.0], at),
                1 => pen.icon(Sheet::GildedFood, [9.0 + glow, 0.0], at),
                _ => {}
            }
        }
    }

    fn heart(self, pen: &mut Pen<'_>, half: i32, v: f32, at: [f32; 2]) {
        let u = match self.hearts {
            Hearts::Normal => 52.0,
            Hearts::Poisoned => 88.0,
            Hearts::Withered => 124.0,
        };
        match half {
            2 => pen.icon(Sheet::Icons, [u, v], at),
            1 => pen.icon(Sheet::Icons, [u + ICON, v], at),
            _ => {}
        }
    }
}

/// The points of the topmost row, if there are several, and of the one under
/// it.
fn layers(points: i32) -> (i32, i32) {
    let row = IN_ROW * 2;
    if points <= row {
        return (0, points.max(0));
    }
    (points - (points - 1) / row * row, row)
}

struct Pen<'a> {
    elements: &'a mut Vec<MenuElement>,
    gs: f32,
}

impl Pen<'_> {
    fn part(
        &mut self,
        sheet: Sheet,
        [u, v]: [f32; 2],
        [w, h]: [f32; 2],
        [x, y]: [f32; 2],
        tint: [f32; 4],
    ) {
        let Some(sprite) = sheet.sprite() else {
            return;
        };
        let gs = self.gs;
        self.elements.push(MenuElement::SubImage {
            x: (x * gs).round(),
            y: (y * gs).round(),
            w: w * gs,
            h: h * gs,
            sprite,
            src_rect: [u / SHEET, v / SHEET, (u + w) / SHEET, (v + h) / SHEET],
            tint,
        });
    }

    fn icon(&mut self, sheet: Sheet, uv: [f32; 2], at: [f32; 2]) {
        self.part(sheet, uv, [ICON, ICON], at, WHITE);
    }

    /// A bar of the mod's own icons, in its sheet's row `v`; empty ones
    /// aren't shown.
    fn points(&mut self, points: i32, v: f32, at: impl Fn(f32) -> [f32; 2]) {
        let (above, below) = layers(points);
        for i in 0..IN_ROW {
            let half = |points: i32| (points - i * 2).clamp(0, 2);
            let u = match (half(above), half(below)) {
                (2, _) => 36.0,
                (1, _) => 27.0,
                (_, 2) => 18.0,
                (_, 1) => 9.0,
                _ => break,
            };
            self.icon(Sheet::BarIcons, [u, v], at(i as f32));
        }
    }

    /// The row of worn armour, with a bar under what is half broken.
    fn worn(&mut self, worn: &[Option<(SpriteId, f32)>], left: f32, y: f32) {
        const SIZE: [f32; 2] = [33.0, 9.0];
        let gs = self.gs;
        let pieces = worn.iter().enumerate();
        let pieces = pieces.filter_map(|(slot, piece)| Some((slot, (*piece)?)));
        for (place, (slot, (sprite, whole))) in pieces.enumerate() {
            let x = left + place as f32 * STRIDE;
            let u = slot as f32 * 8.0;
            self.elements.push(MenuElement::SubImage {
                x: (x * gs).round(),
                y: (y * gs).round(),
                w: 8.0 * gs,
                h: 8.0 * gs,
                sprite,
                src_rect: [u / SIZE[0], 0.0, (u + 8.0) / SIZE[0], 8.0 / SIZE[1]],
                tint: WHITE,
            });
            if whole >= 0.5 {
                continue;
            }
            let color = if whole > 0.25 { ORANGE } else { RED };
            let left = (6.0 * whole.max(0.0)).floor() + 1.0;
            for (w, color) in [(7.0, BLACK), (left, color)] {
                self.elements.push(MenuElement::Rect {
                    x: ((x + 1.0) * gs).round(),
                    y: ((y + 7.0) * gs).round(),
                    w: w * gs,
                    h: gs,
                    corner_radius: 0.0,
                    color,
                });
            }
        }
    }

    /// How many rows a bar at `x` would take, if several.
    fn rows(&mut self, points: i32, x: f32, y: f32) {
        let rows = (points + IN_ROW * 2 - 1) / (IN_ROW * 2);
        if rows > 1 {
            let x = x - 5.0;
            self.digits(Sheet::BarDigits, "x", [x, y + 4.0]);
            let text = rows.to_string();
            let x = x - text.len() as f32 * 4.0;
            self.digits(Sheet::BarDigits, &text, [x, y + 2.0]);
        }
    }

    /// Text of a mod's tiny digits, or an `x`, outlined.
    fn digits(&mut self, sheet: Sheet, text: &str, [x, y]: [f32; 2]) {
        for (dx, dy, tint) in outline(BLACK, WHITE) {
            for (i, glyph) in text.chars().enumerate() {
                let (uv, size) = match glyph.to_digit(10) {
                    Some(digit) => ([digit as f32 * 5.0, 0.0], [3.0, 5.0]),
                    None => ([0.0, 9.0], [3.0, 3.0]),
                };
                self.part(sheet, uv, size, [x + dx + i as f32 * 4.0, y + dy], tint);
            }
        }
    }

    /// One effect, in the mod's compact form, at `[x, y]`.
    fn effect(
        &mut self,
        effect: &MobEffectInstance,
        [x, y]: [f32; 2],
        alpha: f32,
        width: SpansWidthFn<'_>,
    ) {
        let shade = |color: [f32; 4]| [color[0], color[1], color[2], color[3] * alpha];
        let v = if effect.ambient { EFFECT_H } else { 0.0 };
        self.part(
            Sheet::EffectBackground,
            [152.0, v],
            [EFFECT_W, EFFECT_H],
            [x, y],
            shade(WHITE),
        );
        let gs = self.gs;
        self.elements.push(MenuElement::Image {
            x: (x + 5.0) * gs,
            y: (y + 2.0) * gs,
            w: 18.0 * gs,
            h: 18.0 * gs,
            sprite: SpriteId::MobEffect(effect.effect_id as u16),
            tint: shade([1.0, 1.0, 1.0, effect.icon_alpha()]),
        });
        // As in the inventory, only levels II to IX.
        if (1..9).contains(&effect.amplifier) {
            let level = (effect.amplifier + 1).to_string();
            let start = x + 27.0 - level.len() as f32 * 4.0;
            self.digits(Sheet::EffectDigits, &level, [start, y + 2.0]);
        }
        let time = duration(effect);
        let wide = width(&[TextSpan::new(time.clone(), WHITE)], FONT_SIZE);
        let start = x + ((EFFECT_W - wide) / 2.0).floor();
        for (dx, dy, color) in outline(shade(BLACK), shade(GRAY)) {
            self.elements.push(MenuElement::TextFlat {
                x: (start + dx) * gs,
                y: (y + 14.0 + dy) * gs,
                text: time.clone(),
                scale: FONT_SIZE * gs,
                color,
            });
        }
    }
}

/// Where to draw something to outline it, the thing itself last.
fn outline(edge: [f32; 4], fill: [f32; 4]) -> [(f32, f32, [f32; 4]); 5] {
    [
        (1.0, 0.0, edge),
        (-1.0, 0.0, edge),
        (0.0, 1.0, edge),
        (0.0, -1.0, edge),
        (0.0, 0.0, fill),
    ]
}

/// `StringUtil.formatTickDuration` as 1.20.1 has it.
fn duration(effect: &MobEffectInstance) -> String {
    if effect.duration < 0 || effect.duration >= ENDLESS {
        return "∞".to_owned();
    }
    let seconds = effect.duration / 20;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The soonest to end first, but endless ones before all.
fn sorted(effects: &ActiveMobEffects) -> Vec<MobEffectInstance> {
    let mut sorted = effects.sorted();
    let color = |e: &MobEffectInstance| mob_effect::info(e.effect_id).map_or(0, |info| info.color);
    sorted.sort_by_key(|effect| (effect.ambient, effect.duration, color(effect)));
    sorted
}

/// How far below the first each of `count` effects is, squeezed into
/// `height`.
fn effect_offsets(count: usize, height: f32) -> impl Fn(usize) -> f32 {
    let last = count.saturating_sub(1).max(1) as f32;
    let step = ((height - EFFECT_H) / last).floor();
    let full = EFFECT_H + 1.0;
    move |i| match i {
        0 => 0.0,
        i if step >= full => i as f32 * full,
        i => i as f32 * step.max(1.0),
    }
}

/// The effects while playing.
pub fn effects(
    elements: &mut Vec<MenuElement>,
    screen_h: f32,
    effects: &ActiveMobEffects,
    width: SpansWidthFn<'_>,
    gs: f32,
) {
    let mut shown = sorted(effects);
    shown.retain(|effect| effect.show_icon);
    let offset = effect_offsets(shown.len(), screen_h / gs - HUD_EFFECTS_Y + 1.0);
    let mut pen = Pen { elements, gs };
    for (i, effect) in shown.iter().enumerate() {
        pen.effect(effect, [1.0, HUD_EFFECTS_Y + offset(i)], HUD_ALPHA, width);
    }
}

/// The effects beside a screen whose panel has its top right corner at
/// `[x, y]` and is `height` high, in pixels; returns the hovered one's
/// tooltip.
pub fn effects_beside(
    elements: &mut Vec<MenuElement>,
    [x, y, height]: [f32; 3],
    cursor: (f32, f32),
    effects: &ActiveMobEffects,
    name: impl Fn(&MobEffectInstance) -> String,
    width: SpansWidthFn<'_>,
    gs: f32,
) -> Option<Vec<TooltipLine>> {
    let shown = sorted(effects);
    let offset = effect_offsets(shown.len(), height / gs);
    let mut pen = Pen { elements, gs };
    let (x, y) = (x / gs + 1.0, y / gs + 1.0);
    let mut hovered = None;
    for (i, effect) in shown.iter().enumerate() {
        let top = y + offset(i);
        pen.effect(effect, [x, top], 1.0, width);
        let (over, down) = (cursor.0 / gs - x, cursor.1 / gs - top);
        // A later one covers the ones before.
        if (0.0..EFFECT_W).contains(&over) && (0.0..EFFECT_H).contains(&down) {
            hovered = Some(effect);
        }
    }
    let line = |text, color| TooltipLine::from_spans(vec![TextSpan::new(text, color)]);
    hovered.map(|effect| vec![line(name(effect), WHITE), line(duration(effect), GRAY)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_past_a_row_lie_on_a_full_one() {
        assert_eq!(layers(0), (0, 0));
        assert_eq!(layers(20), (0, 20));
        assert_eq!(layers(21), (1, 20));
        assert_eq!(layers(40), (20, 20));
        assert_eq!(layers(41), (1, 20));
    }

    /// As seen in the real client.
    #[test]
    fn effects_are_squeezed_together() {
        let all = |count, height| {
            let offset = effect_offsets(count, height);
            (0..count).map(offset).collect::<Vec<_>>()
        };
        assert_eq!(all(2, 115.0), [0.0, 25.0]);
        assert_eq!(all(6, 115.0), [0.0, 18.0, 36.0, 54.0, 72.0, 90.0]);
        assert_eq!(all(12, 115.0)[11], 88.0);
        assert_eq!(all(11, 166.0)[10], 140.0);
    }

    #[test]
    fn durations_are_short() {
        let effect = |duration| MobEffectInstance {
            effect_id: 0,
            amplifier: 0,
            duration,
            ambient: false,
            show_icon: true,
        };
        assert_eq!(duration(&effect(205)), "0:10");
        assert_eq!(duration(&effect(6000)), "5:00");
        assert_eq!(duration(&effect(-1)), "∞");
    }
}
