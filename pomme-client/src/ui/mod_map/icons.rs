//! What stands for a thing on the map: a mob's head from the pack's sheet
//! (`radar.json`), a player's with their name, a dropped item, or a dot.

use std::collections::HashMap;
use std::sync::LazyLock;

use glam::DVec3;
use pomme_item::ItemStackData;

use super::{BLACK, rect};
use crate::player::inventory::item_resource_name;
use crate::renderer::pipelines::menu_overlay::{MenuElement, SpriteId};
use crate::resources::ResourceId;
use crate::ui::common::{FONT_SIZE, TextWidthFn, WHITE, push_item_glyph};
use crate::ui::text::{TextSpan, legacy_format_spans};

/// The sheet's image.
const SHEET: &str = "pommeexport:textures/radar.png";
/// How far over or under the player things show, in blocks.
const REACH: f64 = 20.0;
const PLAYER_REACH: f64 = 2050.0;
/// What a head of eight pixels is wide, in the map's units.
const HEAD: f32 = 8.0;
/// An item is this wide.
const ITEM: f32 = 8.75;
/// The same for a picture of the sheet, without its outermost pixels.
const PICTURE: f32 = 31.0;

/// What a mark stands for, those drawn over others last.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Other,
    Item,
    Living,
    Player,
}

enum Look {
    Dot([f32; 3]),
    /// A place on the sheet, `[u0, v0, u1, v1]`.
    Picture(SpriteId, [f32; 4]),
    Item(Box<ItemStackData>),
    Player {
        uuid: uuid::Uuid,
        name: Option<String>,
    },
}

/// How marks are drawn.
pub struct Brush<'a> {
    /// Pixels a unit of the map takes.
    pub unit: f32,
    /// In a cave what fades gets see-through instead of dark.
    pub cave: bool,
    /// How wide a text is at a font size.
    pub width: &'a dyn Fn(&str, f32) -> f32,
}

/// A thing on the map.
pub struct Mark {
    pub at: DVec3,
    pub kind: Kind,
    /// How bright it is: what is far below fades.
    light: f32,
    look: Look,
}

impl Mark {
    /// Xaero's rules (`RadarColorHelper.getEntityHeightFade`) for something
    /// seen from `eye`; none for what is too far over or under it.
    fn new(at: DVec3, eye: f64, kind: Kind, look: Look) -> Option<Self> {
        let reach = match kind {
            Kind::Player => PLAYER_REACH,
            Kind::Other | Kind::Item | Kind::Living => REACH,
        };
        let below = eye - at.y;
        if below.is_nan() || below.abs() >= reach {
            return None;
        }
        let (left, far) = (reach - below, reach * 0.75);
        let light = if left <= far {
            (0.25 + 0.5 * left / far) as f32
        } else {
            1.0
        };
        Some(Self {
            at,
            kind,
            light,
            look,
        })
    }

    pub fn other(at: DVec3, eye: f64) -> Option<Self> {
        Self::new(at, eye, Kind::Other, Look::Dot([0.67, 0.0, 0.67]))
    }

    /// The mob `name`, as its entity type's id without `minecraft:`.
    pub fn mob(at: DVec3, eye: f64, name: &str) -> Option<Self> {
        let look = picture(name).map_or(Look::Dot([1.0, 1.0, 0.33]), |(sprite, place)| {
            Look::Picture(sprite, place)
        });
        Self::new(at, eye, Kind::Living, look)
    }

    pub fn item(at: DVec3, eye: f64, stack: Option<&ItemStackData>) -> Option<Self> {
        let look = match stack {
            Some(stack) => Look::Item(Box::new(stack.clone())),
            None => Look::Dot([1.0, 0.33, 0.33]),
        };
        Self::new(at, eye, Kind::Item, look)
    }

    pub fn player(at: DVec3, eye: f64, uuid: uuid::Uuid, name: Option<String>) -> Option<Self> {
        Self::new(at, eye, Kind::Player, Look::Player { uuid, name })
    }

    /// Draws it around `(x, y)`.
    pub fn draw(&self, elements: &mut Vec<MenuElement>, (x, y): (f32, f32), brush: &Brush) {
        let unit = brush.unit;
        let [x, y] = [x, y].map(f32::round);
        let (shade, alpha) = if brush.cave {
            (1.0, self.light)
        } else {
            (self.light, 1.0)
        };
        let tint = [shade, shade, shade, alpha];
        let square = |half: f32| [x - unit * half, y - unit * half, unit * half * 2.0];
        match &self.look {
            Look::Dot([r, g, b]) => push_dot(
                elements,
                (x, y),
                unit,
                [r * shade, g * shade, b * shade, alpha],
            ),
            Look::Picture(sprite, place) => {
                let [x, y, size] = square(PICTURE / 2.0);
                elements.push(MenuElement::SubImage {
                    x,
                    y,
                    w: size,
                    h: size,
                    sprite: *sprite,
                    src_rect: *place,
                    tint,
                });
            }
            Look::Item(stack) => {
                let [x, y, size] = square(ITEM / 2.0);
                let name = item_resource_name(stack.kind);
                push_item_glyph(elements, [x, y, size, size], name, Some(stack), None);
            }
            Look::Player { uuid, name } => {
                let [rim_x, rim_y, rim] = square(HEAD / 2.0 + 0.5);
                elements.push(rect([rim_x, rim_y, rim, rim], BLACK));
                let [head_x, head_y, size] = square(HEAD / 2.0);
                elements.push(MenuElement::SkinFace {
                    x: head_x,
                    y: head_y,
                    size,
                    uuid: uuid.to_string(),
                    tint,
                });
                if let Some(name) = name {
                    let pixel = (brush.unit * 0.5).round().max(1.0);
                    push_label(elements, (x, rim_y + rim), pixel, brush.width, name);
                }
            }
        }
    }
}

