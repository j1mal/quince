//! How a fluid looks in a tank, from the pack's `fluids.json`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use super::{Spans, WHITE, argb32, spans};
use crate::renderer::pipelines::menu_overlay::SpriteId;

#[derive(Deserialize)]
struct Row {
    /// A text component.
    name: Value,
    texture: Option<String>,
    color: Option<i64>,
    /// What a tank says of it below its name and amount.
    #[serde(default)]
    tips: Vec<Value>,
}

pub(super) struct Look {
    pub name: Spans,
    pub tips: Vec<Spans>,
    pub sprite: Option<SpriteId>,
    pub color: [f32; 4],
    /// How much of the image its first frame is; the rest is animation.
    pub frame: f32,
}

static ROWS: LazyLock<HashMap<String, Row>> = LazyLock::new(|| {
    pomme_modpack::active()
        .and_then(|pack| pack.optional_table("fluids"))
        .unwrap_or_default()
});

/// The image files of the fluids, `mod:textures/...`.
pub(super) fn images() -> impl Iterator<Item = String> {
    ROWS.values()
        .filter_map(|row| file(row.texture.as_deref()?))
}

fn file(texture: &str) -> Option<String> {
    let (namespace, path) = texture.split_once(':')?;
    Some(format!("{namespace}:textures/{path}.png"))
}

pub(super) fn look(name: &str) -> Option<&'static Look> {
    static LOOKS: LazyLock<HashMap<&'static str, Look>> = LazyLock::new(|| {
        let looks = ROWS.iter().map(|(name, row)| {
            let file = row.texture.as_deref().and_then(file);
            let look = Look {
                name: spans(&row.name, WHITE),
                tips: row.tips.iter().map(|tip| spans(tip, WHITE)).collect(),
                frame: file.as_deref().map_or(1.0, first_frame),
                sprite: file.and_then(|file| crate::ui::recorded_screen::texture(&file)),
                color: row.color.map_or(WHITE, |color| argb32(color as u32)),
            };
            (name.as_str(), look)
        });
        looks.collect()
    });
    LOOKS.get(name)
}

fn first_frame(file: &str) -> f32 {
    match file {
        // The game's own aren't in the pack.
        "minecraft:textures/block/water_still.png" => 1.0 / 32.0,
        "minecraft:textures/block/lava_still.png" => 1.0 / 20.0,
        _ => {
            let path = format!("assets/{}", file.replacen(':', "/", 1));
            let bytes = pomme_modpack::active().and_then(|pack| pack.resource(&path).ok());
            bytes.and_then(|png| frame_of(&png)).unwrap_or(1.0)
        }
    }
}

/// The part of an animated image, whose square frames lie below each other,
/// that is its first one.
fn frame_of(png: &[u8]) -> Option<f32> {
    let side = |at: usize| {
        let bytes = png.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes)).filter(|&side| side > 0)
    };
    let (width, height) = (side(16)?, side(20)?);
    Some((width as f32 / height as f32).min(1.0))
}

/// Millibuckets as LDLib writes them in a tank: in buckets, cut to at most
/// one place after the point, and to none from ten on.
pub(super) fn buckets(amount: u64) -> String {
    const STEPS: [(u64, &str); 6] = [
        (1_000_000_000_000_000_000, "P"),
        (1_000_000_000_000_000, "T"),
        (1_000_000_000_000, "G"),
        (1_000_000_000, "M"),
        (1_000_000, "k"),
        (1_000, ""),
    ];
    let step = STEPS.iter().find(|(size, _)| amount >= *size);
    let Some((size, letter)) = step else {
        return format!("{amount}m");
    };
    let tenths = amount / (size / 10);
    match (tenths < 100, tenths % 10) {
        (true, tenth @ 1..) => format!("{}.{tenth}{letter}", tenths / 10),
        _ => format!("{}{letter}", tenths / 10),
    }
}

/// A number with a comma for each thousand.
pub(super) fn commas(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_short() {
        assert_eq!(buckets(250), "250m");
        assert_eq!(buckets(4000), "4");
        assert_eq!(buckets(16_500), "16");
        assert_eq!(buckets(1_500), "1.5");
        assert_eq!(buckets(64_000_000), "64k");
        assert_eq!(buckets(u64::MAX), "18P");
        assert_eq!(commas(1_234_567), "1,234,567");
        assert_eq!(commas(100), "100");
    }

    #[test]
    fn an_animation_shows_one_frame() {
        let mut png = vec![0; 16];
        png.extend(16u32.to_be_bytes());
        png.extend(512u32.to_be_bytes());
        assert_eq!(frame_of(&png), Some(1.0 / 32.0));
        assert_eq!(frame_of(&png[..20]), None);
    }
}
