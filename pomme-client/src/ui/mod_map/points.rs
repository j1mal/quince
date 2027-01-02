//! Waypoints, the player's own and where they died: on both maps, in the
//! world, and in a list.

use std::collections::BTreeMap;
use std::path::PathBuf;

use glam::{DVec3, IVec3};
use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;

use super::icons::{Brush, push_label};
use super::{BLACK, rect};
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::ui::common::{FONT_SIZE, WHITE};
use crate::ui::mod_screens::{Frame, GRAY, YELLOW};
use crate::ui::text_edit::{TextFieldState, TextInputEvent};
use crate::world::waypoints::{WaypointCamera, project_point_to_screen};

const MAX_NAME: usize = 32;
/// More than anyone sets, less than a file gone wrong could ask for.
const MAX_POINTS: usize = 1000;
/// How near a death counts as reached.
const REACHED: f64 = 4.0;
/// Up to here a mark in the world says its name, in blocks.
const NEAR: f64 = 20.0;
/// How far to the side a mark may be to be the one looked at, in degrees.
const LOOKED_AT: f32 = 10.0;
/// How solid marks on a map are.
const ON_MAP: f32 = 0.8;
/// Chat's colours that show up on a map.
const COLORS: [[f32; 3]; 10] = [
    [1.0, 0.33, 0.33],
    [1.0, 0.67, 0.0],
    [1.0, 1.0, 0.33],
    [0.33, 1.0, 0.33],
    [0.0, 0.67, 0.0],
    [0.33, 1.0, 1.0],
    [0.0, 0.67, 0.67],
    [0.33, 0.33, 1.0],
    [1.0, 0.33, 1.0],
    [0.67, 0.0, 0.67],
];

/// A death's mark, a row of bits each.
const SKULL: [u8; 7] = [
    0b0111110, 0b1111111, 0b1001001, 0b1001001, 0b1110111, 0b0111110, 0b0101010,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub rgb: [f32; 3],
    /// In place of its name's first letter.
    pub letter: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub at: [i32; 3],
    pub name: String,
    #[serde(default)]
    pub color: usize,
    #[serde(default)]
    pub death: bool,
    #[serde(default)]
    pub hidden: bool,
    /// How one that isn't the player's own looks. Those are never saved.
    #[serde(skip)]
    pub look: Option<Look>,
}

impl Point {
    fn color(&self, opacity: f32) -> [f32; 4] {
        let [r, g, b] = if self.death {
            [0.0; 3]
        } else {
            (self.look).map_or(COLORS[self.color % COLORS.len()], |look| look.rgb)
        };
        [r, g, b, opacity]
    }

    fn letter(&self) -> String {
        if let Some(letter) = self.look.and_then(|look| look.letter) {
            return letter.to_owned();
        }
        let first = self.name.chars().next();
        first.map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect())
    }

    fn middle(&self) -> DVec3 {
        IVec3::from(self.at).as_dvec3() + DVec3::new(0.5, 1.0, 0.5)
    }
}

#[derive(Default)]
pub struct Points {
    file: Option<PathBuf>,
    dimension: String,
    all: BTreeMap<String, Vec<Point>>,
    was_dead: bool,
    /// Where quests lead.
    pub quests: Vec<Point>,
    pub waystones: Vec<Point>,
}

impl Points {
    pub fn new(folder: Option<PathBuf>) -> Self {
        let file = folder.map(|folder| folder.join("waypoints.json"));
        let mut all: BTreeMap<String, Vec<Point>> = file
            .as_ref()
            .and_then(|file| std::fs::read(file).ok())
            .and_then(|bytes| {
                serde_json::from_slice(&bytes)
                    .inspect_err(|error| tracing::warn!("Unreadable waypoints: {error}"))
                    .ok()
            })
            .unwrap_or_default();
        for points in all.values_mut() {
            points.truncate(MAX_POINTS);
        }
        Self {
            file,
            all,
            ..Self::default()
        }
    }

