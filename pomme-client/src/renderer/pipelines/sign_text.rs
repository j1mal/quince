//! Sign text: vanilla `AbstractSignRenderer.submitSignText` with
//! `StandingSignRenderer`'s and `HangingSignRenderer`'s text transforms.

use glam::{DVec3, Mat4, Vec3};

use crate::position::BlockPos;
use crate::renderer::chunk::block_lighter::LightLevels;
use crate::renderer::pipelines::world_text::{
    MAX_WORLD_TEXT_VERTS, WorldTextVertex, WorldTextVertices, push_spans, spans_advance,
    spans_width,
};
use crate::ui::common::rgb;
use crate::ui::font::GlyphMap;
use crate::ui::text::{TextSpan, font_spans, format_component_spans};
use crate::world::block_entity::{SignBlock, SignText};
use crate::world::sign_looks;

/// A sign to draw (vanilla `SignRenderState`).
pub struct SignRenderInfo {
    pub pos: BlockPos,
    pub light: LightLevels,
    pub writing: Writing,
}

pub enum Writing {
    /// A sign's front, then its back.
    Sign(SignBlock, [SignFace; 2]),
    /// Text of any length, which is fitted into a box of `size` around the
    /// middle of `pose` (Moonlight's `TextUtil.fitLinesToBox`).
    Page {
        text: SignFace,
        pose: Mat4,
        size: [f32; 2],
    },
}

/// One face's text, styled over its ink colour.
pub struct SignFace {
    lines: [Vec<TextSpan>; 4],
    glowing: bool,
    /// The dark colour drawn around glowing text, when shown.
    outline: Option<[f32; 4]>,
}

impl SignFace {
    /// `outline_visible` is `AbstractSignRenderer.isOutlineVisible`.
    pub fn new(text: &SignText, outline_visible: bool) -> Self {
        Self::with_inks(text, (text.ink_color(), text.dark_color()), outline_visible)
    }

    /// Text on a sign, which a pack's mods may have in other colours.
    pub fn of(text: &SignText, block: SignBlock, front: bool, outline_visible: bool) -> Self {
        Self::with_inks(text, sign_looks::inks(text, block, front), outline_visible)
    }

    fn with_inks(text: &SignText, (ink, dark): (u32, u32), outline_visible: bool) -> Self {
        let ink = rgb(ink);
        Self {
            lines: std::array::from_fn(|i| format_component_spans(&text.messages[i], ink)),
            glowing: text.has_glowing_text,
            outline: (text.has_glowing_text && (text.is_black() || outline_visible))
                .then(|| rgb(dark)),
        }
    }
}

/// The eight one-pixel offsets `Font`'s outline mode draws behind the text.
const OUTLINE_OFFSETS: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];

pub fn push_signs(
    verts: &mut WorldTextVertices,
    anchor: DVec3,
    glyph_map: &GlyphMap,
    signs: &[SignRenderInfo],
) {
    let verts = &mut verts.depth_tested;
    for sign in signs {
        let origin = Mat4::from_translation((sign.pos.corner() - anchor).as_vec3());
        let (block, faces) = match &sign.writing {
            Writing::Sign(block, faces) => (*block, faces),
            Writing::Page { text, pose, size } => {
                push_page(verts, glyph_map, text, origin * *pose, *size, sign.light);
                continue;
            }
        };
        let line_height = block.text_line_height();
        let midpoint = 4.0 * line_height / 2.0;
        for (face, front) in faces.iter().zip([true, false]) {
            let m = origin * text_transformation(block, front);
            let light = if face.glowing {
                LightLevels::FULL_BRIGHT
            } else {
                sign.light
            }
            .lane();
            for (i, line) in face.lines.iter().enumerate() {
                if verts.len() + 128 > MAX_WORLD_TEXT_VERTS {
                    return;
                }
                let line = font_spans(line);
                let width = |spans: &[TextSpan]| spans_advance(spans, glyph_map);
                let shown = crate::ui::chat::wrap_spans(&line, block.max_text_line_width(), &width)
                    .swap_remove(0);
                let x1 = -((spans_width(&shown, glyph_map) as i32 / 2) as f32);
                let y = i as f32 * line_height - midpoint + sign_looks::lines_down(block);
                push_line(verts, glyph_map, &shown, (x1, y), face.outline, m, light);
            }
        }
    }
}

