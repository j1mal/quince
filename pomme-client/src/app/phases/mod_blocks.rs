//! What renderers of mods' block entities add to the block's model.

use std::cell::Cell;
use std::f32::consts::PI;

use glam::{DVec3, Mat4, Vec3, vec3};
use simdnbt::owned::NbtCompound;

use crate::position::BlockPos;
use crate::recipe::ItemTags;
use crate::renderer::chunk::atlas::AtlasUVMap;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::entity_model::pack_normal;
use crate::renderer::pipelines::custom_geometry::{
    CustomQuad, CustomRender, CustomTexture, CustomVertex,
};
use crate::renderer::pipelines::entity_renderer::dye_color_tint;
use crate::world::bell::{self, Face};
use crate::world::block::BlockStateData;
use crate::world::block_entity::{DYE_COLOR_NAMES, StoredBlockEntity};
use crate::world::cauldrons::Surface;
use crate::world::notice_boards::Pinned;
use crate::world::paintings::Piece;
use crate::world::shown_items::y_rot;
use crate::world::{
    blackboards, bubbles, clocks, flags, globes, hourglasses, jars, notice_boards, records,
    statues, wind_vanes,
};

/// `BlockEntityRenderer.getViewDistance`.
pub const VIEW_DISTANCE: f64 = 64.0;

/// The surface of what a cauldron at `origin` holds.
pub fn push_surface(
    quads: &mut Vec<CustomQuad>,
    atlas: &AtlasUVMap,
    surface: &Surface,
    origin: Vec3,
    light: LightLevels,
) {
    let sprite = atlas.get_region(surface.texture);
    let light = LightLevels::new(light.sky(), light.block().max(surface.light)).lane();
    let [_, r, g, b] = surface.color.to_be_bytes();
    let (near, far) = (2.0 / 16.0, 14.0 / 16.0);
    quads.push(CustomQuad {
        texture: CustomTexture::BlockAtlas,
        render: CustomRender::Translucent,
        corners: [(near, near), (near, far), (far, far), (far, near)].map(|(x, z)| CustomVertex {
            position: (origin + vec3(x, surface.height, z)).into(),
            uv: [
                sprite.u_min + (sprite.u_max - sprite.u_min) * x,
                sprite.v_min + (sprite.v_max - sprite.v_min) * z,
            ],
            color: [r, g, b, 255],
            normal: pack_normal(Vec3::Y),
            light,
        }),
    });
}

/// A bell's body, for Pomme too.
pub fn push_bell(
    quads: &mut Vec<CustomQuad>,
    atlas: &AtlasUVMap,
    faces: Vec<bell::Face>,
    origin: Vec3,
    light: LightLevels,
) {
    let sprite = atlas.get_region(bell::TEXTURE);
    for face in faces {
        quads.push(CustomQuad {
            texture: CustomTexture::BlockAtlas,
            render: CustomRender::Cutout,
            corners: face.corners.map(|(at, [u, v])| CustomVertex {
                position: (origin + at).into(),
                uv: [
                    sprite.u_min + (sprite.u_max - sprite.u_min) * u,
                    sprite.v_min + (sprite.v_max - sprite.v_min) * v,
                ],
                color: [255; 4],
                normal: pack_normal(face.normal),
                light: light.lane(),
            }),
        });
    }
}

