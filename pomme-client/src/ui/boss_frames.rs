//! Boss bars that mods draw in a frame of their own (`CustomBossBar`):
//! Mowzie's Mobs' and Cataclysm's. The server says on the mod's channel which
//! look a bar has; `boss_bars` in `modded/compat/<mod>.json` has the looks.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_protocol::codec::{DecodeResult, Reader};
use serde::Deserialize;

use super::boss_bar::{BossBar, BossBarOp};
use super::common::{self, FONT_SIZE, WHITE};
use super::text::TextSpan;
use crate::net::NetworkEvent;
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::resources::ResourceId;

const MAX_TEXT: usize = 256;
/// The width of a bar's image, whatever it has in it.
const SHEET: f32 = 256.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mod {
    channel: String,
    /// The message's number on the channel.
    message: u8,
    named: Naming,
    looks: HashMap<String, Look>,
}

/// What the message calls a look by.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Naming {
    /// Whether it is taken away, and else the boss's type.
    Entity,
    /// A number, -1 taking it away.
    Number,
}

/// How a bar looks, in the screen's units.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// An empty bar with the full one below it.
    base: String,
    /// What is drawn over the bar and its name.
    overlay: String,
    /// The height of one bar in `base`, and of all of it.
    height: f32,
    sheet: f32,
    width: f32,
    /// Where it is from vanilla's bar.
    at: [f32; 2],
    /// Where `overlay` is from that, and its size.
    overlay_at: [f32; 2],
    overlay_size: [f32; 2],
    /// How far below it the next bar is.
    pub step: f32,
    /// The name's `RRGGBB`.
    color: String,
}

static MODS: LazyLock<Vec<Mod>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        boss_bars: Option<Mod>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return Vec::new();
    }
    let read = |json| serde_json::from_str::<File>(json).ok()?.boss_bars;
    let files = crate::compat::FILES.iter();
    files.filter_map(|(_, json)| read(json)).collect()
});

/// The images of all looks.
pub(super) fn textures() -> Vec<ResourceId> {
    let looks = MODS.iter().flat_map(|from| from.looks.values());
    let names = looks.flat_map(|look| [&look.base, &look.overlay]);
    names
        .filter_map(|name| {
            let (namespace, path) = name.split_once(':')?;
            ResourceId::from_parts(namespace, path).ok()
        })
        .collect()
}

/// The event for a `custom_payload`, if it is about how a bar looks.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    if MODS.is_empty() {
        return None;
    }
    let mut data = Reader::new(payload);
    let channel = data.utf(MAX_TEXT).ok()?;
    let number = data.u8().ok()?;
    let from = MODS
        .iter()
        .find(|from| from.channel == channel && from.message == number)?;
    Some(read(from, &mut data).map_err(|error| error.to_string()))
}

fn read(from: &'static Mod, data: &mut Reader) -> DecodeResult<NetworkEvent> {
    let id = uuid::Uuid::from_u128(data.uuid()?);
    let name = match from.named {
        Naming::Entity if data.bool()? => None,
        Naming::Entity => Some(data.utf(MAX_TEXT)?.to_string()),
        Naming::Number => Some(data.i32()?.to_string()),
    };
    // One we don't know is left as vanilla's, as the mods do.
    let look = name.and_then(|name| from.looks.get(&name));
    Ok(NetworkEvent::BossBarUpdate {
        id,
        op: BossBarOp::Look(look),
    })
}

impl Look {
    fn name(&self, name: &[TextSpan]) -> Vec<TextSpan> {
        let color = u32::from_str_radix(&self.color, 16).unwrap_or(0xFF_FFFF);
        let [_, r, g, b] = color.to_be_bytes();
        let part = |part: u8| f32::from(part) / 255.0;
        let mut name = name.to_vec();
        for span in &mut name {
            // `withStyle` leaves a part's own colour alone.
            if span.color == WHITE {
                span.color = [part(r), part(g), part(b), 1.0];
            }
        }
        name
    }

    /// Draws `bar`, vanilla's being `y` units from the top.
    pub fn push(
        &self,
        elements: &mut Vec<MenuElement>,
        bar: &BossBar,
        y: f32,
        (screen_w, gs): (f32, f32),
    ) {
        let left = common::gui_half_width(screen_w, gs);
        let image = |name: &str, [x, y]: [f32; 2], [w, h]: [f32; 2], src_rect| {
            Some(MenuElement::SubImage {
                x: left + (x - 91.0) * gs,
                y: (y * gs).round(),
                w: w * gs,
                h: h * gs,
                sprite: super::recorded_screen::texture(name)?,
                src_rect,
                tint: WHITE,
            })
        };
        let at = [self.at[0], y + self.at[1]];
        let row = self.height / self.sheet;
        let bar_image = |width: f32, down: f32| {
            let part = [0.0, down * row, width / SHEET, (down + 1.0) * row];
            image(&self.base, at, [width, self.height], part)
        };
        elements.extend(bar_image(self.width, 0.0));
        let filled = (bar.progress().clamp(0.0, 1.0) * (self.width + 1.0)).floor();
        if filled > 0.0 {
            elements.extend(bar_image(filled, 1.0));
        }
        elements.push(MenuElement::McText {
            x: left,
            y: ((y - 9.0) * gs).round(),
            spans: self.name(&bar.name),
            scale: FONT_SIZE * gs,
            centered: true,
            shadow: true,
        });
        let over = [at[0] + self.overlay_at[0], at[1] + self.overlay_at[1]];
        let whole = [0.0, 0.0, 1.0, 1.0];
        elements.extend(image(&self.overlay, over, self.overlay_size, whole));
    }
}

#[cfg(test)]
mod tests {
    use pomme_protocol::wire::write_utf;

    use super::*;

    fn message(channel: &str, number: u8, rest: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        write_utf(&mut data, channel);
        data.push(number);
        data.extend([7; 16]);
        data.extend(rest);
        data
    }

    fn look(data: &[u8]) -> Option<&'static Look> {
        match event(data).unwrap().unwrap() {
            NetworkEvent::BossBarUpdate {
                op: BossBarOp::Look(look),
                ..
            } => look,
            _ => panic!("not a look"),
        }
    }

    #[test]
    fn mowzies_bars_go_by_the_boss() {
        let mut named = vec![0];
        write_utf(&mut named, "mowziesmobs:frostmaw");
        let data = message("mowziesmobs:net", 15, &named);
        assert!(look(&data).unwrap().base.contains("frostmaw"));
        assert!(look(&message("mowziesmobs:net", 15, &[1])).is_none());
        assert!(event(&message("mowziesmobs:net", 14, &[1])).is_none());
        assert!(
            event(&message("mowziesmobs:net", 15, &[]))
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn cataclysms_bars_go_by_number() {
        let numbered =
            |number: i32| look(&message("cataclysm:main_channel", 6, &number.to_be_bytes()));
        assert!(numbered(4).unwrap().overlay.contains("harbinger"));
        assert!(numbered(-1).is_none());
        assert!(numbered(11).is_none());
    }

    #[test]
    fn looks_have_sizes_and_colours() {
        assert_eq!(MODS.len(), 2);
        for look in MODS.iter().flat_map(|from| from.looks.values()) {
            assert!(look.height > 0.0 && look.sheet >= look.height * 2.0);
            assert!(look.step > 0.0);
            assert!(u32::from_str_radix(&look.color, 16).is_ok());
        }
    }
}