/// How far a line is over its outline, in text pixels: vanilla draws it with
/// a polygon offset.
const OUTLINE_DEPTH: f32 = 0.1;

/// One line, over the copies that are its outline.
fn push_line(
    verts: &mut Vec<WorldTextVertex>,
    glyph_map: &GlyphMap,
    line: &[TextSpan],
    (x, y): (f32, f32),
    outline: Option<[f32; 4]>,
    pose: Mat4,
    light: f32,
) {
    let z = if outline.is_some() {
        OUTLINE_DEPTH
    } else {
        0.0
    };
    let outline = outline
        .into_iter()
        .flat_map(|color| OUTLINE_OFFSETS.map(|offset| (offset, Some(color))));
    for ((dx, dy), color) in outline.chain([((0.0, 0.0), None)]) {
        let z = if color.is_some() { 0.0 } else { z };
        let at = |x: f32, ty: f32| pose.transform_point3(Vec3::new(x + dx, y + ty + dy, z));
        let color = |span: &TextSpan| color.unwrap_or(span.color);
        push_spans(verts, glyph_map, line, x, &at, &color, light, false);
    }
}

/// The height of a page's line.
const PAGE_LINE: f32 = 8.0;
/// The most tries to fit a page; ours, as the server says how long it is.
const MOST_TRIES: usize = 64;

/// The page's `lines` and how many of its pixels a block is wide.
fn fit(spans: &[TextSpan], [w, h]: [f32; 2], glyph_map: &GlyphMap) -> (Vec<Vec<TextSpan>>, f32) {
    let width = |spans: &[TextSpan]| spans_advance(spans, glyph_map);
    let mut all = width(spans).max(1.0);
    let mut last = 0.0;
    let mut lines = Vec::new();
    for _ in 0..MOST_TRIES {
        let pixels = (all * PAGE_LINE / (w * h)).sqrt().floor().max(1.0);
        // The mod goes one pixel at a time and wraps again for each.
        all += 1.0;
        if pixels == last {
            all = (pixels + 1.0).powi(2) * w * h / PAGE_LINE;
            continue;
        }
        last = pixels;
        lines = crate::ui::chat::wrap_spans(spans, (w * pixels).floor(), &width);
        if h * pixels / PAGE_LINE >= lines.len() as f32 {
            break;
        }
    }
    (lines, last)
}

fn push_page(
    verts: &mut Vec<WorldTextVertex>,
    glyph_map: &GlyphMap,
    text: &SignFace,
    pose: Mat4,
    size: [f32; 2],
    light: LightLevels,
) {
    let (lines, pixels) = fit(&font_spans(&text.lines[0]), size, glyph_map);
    if pixels <= 0.0 {
        return;
    }
    let scale = 1.0 / pixels;
    let pose = pose
        * Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0))
        * Mat4::from_scale(Vec3::new(scale, -scale, scale));
    let light = match text.glowing {
        true => LightLevels::FULL_BRIGHT,
        false => light,
    };
    let top = (pixels - PAGE_LINE * lines.len() as f32) / 2.0 + 0.5;
    for (at, line) in lines.iter().enumerate() {
        if verts.len() + 128 > MAX_WORLD_TEXT_VERTS {
            return;
        }
        let x = -(spans_width(line, glyph_map).floor()) / 2.0 + 0.5;
        let y = top + PAGE_LINE * at as f32;
        push_line(
            verts,
            glyph_map,
            line,
            (x, y),
            text.outline,
            pose,
            light.lane(),
        );
    }
}

/// `StandingSignRenderer.textTransformation` and
/// `HangingSignRenderer.textTransformation`, block-local.
fn text_transformation(block: SignBlock, front: bool) -> Mat4 {
    if let Some(place) = sign_looks::text_place(block, front) {
        return place * text_scale(0.010416667);
    }
    let flip = if front {
        Mat4::IDENTITY
    } else {
        Mat4::from_rotation_y(180f32.to_radians())
    };
    let (offset, scale) = if block.hanging {
        (Vec3::new(0.0, -0.32, 0.073), 0.0140625)
    } else {
        (Vec3::new(0.0, 0.33333334, 0.046666667), 0.010416667)
    };
    block.base_transformation() * flip * Mat4::from_translation(offset) * text_scale(scale)
}

fn text_scale(scale: f32) -> Mat4 {
    Mat4::from_scale(Vec3::new(scale, -scale, scale))
}