/// What the jar `block` at `origin` is filled with, seen from `eye`. The sides
/// that face away are hidden (`entityTranslucentCull`).
pub fn push_fillings(
    quads: &mut Vec<CustomQuad>,
    atlas: &AtlasUVMap,
    (block, nbt, ticks): (&BlockStateData, &NbtCompound, f32),
    (origin, eye): (Vec3, Vec3),
    light: LightLevels,
) {
    let sand = hourglasses::sand(block, nbt, ticks);
    for filling in jars::fillings(block.id(), nbt).into_iter().chain(sand) {
        let sprite = atlas.get_region(filling.texture);
        let light = LightLevels::new(light.sky(), light.block().max(filling.light)).lane();
        let [_, r, g, b] = filling.color.to_be_bytes();
        let seen = |face: &&Face| (eye - origin - face.corners[0].0).dot(face.normal) > 0.0;
        quads.extend(filling.faces.iter().filter(seen).map(|face| CustomQuad {
            texture: CustomTexture::BlockAtlas,
            render: match filling.clear {
                true => CustomRender::Translucent,
                false => CustomRender::Cutout,
            },
            corners: face.corners.map(|(at, [u, v])| CustomVertex {
                position: (origin + at).into(),
                uv: [
                    sprite.u_min + (sprite.u_max - sprite.u_min) * u,
                    sprite.v_min + (sprite.v_max - sprite.v_min) * v,
                ],
                color: [r, g, b, 255],
                normal: pack_normal(face.normal),
                light,
            }),
        }));
    }
}

/// The sides of a bubble block at `origin` that face `eye`.
pub fn push_bubble(
    quads: &mut Vec<CustomQuad>,
    atlas: &AtlasUVMap,
    (texture, sides): &(&str, [bubbles::Side; 6]),
    (origin, eye): (Vec3, Vec3),
    light: LightLevels,
) {
    let sprite = atlas.get_region(texture);
    for side in sides {
        let [a, b, c, d] = side.map(|(at, ..)| at);
        let middle = (a + b + c + d) / 4.0;
        let out = middle - Vec3::splat(0.5);
        if (eye - origin - middle).dot(out) <= 0.0 {
            continue;
        }
        quads.push(CustomQuad {
            texture: CustomTexture::BlockAtlas,
            render: CustomRender::Translucent,
            corners: side.map(|(at, [u, v], [r, g, b])| CustomVertex {
                position: (origin + at).into(),
                uv: [
                    sprite.u_min + (sprite.u_max - sprite.u_min) * u,
                    sprite.v_min + (sprite.v_max - sprite.v_min) * v,
                ],
                color: [r, g, b, 255],
                normal: pack_normal(out),
                light: light.lane(),
            }),
        });
    }
}

/// Every texture that [`push_figures`] may use.
pub fn figure_textures() -> impl Iterator<Item = String> {
    let named = globes::textures().chain(statues::textures());
    let named = named.chain(clocks::textures()).chain(jars::textures());
    let named = named.chain(blackboards::textures());
    let named = named
        .chain(wind_vanes::textures())
        .chain(notice_boards::textures());
    named.map(str::to_owned).chain(flags::textures())
}

/// What a flag, a globe or a statue depends on besides itself.
pub struct Surroundings<'a> {
    pub globe: Option<&'a globes::Map>,
    pub tags: &'a ItemTags,
    pub time: i64,
    pub partial_tick: f32,
    pub clock: clocks::Time,
    /// The time in the real world.
    pub millis: i64,
    /// How many caught mobs of mods this frame has drawn.
    pub caught: &'a Cell<usize>,
    pub has_texture: &'a dyn Fn(&CustomTexture) -> bool,
}

