//! Globes (`GlobeBlockTileRenderer`): Supplementaries'. The block's model is
//! the stand alone. Each world has a globe of its own, which the server sends
//! as places in a palette. `globes` in `modded/compat/<mod>.json` says which
//! blocks they are, their palettes, and the textures of those with a name.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::io::Cursor;
use std::sync::{LazyLock, RwLock};

use glam::{Mat4, Vec3, vec3};
use pomme_protocol::codec::Reader;
use serde::Deserialize;
use simdnbt::owned::{Nbt, NbtCompound};

use super::bell::{Face, cube};
use super::block::BlockStateData;
use super::shown_items::y_rot;
use crate::chat_component::ComponentText;
use crate::net::NetworkEvent;
use crate::resources::{ResourceId, ResourceManager};

const CHANNEL: &str = "supplementaries:channel";
/// `ClientBoundSyncGlobeDataPacket`'s number, the second one registered.
const SYNC: u8 = 1;
const MAX_TEXT: usize = 1024;
/// The map's size: its columns are sent one by one.
const WIDTH: usize = 32;
const HEIGHT: usize = 16;
/// `GlobeManager` reads as many colours from a palette.
const COLORS: usize = 13;
/// What `TextureInstance` fills a map with first.
const UNKNOWN: [u8; 3] = [0x7f, 0xb2, 0x38];
/// The sheet of `createSpecialMesh`.
const SPECIAL: [f32; 2] = [32.0, 32.0];

#[derive(Deserialize)]
struct Globes {
    blocks: HashMap<String, Kind>,
    /// By a globe's name in lower case.
    named: HashMap<String, Named>,
}

#[derive(Deserialize)]
struct Kind {
    /// A picture whose colours are the palette, in reading order.
    palette: String,
    /// The texture once cut open with shears.
    sheared: String,
}

#[derive(Deserialize)]
struct Named {
    texture: String,
    #[serde(default)]
    flat: bool,
}

static GLOBES: LazyLock<Vec<Globes>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        globes: Option<Globes>,
    }
    if !cfg!(test) && pomme_modpack::active().is_none() {
        return Vec::new();
    }
    crate::compat::FILES
        .iter()
        .filter_map(|(_, json)| serde_json::from_str::<File>(json).ok()?.globes)
        .collect()
});

static PALETTES: LazyLock<RwLock<HashMap<String, Vec<[u8; 3]>>>> = LazyLock::new(Default::default);

fn kind(block: &str) -> Option<(&'static Globes, &'static Kind)> {
    GLOBES
        .iter()
        .find_map(|globes| Some((globes, globes.blocks.get(block)?)))
}

/// Every texture a globe may show, for them to load.
pub fn textures() -> impl Iterator<Item = &'static str> {
    GLOBES.iter().flat_map(|globes| {
        let sheared = globes.blocks.values().map(|kind| kind.sheared.as_str());
        let named = globes.named.values().map(|named| named.texture.as_str());
        sheared.chain(named)
    })
}

/// `GlobeManager.refreshColorsAndTextures`.
pub fn read_palettes(resources: &dyn ResourceManager) {
    let kinds = GLOBES.iter().flat_map(|globes| globes.blocks.values());
    let palettes = kinds
        .filter_map(|kind| Some((kind.palette.clone(), read_strip(resources, &kind.palette)?)))
        .collect();
    if let Ok(mut all) = PALETTES.write() {
        *all = palettes;
    }
}

/// The colours in the image `name`.
pub(super) fn read_strip(resources: &dyn ResourceManager, name: &str) -> Option<Vec<[u8; 3]>> {
    let (space, path) = name.split_once(':')?;
    let id = ResourceId::from_parts(space, path).ok()?;
    let image = crate::assets::load_resource_image(resources, &id).ok()?;
    Some(colors(&image.to_rgba8()))
}

/// `SpriteUtils.parsePaletteStrip`.
fn colors(image: &image::RgbaImage) -> Vec<[u8; 3]> {
    image
        .pixels()
        .filter(|pixel| pixel.0 != [0; 4])
        .map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]])
        .take(COLORS)
        .collect()
}

/// A world's map: by column, each texel's place in the palette.
#[derive(Clone, Debug, PartialEq)]
pub struct Map(Box<[[u8; HEIGHT]; WIDTH]>);

/// The event for a `custom_payload`, if it is the world's map.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(MAX_TEXT).ok()? != CHANNEL || data.u8().ok()? != SYNC {
        return None;
    }
    Some(read(&mut data).map(NetworkEvent::Globe))
}

fn read(data: &mut Reader) -> Result<Map, String> {
    let rest = data
        .bytes(data.remaining())
        .map_err(|error| error.to_string())?;
    let nbt = match simdnbt::owned::read(&mut Cursor::new(rest)) {
        Ok(Nbt::Some(nbt)) => nbt.as_compound(),
        Ok(Nbt::None) => return Err("no data".to_owned()),
        Err(error) => return Err(error.to_string()),
    };
    let mut map = Map(Box::new([[u8::MAX; HEIGHT]; WIDTH]));
    for (at, column) in map.0.iter_mut().enumerate() {
        let sent = nbt.byte_array(&format!("colors_{at}")).unwrap_or_default();
        for (texel, sent) in column.iter_mut().zip(sent) {
            *texel = *sent;
        }
    }
    Ok(map)
}