/// A line of text on its strip, whose top is at `y`, as Xaero's labels are.
pub(super) fn push_label(
    elements: &mut Vec<MenuElement>,
    (x, y): (f32, f32),
    pixel: f32,
    width: TextWidthFn<'_>,
    text: &str,
) {
    let spans = legacy_format_spans(&[TextSpan::new(text.to_owned(), WHITE)], true);
    let scale = FONT_SIZE * pixel;
    let wide: f32 = spans.iter().map(|span| width(&span.text, scale)).sum();
    let mut left = (x - wide / 2.0).round();
    elements.push(rect(
        [left - pixel * 2.0, y, wide + pixel * 3.0, pixel * 9.0],
        [0.0, 0.0, 0.0, 0.353],
    ));
    for span in spans {
        let wide = width(&span.text, scale);
        elements.push(MenuElement::TextFlat {
            x: left,
            y: y + pixel,
            text: span.text,
            scale,
            color: span.color,
        });
        left += wide;
    }
}

/// Xaero's round dot, yellow for a mob without a picture.
fn push_dot(elements: &mut Vec<MenuElement>, (x, y): (f32, f32), unit: f32, color: [f32; 4]) {
    for (half, flat, color) in [(2.0, 1.0, [0.0, 0.0, 0.0, color[3]]), (1.5, 0.5, color)] {
        let (half, flat) = (half * unit, flat * unit);
        elements.push(rect([x - half, y - flat, half * 2.0, flat * 2.0], color));
        elements.push(rect([x - flat, y - half, flat * 2.0, half * 2.0], color));
    }
}

#[derive(serde::Deserialize)]
struct Sheet {
    side: u32,
    columns: u32,
    rows: u32,
    icons: HashMap<String, u32>,
}

impl Sheet {
    /// Where the picture of `name` is, a pixel in from its edges.
    fn place(&self, name: &str) -> Option<[f32; 4]> {
        let index = *self.icons.get(name)?;
        let (column, row) = (
            index.checked_rem(self.columns)?,
            index.checked_div(self.columns)?,
        );
        if row >= self.rows || self.side < 3 {
            return None;
        }
        let inset = 1.0 / self.side as f32;
        let along = |at: u32, count: u32| {
            let at = at as f32;
            [
                (at + inset) / count as f32,
                (at + 1.0 - inset) / count as f32,
            ]
        };
        let ([u0, u1], [v0, v1]) = (along(column, self.columns), along(row, self.rows));
        Some([u0, v0, u1, v1])
    }
}

fn picture(name: &str) -> Option<(SpriteId, [f32; 4])> {
    static SHEET_OF_PACK: LazyLock<Option<(SpriteId, Sheet)>> = LazyLock::new(|| {
        let sheet = pomme_modpack::active()?.optional_table("radar")?;
        Some((crate::ui::recorded_screen::texture(SHEET)?, sheet))
    });
    let (sprite, sheet) = SHEET_OF_PACK.as_ref()?;
    Some((*sprite, sheet.place(name)?))
}

/// The sheet's image, which is loaded with the screens'.
pub fn texture() -> Option<ResourceId> {
    let pack = pomme_modpack::active()?;
    let (namespace, path) = SHEET.split_once(':')?;
    let id = ResourceId::from_parts(namespace, path).ok()?;
    pack.root().join("radar.json").exists().then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_far_below_fades_and_then_goes() {
        let light = |y: f64| Mark::other(DVec3::Y * y, 64.0).map(|mark| mark.light);
        assert_eq!(
            (light(64.0), light(60.0), light(80.0)),
            (Some(1.0), Some(1.0), Some(1.0))
        );
        assert_eq!(light(59.0), Some(0.75));
        assert!(light(45.0).is_some_and(|light| light < 0.3));
        assert_eq!(
            (light(44.0), light(84.0), light(f64::NAN)),
            (None, None, None)
        );
    }

    #[test]
    fn a_picture_is_found_on_the_sheet() {
        let sheet: Sheet = serde_json::from_str(
            r#"{"side":64,"columns":2,"rows":2,"icons":{"cow":0,"mod:pet":3,"far":9}}"#,
        )
        .unwrap();
        let inset = 1.0 / 128.0;
        assert_eq!(
            sheet.place("cow"),
            Some([inset, inset, 0.5 - inset, 0.5 - inset])
        );
        assert_eq!(
            sheet.place("mod:pet"),
            Some([0.5 + inset, 0.5 + inset, 1.0 - inset, 1.0 - inset])
        );
        assert_eq!((sheet.place("far"), sheet.place("none")), (None, None));
        let none = Sheet {
            columns: 0,
            ..sheet
        };
        assert_eq!(none.place("cow"), None);
    }
}