/// The cloth of a flag, the ball of a globe, the figure of a statue, the
/// hands of a clock or the record on a jukebox, if the block is one that is
/// `near` enough to be drawn.
pub fn push_figures(
    quads: &mut Vec<CustomQuad>,
    (block, pos, entity): (&BlockStateData, BlockPos, &StoredBlockEntity),
    around: &Surroundings,
    origin: Vec3,
    light: impl Fn([i32; 3]) -> LightLevels,
    near: impl Fn(f64) -> bool,
) {
    let record = records::record(
        block,
        &entity.nbt,
        around.has_texture,
        (around.time, around.partial_tick),
    );
    // A record lies on its block, and is lit as what is above it.
    let light = match entity.pinned {
        Some(Pinned::Pattern { glows: true, .. }) => LightLevels::FULL_BRIGHT,
        Some(_) => light(notice_boards::lit_from(block, [pos.x, pos.y, pos.z])),
        None => light([pos.x, pos.y + i32::from(record.is_some()), pos.z]),
    };
    let now = (around.time, around.partial_tick);
    if let Some(strokes) = blackboards::drawing(block.id(), block.properties(), &entity.nbt) {
        if near(blackboards::VIEW_DISTANCE) {
            push_strokes(quads, &strokes, origin, light);
        }
        return;
    }
    if let Some(caught) = &entity.caught
        && jars::holds_mobs(block.id())
        && near(jars::VIEW_DISTANCE)
        && around.caught.get() < jars::MOST_MOBS
    {
        let posed = caught.posed(y_rot(block.properties().get("facing")), now);
        around
            .caught
            .set(around.caught.get() + usize::from(!posed.is_empty()));
        for quad in &posed {
            super::non_living::push_recorded(quads, quad, origin, light, false);
        }
    }
    let mut push_as = |texture: CustomTexture, faces: &[Face], render, color: [u8; 3]| {
        let [r, g, b] = color;
        quads.extend(faces.iter().map(|face| CustomQuad {
            texture: texture.clone(),
            render,
            corners: face.corners.map(|(at, uv)| CustomVertex {
                position: (origin + at).into(),
                uv,
                color: [r, g, b, 255],
                normal: pack_normal(face.normal),
                light: light.lane(),
            }),
        }));
    };
    if let Some((texture, face)) = record {
        if near(records::VIEW_DISTANCE) {
            push_as(texture, &[face], CustomRender::Cutout, [255; 3]);
        }
        return;
    }
    let mut push = |texture: Option<&str>, faces: &[Face], render, color| {
        let texture = match texture {
            Some(name) => crate::entity::recorded::texture_index(name).map(CustomTexture::Recorded),
            None => Some(CustomTexture::White),
        };
        if let Some(texture) = texture {
            push_as(texture, faces, render, color);
        }
    };
    if let Some(Pinned::Pattern { texture, color, .. }) = entity.pinned
        && let Some(front) = notice_boards::front(block)
        && near(notice_boards::VIEW_DISTANCE)
    {
        let face = notice_boards::pattern_face(front);
        push(Some(texture), &[face], CustomRender::Translucent, color);
        return;
    }
    let mut push_look = |look: globes::Look| match look {
        globes::Look::Texture(name, faces) => {
            push(Some(name), &faces, CustomRender::Cutout, [255; 3]);
        }
        globes::Look::Map(texels) => {
            for (face, color) in texels {
                push(None, &[face], CustomRender::Cutout, color);
            }
        }
    };
    let nbt = &entity.nbt;
    if globes::is_globe(block.id()) {
        if near(VIEW_DISTANCE)
            && let Some(look) = globes::globe(block, nbt, around.globe, entity.spin, now)
        {
            push_look(look);
        }
    } else if let Some(shown) =
        statues::figure((block.id(), block.properties()), nbt, around.tags, now)
    {
        if !near(statues::VIEW_DISTANCE) {
            return;
        }
        if let Some((name, data, pose)) = shown.globe
            && let Some(look) = globes::ball(&name, &data, around.globe, pose)
        {
            push_look(look);
        }
        let render = CustomRender::CutoutNoCull;
        push(Some(shown.texture), &shown.faces, render, [255; 3]);
    } else if let Some((texture, faces)) = clocks::hands(block, around.clock) {
        if near(clocks::VIEW_DISTANCE) {
            push(Some(texture), &faces, CustomRender::Cutout, [255; 3]);
        }
    } else if let Some((texture, faces)) = wind_vanes::vane(block, pos, now) {
        if near(wind_vanes::VIEW_DISTANCE) {
            push(Some(texture), &faces, CustomRender::Cutout, [255; 3]);
        }
    } else if let Some((sheet, [fish, glow])) =
        jars::swimming(block.id(), nbt, (around.millis, pos))
    {
        if near(jars::VIEW_DISTANCE) {
            let render = CustomRender::CutoutNoCull;
            push(Some(sheet), &[fish], render, [255; 3]);
            push(Some(sheet), &[glow], render, [255; 3]);
            let lamp = LightLevels::new(light.sky(), 15).lane();
            for corner in quads
                .iter_mut()
                .rev()
                .take(1)
                .flat_map(|quad| &mut quad.corners)
            {
                corner.light = lamp;
            }
        }
    } else if let Some(layers) = flags::layers(block.id(), nbt)
        && near(flags::VIEW_DISTANCE)
    {
        let cloth = flags::cloth(block.properties().get("facing"), pos, now.0, now.1);
        for (at, (texture, dye)) in layers.into_iter().enumerate() {
            let color = dye_color_tint(dye).map(|part| (part * 255.0) as u8);
            let render = match at {
                0 => CustomRender::Cutout,
                _ => CustomRender::Translucent,
            };
            push(
                Some(&texture),
                &cloth,
                render,
                [color[0], color[1], color[2]],
            );
        }
    }
}