/// A globe that was set spinning, from `GlobeBlockTile.spin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spin {
    since: i64,
    /// How far it has yet to turn then, in degrees.
    yaw: f32,
}

impl Spin {
    /// Enough for any spin to end.
    const MOST_TICKS: i64 = 256;
    const MOST: f32 = 100_000.0;

    /// `GlobeBlockTile.triggerEvent`.
    pub fn from_event(old: Option<Self>, action_id: u8, time: i64) -> Option<Self> {
        let left = old.map_or(0.0, |old| old.after(time.saturating_sub(old.since)));
        (action_id == 1).then(|| Self {
            since: time,
            yaw: (left + 360.0 + 90.0).min(Self::MOST),
        })
    }

    /// `GlobeBlockTile.tick`, `ticks` times.
    fn after(self, ticks: i64) -> f32 {
        let ticks = ticks.clamp(0, Self::MOST_TICKS);
        (0..ticks).fold(self.yaw, |yaw, _| (yaw * 0.94 - 0.7).max(0.0))
    }

    fn at(self, time: i64, partial: f32) -> f32 {
        let ticks = time.saturating_sub(self.since);
        let (before, now) = (self.after(ticks.saturating_sub(1)), self.after(ticks));
        before + (now - before) * partial
    }
}

pub fn is_globe(block: &str) -> bool {
    kind(block).is_some()
}

