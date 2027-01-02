//! What the pack's recipe viewer draws around a recipe's ingredients: boxes,
//! arrows, flames and text.

use std::collections::HashMap;

use pomme_item::ItemStackData;
use serde::Deserialize;

use super::{Ingredient, RawIngredient};
use crate::renderer::pipelines::menu_overlay::SpriteId;
use crate::resources::ResourceId;

/// The most pictures a pack's recipes may bring.
const MAX_TEXTURES: usize = 1024;

#[derive(Default, Deserialize)]
pub struct Drawing {
    #[serde(default)]
    pub images: Vec<Picture>,
    #[serde(default)]
    pub texts: Vec<Text>,
}

#[derive(Deserialize)]
pub struct Picture {
    #[serde(default)]
    texture: String,
    #[serde(skip)]
    pub sprite: Option<SpriteId>,
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    fill: Option<Fill>,
    /// For a frame, whose edges keep their size: left, right, top and bottom,
    /// then the picture's own width and height.
    pub edges: Option<[f32; 6]>,
    /// Drawn on top of the ingredients.
    #[serde(default)]
    pub over: bool,
}

#[derive(Deserialize)]
pub struct Text {
    pub text: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    color: i32,
    #[serde(default)]
    pub shadow: bool,
}

impl Text {
    pub fn color(&self) -> [f32; 4] {
        let [a, r, g, b] = self.color.to_be_bytes().map(|part| f32::from(part) / 255.0);
        // As the game's own text: one that is see-through to the last is a
        // colour without its alpha.
        [r, g, b, if a < 4.0 / 255.0 { 1.0 } else { a }]
    }
}

/// A picture that fills, or else empties, over and over: the side it starts
/// from, the milliseconds, and which of the two.
#[derive(Clone, Copy, Deserialize)]
struct Fill(Side, u32, bool);

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Picture {
    /// The part showing after `millis`, as its place and its part of the
    /// texture.
    pub fn at(&self, millis: u64) -> ([f32; 4], [f32; 4]) {
        let ([x, y, w, h], [u0, v0, u1, v1]) = (self.rect, self.uv);
        let Some(Fill(side, time, fills)) = self.fill else {
            return (self.rect, self.uv);
        };
        let length = match side {
            Side::Top | Side::Bottom => h,
            Side::Left | Side::Right => w,
        };
        if length < 1.0 || time == 0 {
            return (self.rect, self.uv);
        }
        // JEI's timer steps through 0 to `length`, both included.
        let gone = (millis % u64::from(time)) as f32 / time as f32;
        let step = (gone * (length + 1.0)).floor().min(length);
        let part = if fills { step } else { length - step } / length;
        let (du, dv) = ((u1 - u0) * part, (v1 - v0) * part);
        match side {
            Side::Top => ([x, y, w, h * part], [u0, v0, u1, v0 + dv]),
            Side::Bottom => (
                [x, y + h * (1.0 - part), w, h * part],
                [u0, v1 - dv, u1, v1],
            ),
            Side::Left => ([x, y, w * part, h], [u0, v0, u0 + du, v1]),
            Side::Right => (
                [x + w * (1.0 - part), y, w * part, h],
                [u1 - du, v0, u1, v1],
            ),
        }
    }
}

/// A category's picture for its tab.
pub struct Icon {
    pub size: [f32; 2],
    pub drawing: Drawing,
    pub item: Option<ItemStackData>,
}

#[derive(Deserialize)]
pub(super) struct RawIcon {
    width: f32,
    height: f32,
    #[serde(flatten)]
    drawing: Drawing,
    item: Option<RawIngredient>,
}

impl Icon {
    pub(super) fn new(raw: RawIcon) -> Self {
        let item = raw.item.and_then(super::ingredient);
        Self {
            size: [raw.width, raw.height],
            drawing: with_sprites(vec![raw.drawing]).pop().unwrap_or_default(),
            item: item.and_then(|item| match item {
                Ingredient::Item { stack, .. } => Some(stack),
                Ingredient::Other(_) => None,
            }),
        }
    }
}

/// Finds each picture's place among the loaded ones.
pub(super) fn with_sprites(mut drawings: Vec<Drawing>) -> Vec<Drawing> {
    let mut known = HashMap::new();
    for picture in drawings.iter_mut().flat_map(|drawing| &mut drawing.images) {
        let name = std::mem::take(&mut picture.texture);
        picture.sprite = *known
            .entry(name)
            .or_insert_with_key(|name| crate::ui::recorded_screen::texture(name));
    }
    drawings
}

/// The pictures recipes draw, which are loaded with the screens'.
pub fn textures() -> Vec<ResourceId> {
    let names: Vec<String> = pomme_modpack::active()
        .and_then(|pack| pack.optional_table("recipe_pictures"))
        .unwrap_or_default();
    let ids = names.iter().filter_map(|name| {
        let (namespace, path) = name.split_once(':')?;
        ResourceId::from_parts(namespace, path).ok()
    });
    ids.take(MAX_TEXTURES).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(fill: &str) -> Picture {
        let json = format!(r#"{{"rect": [10, 0, 20, 8], "uv": [0, 0, 1, 1], "fill": {fill}}}"#);
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn an_arrow_fills_from_its_side() {
        let arrow = picture(r#"["left", 2100, true]"#);
        assert_eq!(arrow.at(0).0, [10.0, 0.0, 0.0, 8.0]);
        assert_eq!(
            arrow.at(1050),
            ([10.0, 0.0, 10.0, 8.0], [0.0, 0.0, 0.5, 1.0])
        );
        assert_eq!(arrow.at(2099).0, [10.0, 0.0, 20.0, 8.0]);
        assert_eq!(arrow.at(2100).0, [10.0, 0.0, 0.0, 8.0]);
    }

    #[test]
    fn a_flame_burns_down() {
        let flame = picture(r#"["bottom", 900, false]"#);
        assert_eq!(flame.at(0).0, [10.0, 0.0, 20.0, 8.0]);
        assert_eq!(
            flame.at(400),
            ([10.0, 4.0, 20.0, 4.0], [0.0, 0.5, 1.0, 1.0])
        );
        assert_eq!(flame.at(899).0, [10.0, 8.0, 20.0, 0.0]);
    }

    #[test]
    fn one_that_stands_still_is_whole() {
        for still in ["null", r#"["left", 0, true]"#] {
            assert_eq!(picture(still).at(77).0, [10.0, 0.0, 20.0, 8.0]);
        }
    }

    #[test]
    fn text_without_alpha_is_solid() {
        let color = |color: i32| {
            let json = format!(r#"{{"text": "a", "x": 0, "y": 0, "color": {color}}}"#);
            serde_json::from_str::<Text>(&json).unwrap().color()
        };
        assert_eq!(color(0xff0000), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(color(-16777216), [0.0, 0.0, 0.0, 1.0]);
    }
}