/// The chalk on a blackboard at `origin`, shaded as its block is.
fn push_strokes(
    quads: &mut Vec<CustomQuad>,
    strokes: &[blackboards::Stroke],
    origin: Vec3,
    light: LightLevels,
) {
    quads.extend(strokes.iter().filter_map(|stroke| {
        let texture = crate::entity::recorded::texture_index(stroke.texture)?;
        let shade = u32::from(side_shade(stroke.face.normal));
        let [_, r, g, b] = stroke.color.to_be_bytes();
        let [r, g, b] = [r, g, b].map(|part| (u32::from(part) * shade / 255) as u8);
        let light = match stroke.glows {
            true => LightLevels::new(light.sky(), 15),
            false => light,
        };
        Some(CustomQuad {
            texture: CustomTexture::Recorded(texture),
            render: CustomRender::Cutout,
            corners: stroke.face.corners.map(|(at, uv)| CustomVertex {
                position: (origin + at).into(),
                uv,
                color: [r, g, b, 255],
                normal: pack_normal(Vec3::Y),
                light: light.lane(),
            }),
        })
    }));
}

/// One block of a painting `size` blocks wide and high: a slab a texel thick
/// on the wall, its edges showing the picture's own.
pub fn push_painting(
    quads: &mut Vec<CustomQuad>,
    piece: &Piece,
    size: (u32, u32),
    origin: Vec3,
    light: LightLevels,
) {
    const THICK: f32 = 1.0 / 16.0;
    let turn = Mat4::from_rotation_y(-piece.facing.to_radians());
    let pose =
        Mat4::from_translation(origin + 0.5) * turn * Mat4::from_translation(-Vec3::splat(0.5));
    let (width, height) = (size.0 as f32, size.1 as f32);
    let (across, down) = (f32::from(piece.across), f32::from(piece.down));
    // Corners as (x, y, z) in the block facing south, each with its place on
    // this block's piece of the picture.
    let mut face = |texture: CustomTexture, normal: Vec3, corners: [([f32; 3], [f32; 2]); 4]| {
        let whole = matches!(texture, CustomTexture::PaintingBack);
        let color = side_shade(turn.transform_vector3(normal));
        quads.push(CustomQuad {
            texture,
            render: CustomRender::Solid,
            corners: corners.map(|(at, [u, v])| CustomVertex {
                position: pose.transform_point3(at.into()).into(),
                uv: if whole {
                    [u, v]
                } else {
                    [(across + u) / width, (down + v) / height]
                },
                color: [color, color, color, 255],
                // Lit as a block is, by the colour alone.
                normal: pack_normal(Vec3::Y),
                light: light.lane(),
            }),
        });
    };
    let front = CustomTexture::Painting(piece.picture.clone());
    let (o, i, t) = (0.0, 1.0, THICK);
    face(
        front.clone(),
        Vec3::Z,
        [
            ([o, i, t], [o, o]),
            ([o, o, t], [o, i]),
            ([i, o, t], [i, i]),
            ([i, i, t], [i, o]),
        ],
    );
    face(
        CustomTexture::PaintingBack,
        Vec3::NEG_Z,
        [
            ([i, i, o], [o, o]),
            ([i, o, o], [o, i]),
            ([o, o, o], [i, i]),
            ([o, i, o], [i, o]),
        ],
    );
    if piece.across == 0 {
        face(
            front.clone(),
            Vec3::NEG_X,
            [
                ([o, i, o], [o, o]),
                ([o, o, o], [o, i]),
                ([o, o, t], [t, i]),
                ([o, i, t], [t, o]),
            ],
        );
    }
    if u32::from(piece.across) + 1 == size.0 {
        face(
            front.clone(),
            Vec3::X,
            [
                ([i, i, t], [i - t, o]),
                ([i, o, t], [i - t, i]),
                ([i, o, o], [i, i]),
                ([i, i, o], [i, o]),
            ],
        );
    }
    if piece.down == 0 {
        face(
            front.clone(),
            Vec3::Y,
            [
                ([o, i, o], [o, o]),
                ([o, i, t], [o, t]),
                ([i, i, t], [i, t]),
                ([i, i, o], [i, o]),
            ],
        );
    }
    if u32::from(piece.down) + 1 == size.1 {
        face(
            front,
            Vec3::NEG_Y,
            [
                ([o, o, t], [o, i - t]),
                ([o, o, o], [o, i]),
                ([i, o, o], [i, i]),
                ([i, o, t], [i, i - t]),
            ],
        );
    }
}