    pub fn enter(&mut self, dimension: &str) {
        self.dimension = dimension.to_owned();
    }

    fn here(&self) -> &[Point] {
        self.all.get(&self.dimension).map_or(&[], Vec::as_slice)
    }

    fn shown(&self) -> impl Iterator<Item = &Point> {
        let own = self.here().iter().filter(|point| !point.hidden);
        own.chain(&self.waystones).chain(&self.quests)
    }

    fn change(&mut self, change: impl FnOnce(&mut Vec<Point>)) {
        change(self.all.entry(self.dimension.clone()).or_default());
        let Some(file) = &self.file else {
            return;
        };
        let saved = serde_json::to_vec_pretty(&self.all)
            .map_err(std::io::Error::from)
            .and_then(|bytes| {
                if let Some(folder) = file.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                let new = file.with_extension("new");
                std::fs::write(&new, bytes)?;
                std::fs::rename(new, file)
            });
        if let Err(error) = saved {
            tracing::warn!("Failed to save the waypoints: {error}");
        }
    }

    fn add(&mut self, point: Point) {
        self.change(|points| {
            if points.len() < MAX_POINTS {
                points.push(point);
            }
        });
    }

    /// Once a tick: marks where the player dies, and forgets it once they
    /// are back there.
    pub fn follow(&mut self, at: DVec3, dead: bool) {
        if dead && !self.was_dead {
            self.change(|points| {
                points.retain(|point| !point.death);
                points.push(Point {
                    at: at.floor().as_ivec3().to_array(),
                    name: words("gui.xaero_deathpoint", "Latest Death").to_owned(),
                    color: 0,
                    death: true,
                    hidden: false,
                    look: None,
                });
            });
        }
        self.was_dead = dead;
        let reached = |point: &Point| point.death && point.middle().distance(at) < REACHED;
        if !dead && self.here().iter().any(reached) {
            self.change(|points| points.retain(|point| !reached(point)));
        }
    }

    /// On a map: `place` says where a block is on the screen, and whether
    /// it's off the map's edge.
    pub fn draw_on_map(
        &self,
        elements: &mut Vec<MenuElement>,
        brush: &Brush,
        place: impl Fn(DVec3) -> Option<(f32, f32)>,
    ) {
        for point in self.shown() {
            if let Some(at) = place(point.middle()) {
                push_mark(elements, at, brush, point, ON_MAP);
            }
        }
    }

    /// In the world, over what lies between: each stands on its place. Those
    /// near say their name, as does a death; of the others the one looked at
    /// says it, and how far it is.
    pub fn draw_in_world(
        &self,
        elements: &mut Vec<MenuElement>,
        (sw, sh): (f32, f32),
        brush: &Brush,
        camera: &WaypointCamera,
        feet: DVec3,
    ) {
        let (unit, width) = (brush.unit, brush.width);
        let on_screen = |point: &Point| {
            let middle = point.middle();
            let on_screen = project_point_to_screen(camera, middle);
            let ahead = (middle - camera.position).as_vec3().extend(1.0);
            if (camera.view_rot_proj * ahead).w <= 0.0 || !on_screen.is_finite() {
                return None;
            }
            let (x, y) = (
                (on_screen.x + 1.0) / 2.0 * sw,
                (1.0 - on_screen.y) / 2.0 * sh,
            );
            ((0.0..sw).contains(&x) && (0.0..sh).contains(&y)).then_some((x, y))
        };
        let marks: Vec<_> = (self.shown())
            .filter_map(|point| Some((point, on_screen(point)?)))
            .collect();
        let across = |(x, _): (f32, f32)| (x - sw / 2.0).abs();
        let reach =
            sh / 2.0 * LOOKED_AT.to_radians().tan() / (camera.fov_y_deg / 2.0).to_radians().tan();
        let looked_at = (marks.iter().enumerate())
            .filter(|(_, (_, at))| across(*at) < reach)
            .min_by(|(_, (_, a)), (_, (_, b))| across(*a).total_cmp(&across(*b)))
            .map(|(index, _)| index);
        let small = (unit / 2.0).floor().max(1.0);
        for (index, (point, (x, y))) in marks.into_iter().enumerate() {
            let looked_at = looked_at == Some(index);
            let opacity = if looked_at { 0.627 } else { 0.418 };
            push_mark(elements, (x, y - unit * 4.5), brush, point, opacity);
            let far = (point.middle() - DVec3::Y).distance(feet);
            let says_far = looked_at && far > NEAR;
            let mut top = y.round() + 2.0;
            if says_far || far <= NEAR || point.death {
                push_label(elements, (x, top), small, width, &point.name);
                top += small * 9.0 + 2.0;
            }
            if says_far {
                push_label(elements, (x, top), unit, width, &distance(far));
            }
        }
    }