/// The globe itself: faces with a texture, or with a colour each.
pub enum Look {
    Texture(&'static str, Vec<Face>),
    Map(Vec<(Face, [u8; 3])>),
}

/// The globe on `block`, from its corner, if it is one; `spin` is the time and
/// the part of a tick with it.
pub fn globe(
    block: &BlockStateData,
    nbt: &NbtCompound,
    map: Option<&Map>,
    spin: Option<Spin>,
    (time, partial): (i64, f32),
) -> Option<Look> {
    kind(block.id())?;
    let property = |name| block.properties().get(name);
    let rotation: u8 = property("rotation")?.parse().ok()?;
    let turned = (3.0 - f32::from(rotation.min(3))) * 90.0;
    let turned = turned + spin.map_or(0.0, |spin| spin.at(time, partial));
    let pose = Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_rotation_y((180.0 - y_rot(property("facing"))).to_radians())
        * Mat4::from_translation(vec3(0.0, 1.0 / 16.0, 0.0))
        * Mat4::from_rotation_x(22.5f32.to_radians())
        * Mat4::from_rotation_y(-turned.to_radians());
    ball(block.id(), nbt, map, pose)
}

/// `renderGlobe`: that of the block `name` with its middle at `pose`.
pub fn ball(name: &str, nbt: &NbtCompound, map: Option<&Map>, pose: Mat4) -> Option<Look> {
    let (globes, kind) = kind(name)?;
    let pose = pose * Mat4::from_rotation_x(PI) * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
    let ball = |sheet| cube(sheet, [0.0, 0.0], Vec3::splat(-4.0), [8.0; 3]);
    let sheared = nbt.byte("Sheared").is_some_and(|sheared| sheared != 0);
    let name = nbt.string("CustomName").map(|name| name.to_str());
    let name = name.map(|name| plain(&name).to_lowercase());
    let named = name.and_then(|name| globes.named.get(&name));
    Some(match named {
        _ if sheared => Look::Texture(&kind.sheared, placed(pose, cut_open())),
        Some(named) if named.flat => Look::Texture(&named.texture, placed(pose, flat())),
        Some(named) => Look::Texture(&named.texture, placed(pose, ball([32.0, 16.0]).into())),
        None => {
            let palettes = PALETTES.read().ok()?;
            let palette = palettes.get(&kind.palette)?;
            let color = |[u, v]: [f32; 2]| {
                let (x, y) = ((u * WIDTH as f32) as usize, (v * HEIGHT as f32) as usize);
                let place = map.and_then(|map| map.0.get(x)?.get(y));
                let color = place.and_then(|place| palette.get(usize::from(*place)));
                color.copied().unwrap_or(UNKNOWN)
            };
            let texels = ball([32.0, 16.0]).into_iter().flat_map(texels);
            let texels = texels.map(|(face, uv)| (face, color(uv)));
            let (faces, colors): (Vec<_>, Vec<_>) = texels.unzip();
            Look::Map(placed(pose, faces).into_iter().zip(colors).collect())
        }
    })
}

/// The text of a name as 1.20.1 saves it.
fn plain(name: &str) -> String {
    let json = serde_json::from_str(name).unwrap_or_default();
    crate::ui::text::component_from_json(&json).plain_text()
}

fn placed(pose: Mat4, faces: Vec<Face>) -> Vec<Face> {
    let place = |face: Face| Face {
        corners: face.corners.map(|(at, uv)| (pose.transform_point3(at), uv)),
        normal: pose.transform_vector3(face.normal).normalize_or_zero(),
    };
    faces.into_iter().map(place).collect()
}

/// `face`, 8 texels wide and high, in its texels, each with the middle of it
/// on the texture.
fn texels(face: Face) -> impl Iterator<Item = (Face, [f32; 2])> {
    const SIDE: usize = 8;
    let [a, b, c, d] = face.corners;
    let normal = face.normal;
    let at = move |x: f32, y: f32| {
        let (x, y) = (x / SIDE as f32, y / SIDE as f32);
        let mix = |a: f32, b: f32, c: f32, d: f32| {
            let (top, bottom) = (a + (b - a) * x, d + (c - d) * x);
            top + (bottom - top) * y
        };
        let place = a.0.lerp(b.0, x).lerp(d.0.lerp(c.0, x), y);
        (place, [0, 1].map(|i| mix(a.1[i], b.1[i], c.1[i], d.1[i])))
    };
    (0..SIDE * SIDE).map(move |i| {
        let (x, y) = ((i % SIDE) as f32, (i / SIDE) as f32);
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
        let corners = corners.map(|(dx, dy)| at(x + dx, y + dy));
        (Face { corners, normal }, at(x + 0.5, y + 0.5).1)
    })
}

/// `createSpecialMesh`'s "sheared".
fn cut_open() -> Vec<Face> {
    let half = cube(SPECIAL, [0.0, 0.0], Vec3::splat(-4.0), [8.0, 8.0, 4.0]);
    let quarter = cube(SPECIAL, [0.0, 12.0], vec3(0.0, -4.0, 0.0), [4.0, 8.0, 4.0]);
    half.into_iter().chain(quarter).collect()
}

/// `createSpecialMesh`'s "flat".
fn flat() -> Vec<Face> {
    [
        ([0.0, 0.0], vec3(-4.0, -4.0, -4.0), [8.0, 4.0, 8.0]),
        ([0.0, 13.0], vec3(-4.0, 0.0, -4.0), [8.0, 2.0, 8.0]),
        ([4.0, 23.0], vec3(-3.0, 2.0, -3.0), [6.0, 1.0, 6.0]),
        ([8.0, 24.0], vec3(-2.0, 3.0, -2.0), [4.0, 1.0, 4.0]),
    ]
    .into_iter()
    .flat_map(|(uv, from, size)| cube(SPECIAL, uv, from, size))
    .collect()
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::NbtTag;

    use super::*;

    fn message(map: NbtCompound) -> Vec<u8> {
        let mut bytes = Vec::new();
        pomme_protocol::wire::write_utf(&mut bytes, CHANNEL);
        bytes.push(SYNC);
        Nbt::new("".into(), map).write(&mut bytes);
        bytes
    }

    #[test]
    fn a_map_is_read_and_a_bad_one_is_not() {
        let mut map = NbtCompound::new();
        map.insert("colors_3", NbtTag::ByteArray(vec![7; 400]));
        map.insert("colors_4", NbtTag::ByteArray(vec![2]));
        let bytes = message(map);
        let Some(Ok(NetworkEvent::Globe(map))) = event(&bytes) else {
            panic!("no map");
        };
        assert_eq!(map.0[3], [7; HEIGHT]);
        assert_eq!((map.0[4][0], map.0[4][1]), (2, u8::MAX));
        for cut in 0..bytes.len() {
            let _ = event(&bytes[..cut]);
        }
    }

    #[test]
    fn a_spin_ends_where_it_began() {
        let spin = Spin::from_event(None, 1, 100);
        assert!(Spin::from_event(None, 2, 100).is_none());
        let at = |ticks: i64| spin.map(|spin| spin.at(100 + ticks, 0.0));
        assert_eq!(at(0), Some(450.0));
        assert!(at(20) < at(10));
        assert_eq!(at(200), Some(0.0));
        assert_eq!(spin.map(|spin| spin.at(i64::MAX, 0.5)), Some(0.0));
        let more = Spin::from_event(spin, 1, 101).map(|spin| spin.yaw);
        assert!(more.is_some_and(|yaw| yaw > 800.0));
    }

    #[test]
    fn a_face_comes_apart_into_its_texels() {
        for face in cube([32.0, 16.0], [0.0, 0.0], Vec3::splat(-4.0), [8.0; 3]) {
            let normal = face.normal;
            let all: Vec<_> = texels(face).collect();
            assert_eq!(all.len(), 64);
            let mut places: Vec<_> = all
                .iter()
                .map(|(_, [u, v])| ((u * 32.0) as usize, (v * 16.0) as usize))
                .collect();
            assert!(places.iter().all(|(x, y)| *x < WIDTH && *y < HEIGHT));
            places.sort_unstable();
            places.dedup();
            assert_eq!(places.len(), 64);
            for (texel, _) in all {
                let [a, b, c, _] = texel.corners.map(|(at, _)| at);
                assert!((b - a).cross(c - b).dot(normal) > 0.99);
            }
        }
    }

    #[test]
    fn a_name_may_be_any_text() {
        assert_eq!(plain(r#"{"text":"Flat"}"#), "Flat");
        assert_eq!(plain("\"Moon\""), "Moon");
        assert_eq!(plain("{"), "");
    }
}