/// `BlockAndTintGetter.getShade`, for a normal along an axis.
fn side_shade(normal: Vec3) -> u8 {
    let shade = if normal.y < -0.5 {
        0.5
    } else if normal.y > 0.5 {
        1.0
    } else if normal.x.abs() > 0.5 {
        0.6
    } else {
        0.8
    };
    (shade * 255.0) as u8
}

const WAYSTONE_RUNES: &str = "minecraft:textures/waystone_overlays/waystone_active.png";
const SHARESTONE_RUNES: &str = "minecraft:textures/waystone_overlays/sharestone_color.png";
const PORTSTONE_RUNES: &str = "minecraft:textures/waystone_overlays/portstone.png";
/// Every sheet of runes, for the textures to load.
pub const RUNES: [&str; 3] = [WAYSTONE_RUNES, SHARESTONE_RUNES, PORTSTONE_RUNES];
const RUNES_SHEET: f32 = 256.0;

/// A box of a model: its corner, its size, and its place on the
/// sheet.
pub(super) struct ModelBox {
    pub from: Vec3,
    pub size: Vec3,
    pub at: (f32, f32),
    pub mirror: bool,
}

/// `WaystoneModel`'s.
const WAYSTONE_BOX: ModelBox = ModelBox {
    from: vec3(-10.0, -48.0, -10.0),
    size: vec3(20.0, 28.0, 20.0),
    at: (144.0, 0.0),
    mirror: false,
};
/// `SharestoneModel`'s and `PortstoneModel`'s.
const STONE_BOX: ModelBox = ModelBox {
    from: vec3(-14.0, 6.0, -14.0),
    size: vec3(28.0, 52.0, 28.0),
    at: (0.0, 0.0),
    mirror: false,
};

/// The glowing runes of the waystones the player has activated, as
/// `WaystoneRenderer` draws them.
pub fn push_waystones<'a>(
    quads: &mut Vec<CustomQuad>,
    known: impl Iterator<Item = (i32, i32, i32)>,
    block_at: impl Fn((i32, i32, i32)) -> &'a BlockStateData,
    camera: DVec3,
    anchor: DVec3,
) {
    let Some(texture) = crate::entity::recorded::texture_index(WAYSTONE_RUNES) else {
        return;
    };
    for (x, y, z) in known {
        // The server names either half.
        let upper = block_at((x, y, z)).properties().get("half") == Some("upper");
        let at = (x, y - i32::from(upper), z);
        let corner = DVec3::new(at.0.into(), at.1.into(), at.2.into());
        if (corner + 0.5).distance_squared(camera) >= VIEW_DISTANCE * VIEW_DISTANCE {
            continue;
        }
        let block = block_at(at);
        let Some(color) = rune_color(block.id()) else {
            continue;
        };
        let property = |name| block.properties().get(name);
        if property("half") != Some("lower") {
            continue;
        }
        let turn = y_rot(property("facing"));
        let pose = Mat4::from_translation((corner - anchor).as_vec3() + vec3(0.5, 0.0, 0.5))
            * Mat4::from_rotation_y(turn.to_radians())
            * Mat4::from_rotation_x(PI)
            * Mat4::from_scale(Vec3::splat(0.5 * 1.05 / 16.0));
        push_runes(quads, texture, &WAYSTONE_BOX, pose, color);
    }
}

