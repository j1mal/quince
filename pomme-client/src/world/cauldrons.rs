//! Cauldrons of mods that hold more than water. Their model leaves the
//! surface out, as the block entity says what is in them: `cauldrons` in
//! `modded/compat/<mod>.json` lists the blocks and the fluids.

use std::collections::HashMap;
use std::sync::LazyLock;

use pomme_item::components::PotionContents;
use simdnbt::owned::NbtCompound;

use super::block::BlockStateData;
use crate::compat::FILES;

#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Cauldrons {
    /// The height of the surface at each `level`, in sixteenths.
    blocks: HashMap<String, Vec<u8>>,
    fluids: HashMap<String, Fluid>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fluid {
    texture: String,
    /// `RRGGBB`, unless the fluid has a colour of its own; without one it is
    /// never tinted.
    color: Option<String>,
    #[serde(default)]
    light: u8,
}

/// The surface to draw in a cauldron.
#[derive(Debug, PartialEq)]
pub struct Surface {
    /// Its name in the blocks atlas.
    pub texture: &'static str,
    pub color: u32,
    /// Out of 1.
    pub height: f32,
    pub light: u8,
}

/// `LiquidCauldronBlockTile`'s light with glow ink in it.
const GLOW_INK_LIGHT: u8 = 14;

static CAULDRONS: LazyLock<Cauldrons> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct File {
        #[serde(default)]
        cauldrons: Cauldrons,
    }
    let mut all = Cauldrons::default();
    if pomme_modpack::active().is_none() && !cfg!(test) {
        return all;
    }
    for (_, json) in FILES {
        if let Ok(file) = serde_json::from_str::<File>(json) {
            all.blocks.extend(file.cauldrons.blocks);
            all.fluids.extend(file.cauldrons.fluids);
        }
    }
    all
});

fn atlas_name(texture: &str) -> &str {
    texture.strip_prefix("minecraft:").unwrap_or(texture)
}

/// The surfaces' images, for the blocks atlas.
pub fn atlas_sprites<'a>() -> impl Iterator<Item = &'a str> {
    let fluids = CAULDRONS.fluids.values();
    fluids.map(|fluid| -> &'a str { atlas_name(&fluid.texture) })
}

/// Whether `block` is such a cauldron.
pub fn is_cauldron(block: &str) -> bool {
    CAULDRONS.blocks.contains_key(block)
}

/// What the cauldron `block` holds, `nbt` being its block entity's.
pub fn surface(block: &BlockStateData, nbt: &NbtCompound) -> Option<Surface> {
    let heights = CAULDRONS.blocks.get(block.id())?;
    let level: usize = block.properties().get("level")?.parse().ok()?;
    let height = *heights.get(level.checked_sub(1)?)?;
    held(nbt, f32::from(height) / 16.0)
}

fn held(nbt: &NbtCompound, height: f32) -> Option<Surface> {
    let held = nbt.compound("FluidHolder")?;
    let id = held.string("id").or_else(|| held.string("Fluid"))?;
    let fluid = CAULDRONS.fluids.get(&*id.to_str())?;
    let color = fluid.color.as_deref().map_or(0xFF_FFFF, |color| {
        let own = held.compound("tag").or_else(|| held.compound("NBT"));
        own.and_then(own_color)
            .or_else(|| u32::from_str_radix(color, 16).ok())
            .unwrap_or(0xFF_FFFF)
    });
    let ink = nbt.byte("glow_ink").is_some_and(|ink| ink != 0);
    Some(Surface {
        texture: atlas_name(&fluid.texture),
        color: color & 0xFF_FFFF,
        height,
        light: fluid.light.max(if ink { GLOW_INK_LIGHT } else { 0 }),
    })
}

/// The colour of a dye or a potion.
// TODO: the effects of a potion mixed in the cauldron, whose average it has.
fn own_color(tag: &NbtCompound) -> Option<u32> {
    let color = tag.int("color").or_else(|| tag.int("CustomPotionColor"));
    if let Some(color) = color {
        return Some(color as u32);
    }
    let name = tag.string("Potion")?.to_str();
    if let Some(potion) = crate::ui::pack_tooltips::potion(&name) {
        return Some(potion.color as u32);
    }
    let contents = PotionContents {
        potion: Some(
            name.strip_prefix("minecraft:")
                .unwrap_or(&name)
                .parse()
                .ok()?,
        ),
        custom_color: None,
        custom_effects: Vec::new(),
        custom_name: None,
    };
    Some(super::block::render_assets::potion_color(&contents))
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn holding(id: &str, tag: NbtCompound) -> NbtCompound {
        let held = vec![
            ("id".into(), NbtTag::String(id.into())),
            ("tag".into(), tag.into()),
        ];
        let held = NbtCompound::from_values(held);
        NbtCompound::from_values(vec![("FluidHolder".into(), held.into())])
    }

    #[test]
    fn a_dye_has_its_own_colour() {
        let red = NbtCompound::from_values(vec![("color".into(), NbtTag::Int(0xC0_30_20))]);
        let surface = held(&holding("amendments:dye", red), 0.5).unwrap();
        assert_eq!((surface.color, surface.light), (0xC0_30_20, 0));
        let plain = held(&holding("amendments:dye", NbtCompound::new()), 0.5).unwrap();
        assert_eq!(plain.color, 0x3F_76_E4);
    }

    #[test]
    fn what_we_do_not_know_shows_no_surface() {
        assert_eq!(held(&holding("other:fluid", NbtCompound::new()), 0.5), None);
        assert_eq!(held(&NbtCompound::new(), 0.5), None);
    }
}