    /// The list, nearest first.
    pub fn build_list(&mut self, frame: &mut Frame, at: DVec3, page: &mut usize) {
        const WIDTH: f32 = 260.0;
        const ROW: f32 = 22.0;
        let x = ((frame.w - WIDTH) / 2.0).floor();
        frame.text(
            x,
            12.0,
            WIDTH,
            words("gui.xaero_waypoints", "Waypoints"),
            WHITE,
        );
        let mut order: Vec<usize> = (0..self.here().len()).collect();
        let far = |i: &usize| self.here()[*i].middle().distance(at);
        order.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let rows = (((frame.h - 70.0) / ROW) as usize).max(1);
        let pages = order.len().div_ceil(rows).max(1);
        *page = (*page).min(pages - 1);
        if order.is_empty() {
            frame.text(x, 34.0, WIDTH, "None yet: press B to set one here", GRAY);
        }
        let mut toggle = None;
        let mut delete = None;
        for (row, &i) in order.iter().skip(*page * rows).take(rows).enumerate() {
            let point = self.here()[i].clone();
            let y = 28.0 + row as f32 * ROW;
            frame.panel(
                [x, y + 3.0, 14.0, 14.0],
                point.color(1.0),
                [0.0, 0.0, 0.0, 1.0],
            );
            let color = if point.hidden { GRAY } else { WHITE };
            frame.text(x + 20.0, y, 134.0, &point.name, color);
            let [bx, by, bz] = point.at;
            let place = format!(
                "{bx}, {by}, {bz}  ({})",
                distance(point.middle().distance(at))
            );
            frame.text(x + 20.0, y + 10.0, 134.0, &place, GRAY);
            let shown = if point.hidden { "Show" } else { "Hide" };
            if frame.button([x + 160.0, y, 46.0, 20.0], shown, true) {
                toggle = Some(i);
            }
            if frame.button([x + 210.0, y, 50.0, 20.0], "Delete", true) {
                delete = Some(i);
            }
        }
        if pages > 1 {
            let y = frame.h - 32.0;
            if frame.button([x, y, 50.0, 20.0], "<", *page > 0) {
                *page -= 1;
            }
            if frame.button([x + WIDTH - 50.0, y, 50.0, 20.0], ">", *page + 1 < pages) {
                *page += 1;
            }
        }
        if let Some(i) = toggle {
            self.change(|points| points[i].hidden = !points[i].hidden);
        }
        if let Some(i) = delete {
            self.change(|points| {
                points.remove(i);
            });
        }
    }
}

/// A new waypoint being named.
pub struct Naming {
    at: IVec3,
    field: TextFieldState,
    color: usize,
}

impl Naming {
    pub fn new(at: IVec3) -> Self {
        Self {
            at,
            field: TextFieldState::new(MAX_NAME),
            color: fastrand::usize(..COLORS.len()),
        }
    }