/// The glowing runes of `block`, if it is a sharestone or a portstone, as
/// `SharestoneRenderer` and `PortstoneRenderer` draw them.
pub fn push_stone(quads: &mut Vec<CustomQuad>, block: &BlockStateData, corner: Vec3, time: i64) {
    let Some((sheet, color)) = stone_runes(block.id(), time) else {
        return;
    };
    let property = |name| block.properties().get(name);
    let Some(texture) = crate::entity::recorded::texture_index(sheet) else {
        return;
    };
    if property("half") != Some("lower") {
        return;
    }
    // A sharestone has a side it faces too, but its runes don't turn with it.
    let facing = property("facing").filter(|_| sheet == PORTSTONE_RUNES);
    let pose = Mat4::from_translation(corner + vec3(0.5, 0.0, 0.5))
        * Mat4::from_rotation_y(-y_rot(facing).to_radians())
        * Mat4::from_rotation_x(PI)
        * Mat4::from_translation(vec3(0.0, -2.0, 0.0))
        * Mat4::from_scale(Vec3::splat(0.5 * 1.01 / 16.0));
    push_runes(quads, texture, &STONE_BOX, pose, color);
}

/// The sheet and the colour of a sharestone's or a portstone's runes; the
/// plain sharestone has none.
fn stone_runes(block: &str, time: i64) -> Option<(&'static str, [u8; 3])> {
    let stone = block.strip_prefix("waystones:")?;
    if stone == "portstone" {
        let bright = 0.7 + (time as f64 / 32.0).sin().abs() * (1.0 - 0.7);
        return Some((PORTSTONE_RUNES, [(bright * 255.0) as u8; 3]));
    }
    let dye = stone.strip_suffix("_sharestone")?;
    let dye = DYE_COLOR_NAMES.iter().position(|name| *name == dye)?;
    let color = dye_color_tint(dye as u8);
    let color = [0, 1, 2].map(|i| (color[i] * 255.0).round() as u8);
    Some((SHARESTONE_RUNES, color))
}

/// `WaystoneStyles`' rune colours; `None` if `block` isn't a waystone.
fn rune_color(block: &str) -> Option<[u8; 3]> {
    match block.strip_prefix("waystones:")? {
        "waystone" | "mossy_waystone" | "sandy_waystone" | "deepslate_waystone" => Some([255; 3]),
        "blackstone_waystone" => Some([0x99, 0x33, 0x33]),
        "end_stone_waystone" => Some([0x72, 0x00, 0xFF]),
        _ => None,
    }
}

fn push_runes(
    quads: &mut Vec<CustomQuad>,
    texture: u16,
    shape: &ModelBox,
    pose: Mat4,
    [r, g, b]: [u8; 3],
) {
    for (corners, uvs, normal) in box_faces(shape, RUNES_SHEET, pose) {
        quads.push(CustomQuad {
            texture: CustomTexture::Recorded(texture),
            render: CustomRender::CutoutNoCull,
            corners: std::array::from_fn(|i| CustomVertex {
                position: corners[i].into(),
                uv: uvs[i],
                color: [r, g, b, 255],
                normal: pack_normal(normal),
                light: LightLevels::FULL_BRIGHT.lane(),
            }),
        });
    }
}

