//! Pictures of a screen that come and go with a fact, like the fire under a
//! heated pot: a recording only has them as they were then. They are `signs`
//! in `recorded_screens` in the mods' data files.

use std::collections::HashMap;

use super::{Fact, Image, RowImage, State, View};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::common;
use crate::ui::text::TextSpan;

/// As the mod's file has it.
#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    image: RowImage,
    fact: String,
    /// The values with which it is there.
    shown: Vec<String>,
    /// The translation keys of what is said at its place, by the value.
    #[serde(default)]
    tips: HashMap<String, String>,
}

impl Row {
    pub fn rect(&self) -> [f32; 4] {
        self.image.rect
    }
}

/// A number of the menu beside an item for what it counts.
#[derive(serde::Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Count {
    item: String,
    at: [f32; 2],
    number: usize,
    color: u32,
    /// Of a 0.
    none: u32,
}

pub(super) struct Sign {
    image: Image,
    fact: String,
    shown: Vec<String>,
    tips: HashMap<String, String>,
}

impl Sign {
    pub fn new(row: Row, place: &mut dyn FnMut(&str) -> Option<u16>) -> Option<Self> {
        Fact::parse(&row.fact)?;
        Some(Self {
            image: Image::new(row.image, place)?,
            fact: row.fact,
            shown: row.shown,
            tips: row.tips,
        })
    }

    pub fn fact(&self) -> &str {
        &self.fact
    }

    fn is_shown(&self, value: &str) -> bool {
        self.shown.iter().any(|shown| shown == value)
    }
}

impl View<'_> {
    pub(super) fn counts(&mut self) {
        for count in &self.screen.counts {
            let [x, y] = count.at;
            if let Some(stack) = crate::ui::mod_screens::stack(&count.item, 1) {
                self.item(x, y, &pomme_item::ItemStack::Present(stack));
            }
            let number = self.numbers.get(count.number).copied().unwrap_or(0).max(0);
            let color = if number > 0 { count.color } else { count.none };
            let text = number.to_string();
            let scale = common::FONT_SIZE * self.panel.scale;
            let width = (self.around.width)(&text, scale);
            let [x, y, ..] = self.panel.rect([x + 17.0, y + 9.0, 0.0, 0.0]);
            self.elements.push(MenuElement::Text {
                x: x - width,
                y,
                text,
                scale,
                color: common::rgb(color),
                centered: false,
            });
        }
    }

    pub(super) fn signs(&mut self, state: &State) {
        for sign in &self.screen.signs {
            let value = state.said.get(&sign.fact).map_or("", String::as_str);
            if sign.is_shown(value) {
                sign.image.push(self.elements, self.panel);
            }
            if let Some(tip) = sign.tips.get(value)
                && self.panel.holds(self.cursor, sign.image.rect)
            {
                let tip = crate::lang::translate(tip).unwrap_or(tip).to_owned();
                let span = TextSpan::new(tip, common::WHITE);
                self.tooltip = Some(vec![super::TooltipLine::from_spans(vec![span])]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_goes_with_its_fact() {
        let row: Row = serde_json::from_str(
            r#"{"image":{"texture":"a:b","rect":[1,2,3,4],"uv":[0,0,1,1]},
              "fact":"slot.5","shown":["false"]}"#,
        )
        .unwrap();
        let sign = Sign::new(row.clone(), &mut |_| Some(0)).unwrap();
        assert!(sign.is_shown("false") && !sign.is_shown("true") && !sign.is_shown(""));
        let unknown = Row {
            fact: "weather".to_owned(),
            ..row
        };
        assert!(Sign::new(unknown, &mut |_| Some(0)).is_none());
    }
}