    /// False once it's done.
    pub fn build(&mut self, frame: &mut Frame, points: &mut Points) -> bool {
        const WIDTH: f32 = 200.0;
        let x = ((frame.w - WIDTH) / 2.0).floor();
        let y = (frame.h / 2.0 - 50.0).floor();
        let IVec3 {
            x: bx,
            y: by,
            z: bz,
        } = self.at;
        let title = format!(
            "{}  {bx}, {by}, {bz}",
            words("gui.xaero_new_waypoint", "New Waypoint")
        );
        frame.text(x, y, WIDTH, &title, YELLOW);
        let entered = frame.typed.iter().any(|event| {
            matches!(
                event,
                TextInputEvent::Key {
                    code: KeyCode::Enter | KeyCode::NumpadEnter,
                    ..
                }
            )
        });
        crate::ui::waystones::field(
            frame,
            [x, y + 14.0, WIDTH, 18.0],
            &mut self.field,
            "Name it",
        );
        for (i, [r, g, b]) in COLORS.into_iter().enumerate() {
            let swatch = [x + i as f32 * 20.0, y + 38.0, 18.0, 14.0];
            let border = if i == self.color { WHITE } else { BLACK };
            frame.panel(swatch, [r, g, b, 1.0], border);
            if frame.clicks(swatch) {
                self.color = i;
            }
        }
        if frame.button([x, y + 58.0, 98.0, 20.0], "Add", true) || entered {
            let name = self.field.value().trim();
            points.add(Point {
                at: self.at.to_array(),
                name: if name.is_empty() { "Waypoint" } else { name }.to_owned(),
                color: self.color,
                death: false,
                hidden: false,
                look: None,
            });
            return false;
        }
        !frame.button([x + 102.0, y + 58.0, 98.0, 20.0], "Cancel", true)
    }
}

/// `name`d in the player's language by the mod itself, when it says.
fn words(key: &str, otherwise: &'static str) -> &'static str {
    crate::lang::translate(key).unwrap_or(otherwise)
}

fn distance(blocks: f64) -> String {
    if blocks >= 10_000.0 {
        format!("{:.1}km", blocks / 1000.0)
    } else {
        format!("{blocks:.1}m")
    }
}

fn push_mark(
    elements: &mut Vec<MenuElement>,
    (x, y): (f32, f32),
    brush: &Brush,
    point: &Point,
    opacity: f32,
) {
    let (unit, width) = (brush.unit, brush.width);
    let [x, y] = [x, y].map(f32::round);
    let half = unit * 4.5;
    elements.push(rect(
        [x - half, y - half, half * 2.0, half * 2.0],
        point.color(opacity),
    ));
    if point.death {
        for (row, bits) in SKULL.into_iter().enumerate() {
            for column in (0..7).filter(|column| bits >> (6 - column) & 1 != 0) {
                let left = x - unit * 3.5 + column as f32 * unit;
                let top = y - unit * 3.5 + row as f32 * unit;
                elements.push(rect([left, top, unit, unit], WHITE));
            }
        }
        return;
    }
    let (letter, scale) = (point.letter(), FONT_SIZE * unit);
    elements.push(MenuElement::TextFlat {
        x: (x - (width(&letter, scale) - unit) / 2.0).round(),
        y: y - unit * 3.5,
        text: letter,
        scale,
        color: WHITE,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_death_is_marked_until_the_player_is_back() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("map");
        let mut points = Points::new(Some(root.clone()));
        points.enter("minecraft:overworld");
        points.follow(DVec3::new(10.0, 64.0, 10.0), false);
        assert!(points.here().is_empty());
        points.follow(DVec3::new(10.0, 64.0, 10.0), true);
        points.follow(DVec3::new(10.0, 64.0, 10.0), true);
        assert_eq!(points.here().len(), 1);
        points.follow(DVec3::new(200.0, 64.0, 10.0), false);

        let mut points = Points::new(Some(root.clone()));
        points.enter("minecraft:overworld");
        assert_eq!(points.here().len(), 1);
        points.follow(DVec3::new(11.0, 64.0, 10.0), false);
        assert!(points.here().is_empty());

        std::fs::write(root.join("waypoints.json"), "{oops").unwrap();
        assert!(Points::new(Some(root)).all.is_empty());
    }
}