/// `ModelPart.Cube`: the corners of each side, their places on a sheet
/// `sheet` pixels wide and high, and where the side faces.
pub(super) fn box_faces(
    shape: &ModelBox,
    sheet: f32,
    pose: Mat4,
) -> [([Vec3; 4], [[f32; 2]; 4], Vec3); 6] {
    let (from, size) = (shape.from, shape.size);
    let (u, v) = shape.at;
    let corner = |x: f32, y: f32, z: f32| {
        let x = if shape.mirror { 1.0 - x } else { x };
        pose.transform_point3(from + size * vec3(x, y, z))
    };
    let [a, b0, c, d] = [
        corner(0., 0., 0.),
        corner(1., 0., 0.),
        corner(1., 1., 0.),
        corner(0., 1., 0.),
    ];
    let [e, f, g0, h] = [
        corner(0., 0., 1.),
        corner(1., 0., 1.),
        corner(1., 1., 1.),
        corner(0., 1., 1.),
    ];
    let (u1, u2) = (u + size.z, u + size.z + size.x);
    let (u3, v1) = (u2 + size.z, v + size.z);
    let v2 = v1 + size.y;
    let faces = [
        ([f, e, a, b0], [u1, v, u2, v1]),
        ([c, d, h, g0], [u2, v1, u2 + size.x, v]),
        ([a, e, h, d], [u, v1, u1, v2]),
        ([b0, a, d, c], [u1, v1, u2, v2]),
        ([f, b0, c, g0], [u2, v1, u3, v2]),
        ([e, f, g0, h], [u3, v1, u3 + size.x, v2]),
    ];
    faces.map(|(corners, [u1, v1, u2, v2])| {
        let normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
        let normal = if shape.mirror { -normal } else { normal };
        let uvs = [[u2, v1], [u1, v1], [u1, v2], [u2, v2]];
        (corners, uvs.map(|uv| uv.map(|at| at / sheet)), normal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stones_runes_have_its_colour() {
        let red = Some((SHARESTONE_RUNES, [0xB0, 0x2E, 0x26]));
        assert_eq!(stone_runes("waystones:red_sharestone", 9), red);
        assert_eq!(stone_runes("waystones:sharestone", 9), None);
        assert_eq!(stone_runes("waystones:waystone", 9), None);
        // From seven tenths of the light to all of it.
        let bright = |time| stone_runes("waystones:portstone", time).unwrap().1[0];
        assert_eq!((bright(0), bright(50)), (178, 254));
    }

    #[test]
    fn a_painting_hangs_on_the_wall_behind_it() {
        let mut quads = Vec::new();
        let piece = |facing, across| Piece {
            picture: "minecraft:pool".into(),
            across,
            down: 0,
            facing,
        };
        let light = LightLevels::FULL_BRIGHT;
        // Facing east, its wall is to the west.
        push_painting(&mut quads, &piece(270.0, 1), (2, 1), Vec3::ZERO, light);
        let front = &quads[0].corners;
        assert!(
            front
                .iter()
                .all(|c| (c.position[0] - 1.0 / 16.0).abs() < 1e-4)
        );
        assert_eq!(front.map(|c| c.uv[0]), [0.5, 0.5, 1.0, 1.0]);
        assert_eq!(front[0].color[0], 153);
        // Looking west at it, the picture's right is to the north.
        assert!(front[2].position[2].abs() < 1e-4);
        // Front, back, right, top and bottom.
        assert_eq!(quads.len(), 5);
    }

    #[test]
    fn the_runes_sit_around_the_top_of_the_stone() {
        let mut quads = Vec::new();
        let pose = Mat4::from_rotation_x(PI) * Mat4::from_scale(Vec3::splat(0.5 * 1.05 / 16.0));
        push_runes(&mut quads, 0, &WAYSTONE_BOX, pose, [255; 3]);
        assert_eq!(quads.len(), 6);
        let heights = quads.iter().flat_map(|q| &q.corners).map(|v| v.position[1]);
        let (low, high) = heights.fold((9.0f32, 0.0f32), |(l, h), y| (l.min(y), h.max(y)));
        assert!((low - 0.656).abs() < 0.01 && (high - 1.575).abs() < 0.01);
        assert_eq!(rune_color("waystones:warp_plate"), None);
    }
}
