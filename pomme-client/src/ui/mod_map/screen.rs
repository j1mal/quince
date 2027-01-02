//! The world map: all that was seen of the dimension, to drag and zoom.

use super::icons::{Brush, Mark};
use super::points::Naming;
use super::{Ground, Map, Screen, push_arrow, rect, text};
use crate::renderer::pipelines::map_patch::{MAP_SIDE, TILE_SIDE};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::common::WHITE;
use crate::ui::mod_screens::Frame;
use crate::ui::text::TextSpan;

/// The coarsest ground drawn, each texel `1 << MAX_LEVEL` blocks.
pub const MAX_LEVEL: u32 = 2;
/// Pixels per block.
const CLOSEST: f32 = 16.0;
const ZOOM_STEP: f32 = 1.25;
const BACKGROUND: [f32; 4] = [0.02, 0.02, 0.03, 1.0];
const BAR: [f32; 4] = [0.0, 0.0, 0.0, 0.5];
/// Tiles drawn into the picture in a frame.
const UPLOADS: usize = 256;

pub struct View {
    /// The block in the middle; the player's until dragged.
    center: Option<(f64, f64)>,
    /// Pixels per block.
    zoom: f32,
    dragged_from: Option<(f32, f32)>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: None,
            zoom: 3.0,
            dragged_from: None,
        }
    }
}

/// What else the map shows.
pub struct Shown {
    pub at: glam::DVec3,
    pub yaw: f32,
    pub day: u8,
    pub dots: Vec<Mark>,
}

impl Map {
    pub fn build_screen(&mut self, frame: &mut Frame, shown: &Shown) {
        self.screen = match self.screen.take() {
            Some(Screen::World(view)) => Some(self.build_world(frame, view, shown)),
            Some(Screen::Name(mut naming)) => {
                frame.elements.push(MenuElement::BlurBackground);
                let open = naming.build(frame, &mut self.points);
                open.then_some(Screen::Name(naming))
            }
            Some(Screen::List(mut page)) => {
                frame.elements.push(MenuElement::BlurBackground);
                self.points.build_list(frame, shown.at, &mut page);
                Some(Screen::List(page))
            }
            None => None,
        };
    }

    fn build_world(&mut self, frame: &mut Frame, mut view: View, shown: &Shown) -> Screen {
        let gs = frame.gs;
        let (w, h) = (frame.w * gs, frame.h * gs);
        let pointer = (frame.pointer.at.0 * gs, frame.pointer.at.1 * gs);
        // The least a texel may take for the screen to fit in the picture.
        let least = (w.max(h) / (MAP_SIDE - 2 * TILE_SIDE) as f32).max(0.5);
        let mut center = view.center.unwrap_or((shown.at.x, shown.at.z));

        if let Some(from) = view.dragged_from.filter(|_| frame.pointer.held) {
            let moved = (pointer.0 - from.0, pointer.1 - from.1);
            if moved != (0.0, 0.0) {
                center.0 -= f64::from(moved.0 / view.zoom);
                center.1 -= f64::from(moved.1 / view.zoom);
                view.center = Some(center);
            }
        }
        view.dragged_from = frame.pointer.held.then_some(pointer);

        let from_middle = (pointer.0 - w / 2.0, pointer.1 - h / 2.0);
        let under = |center: (f64, f64), zoom: f32| {
            (
                center.0 + f64::from(from_middle.0 / zoom),
                center.1 + f64::from(from_middle.1 / zoom),
            )
        };
        let farthest = least / (1 << MAX_LEVEL) as f32;
        let mut zoom = view.zoom;
        if frame.pointer.scroll != 0.0 {
            zoom *= ZOOM_STEP.powf(frame.pointer.scroll.clamp(-4.0, 4.0));
        }
        zoom = zoom.clamp(farthest, CLOSEST);
        if zoom != view.zoom {
            // The block under the pointer stays there.
            let (before, after) = (under(center, view.zoom), under(center, zoom));
            center.0 += before.0 - after.0;
            center.1 += before.1 - after.1;
            view.center = Some(center);
            view.zoom = zoom;
        }
        // The world's edge, with room to spare for the numbers.
        center = (center.0.clamp(-3e7, 3e7), center.1.clamp(-3e7, 3e7));

        let level = (0..MAX_LEVEL)
            .find(|&level| zoom * (1 << level) as f32 >= least)
            .unwrap_or(MAX_LEVEL);
        frame.elements.push(rect([0.0, 0.0, w, h], BACKGROUND));
        self.draw(
            frame.elements,
            &Ground {
                center,
                rect: [0.0, 0.0, w, h],
                texel: zoom * (1 << level) as f32,
                level,
                cave: false,
                day: shown.day,
                uploads: UPLOADS,
            },
        );
        let place = |x: f64, z: f64| {
            (
                w / 2.0 + (x - center.0) as f32 * zoom,
                h / 2.0 + (z - center.1) as f32 * zoom,
            )
        };
        let unit = gs.max(1.0);
        let spans_width = frame.spans_width;
        let brush = Brush {
            unit,
            cave: false,
            width: &|text, size| spans_width(&[TextSpan::new(text.to_owned(), WHITE)], size),
        };
        for dot in &shown.dots {
            dot.draw(frame.elements, place(dot.at.x, dot.at.z), &brush);
        }
        push_arrow(
            frame.elements,
            place(shown.at.x, shown.at.z),
            shown.yaw,
            unit,
        );

        self.points.quests = self.quests.on_world_map(zoom.into());
        self.points
            .draw_on_map(frame.elements, &brush, |at| Some(place(at.x, at.z)));

        let (x, z) = under(center, zoom);
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        let height = self
            .block(x, z, false)
            .filter(|&(_, height, _)| height != super::NOTHING)
            .map(|(_, height, _)| i32::from(height));
        if frame.pointer.right_clicked {
            let y = height.map_or(shown.at.y.floor() as i32, |height| height + 1);
            return Screen::Name(Naming::new(glam::IVec3::new(x, y, z)));
        }
        let line = match height {
            Some(height) => format!("X: {x} Y: {height} Z: {z}"),
            None => format!("X: {x} Z: {z}"),
        };
        let half = (frame.spans_width)(
            &[crate::ui::text::TextSpan::new(line.clone(), WHITE)],
            crate::ui::common::FONT_SIZE * gs,
        ) / 2.0;
        frame.elements.push(rect(
            [
                w / 2.0 - half - 3.0 * gs,
                2.0 * gs,
                half * 2.0 + 6.0 * gs,
                12.0 * gs,
            ],
            BAR,
        ));
        frame.elements.push(text(w / 2.0, 4.0 * gs, line, gs));
        let zoom = format!("{zoom:.1}x");
        frame.elements.push(text(w / 2.0, h - 14.0 * gs, zoom, gs));
        Screen::World(view)
    }
}
