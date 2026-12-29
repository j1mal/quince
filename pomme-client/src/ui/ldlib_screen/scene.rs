//! A machine as the page of its sides shows it: seen the way the player looks
//! at it, to be turned with the mouse and clicked on a side.
// TODO: it opens at once; the mod's comes in with the page.

use glam::{Vec2, Vec3, vec2, vec3};
use pomme_protocol::wire::{write_block_pos, write_varint};

use super::draw::Mouse;
use super::wire::State;
use super::{Screen, Widget};
use crate::position::BlockPos;
use crate::world::block::model::Direction;

/// The messages of LDLib's scene and of GregTech's page around it.
const SELECT: u32 = -1_i32 as u32;
const AGAIN: u32 = 65_537;
/// `WorldSceneRenderer`'s field of view, from top to bottom.
const VIEW: f32 = 60.0;
/// How far the eye is, how much the wheel changes that, and its limits. The
/// mod's go through the machine.
const AWAY: f32 = 3.5;
const STEP: f32 = 0.5;
const NEAREST: f32 = 1.5;
const FARTHEST: f32 = 40.0;
const STEEPEST: f32 = 89.9;
/// How much of the box's depth a block takes up, for `PictureInPicture`.
const DEPTH: f32 = 40.0;

/// How a scene is seen, and what is chosen in it.
#[derive(Clone, Default)]
pub struct Scene {
    /// Where it is on the screen, in pixels, if it was drawn.
    pub rect: Option<[f32; 4]>,
    /// Where the eye looks: to the side and down, in degrees.
    look: Vec2,
    nearer: f32,
    pub hovered: Option<Direction>,
    pub selected: Option<Direction>,
    clicked: Option<Direction>,
    dragged: Option<Vec2>,
}

/// What a scene is seen through.
pub struct Eye {
    right: Vec3,
    up: Vec3,
    ahead: Vec3,
    away: f32,
    middle: Vec2,
    /// Pixels for a block that is a block away.
    scale: f32,
}

impl Eye {
    /// Where a point is, from the middle of the machine: in pixels, and
    /// towards the viewer. `None` for one behind the eye.
    pub fn place(&self, at: Vec3) -> Option<Vec3> {
        let far = at.dot(self.ahead) + self.away;
        if far < 0.05 {
            return None;
        }
        let across = vec2(at.dot(self.right), -at.dot(self.up)) * self.scale / far;
        let at = self.middle + across;
        Some(at.extend((self.away - far) * DEPTH))
    }

    /// Whether a side at `at` that looks to `out` can be seen.
    pub fn sees(&self, at: Vec3, out: Vec3) -> bool {
        (at + self.ahead * self.away).dot(out) < 0.0
    }

    /// How far the eye is from there.
    pub fn distance(&self, at: Vec3) -> f32 {
        (at + self.ahead * self.away).length()
    }

    /// The machine's side at that pixel.
    fn side(&self, at: Vec2) -> Option<Direction> {
        let from = -self.ahead * self.away;
        let to = (at - self.middle) / self.scale;
        let ray = self.ahead + self.right * to.x - self.up * to.y;
        let hits = Direction::VALUES.into_iter().filter_map(|side| {
            let out = side.step().as_vec3();
            let speed = ray.dot(out);
            if speed >= 0.0 {
                return None;
            }
            let time = (0.5 - from.dot(out)) / speed;
            let hit = from + ray * time;
            let inside = (hit - out * 0.5).abs().max_element() <= 0.5;
            (time > 0.0 && inside).then_some((time, side))
        });
        hits.min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, side)| side)
    }
}

impl Scene {
    /// One seen as a player sees who looks that way, in degrees.
    pub fn seen(to_the_side: f32, down: f32) -> Self {
        Self {
            look: vec2(to_the_side, down.clamp(-STEEPEST, STEEPEST)),
            ..Self::default()
        }
    }

    /// The same for another page, with nothing chosen.
    pub(super) fn again(&self) -> Self {
        Self::seen(self.look.x, self.look.y)
    }

    pub fn eye(&self) -> Option<Eye> {
        let [x, y, w, h] = self.rect?;
        let (yaw, pitch) = (self.look.x.to_radians(), self.look.y.to_radians());
        let ahead = vec3(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        );
        let right = vec3(-yaw.cos(), 0.0, -yaw.sin());
        Some(Eye {
            right,
            up: right.cross(ahead),
            ahead,
            away: AWAY - self.nearer,
            middle: vec2(x + w / 2.0, y + h / 2.0),
            scale: h / 2.0 / (VIEW / 2.0).to_radians().tan(),
        })
    }
}

impl State {
    /// Turns and clicks the scene. `over` says whether the mouse is on it,
    /// with nothing before it.
    pub(super) fn turn_scene(&mut self, screen: &Screen, menu: i32, over: bool, mouse: &Mouse) {
        let Some(at) = screen.scene() else { return };
        let cursor = Vec2::from(mouse.at);
        let scene = &mut self.scene;
        let hovered = scene.eye().and_then(|eye| eye.side(cursor));
        scene.hovered = hovered.filter(|_| over);
        if over && mouse.wheel != 0.0 {
            let nearer = scene.nearer + STEP * mouse.wheel.signum();
            scene.nearer = nearer.clamp(AWAY - FARTHEST, AWAY - NEAREST);
        }
        if !mouse.held {
            scene.dragged = None;
        }
        if let Some(before) = &mut scene.dragged {
            let by = (cursor - *before) / mouse.scale;
            *before = cursor;
            scene.look.x = (scene.look.x + by.x).rem_euclid(360.0);
            scene.look.y = (scene.look.y + by.y).clamp(-STEEPEST, STEEPEST);
        }
        let (Some(widget), Some(block)) = (screen.widgets.get(at), self.block) else {
            return;
        };
        if let Some(button) = mouse.pressed.filter(|_| over) {
            let scene = &mut self.scene;
            scene.clicked = scene.hovered;
            scene.dragged = Some(cursor);
            // One that is chosen already does what its button would.
            if let Some(side) = scene.hovered
                && scene.selected == Some(side)
            {
                let mut data = Vec::new();
                write_varint(&mut data, button);
                data.extend([mouse.shift.into(), mouse.control.into(), side as u8]);
                self.act_above(menu, widget, AGAIN, &data);
            }
        }
        if mouse.released {
            let clicked = self.scene.clicked.take();
            if let Some(side) = clicked.filter(|_| self.scene.hovered == clicked) {
                self.scene.selected = clicked;
                self.act(menu, widget, SELECT, &select(block, side));
            }
        }
    }
}

fn select(block: BlockPos, side: Direction) -> Vec<u8> {
    let mut data = Vec::new();
    write_block_pos(&mut data, (block.x, block.y, block.z));
    write_varint(&mut data, side as u32);
    data
}

impl Screen {
    fn scene(&self) -> Option<usize> {
        let is_scene = |widget: &Widget| matches!(widget.kind, super::Kind::Scene);
        self.widgets.iter().position(is_scene)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(yaw: f32, pitch: f32) -> Scene {
        Scene {
            rect: Some([100.0, 50.0, 200.0, 100.0]),
            ..Scene::seen(yaw, pitch)
        }
    }

    #[test]
    fn it_is_seen_as_the_player_looks() {
        // Who looks south sees the north side, with west to the right.
        let eye = scene(0.0, 0.0).eye().unwrap();
        assert_eq!(eye.side(vec2(200.0, 100.0)), Some(Direction::North));
        let west = eye.place(vec3(-0.5, 0.0, 0.0)).unwrap();
        assert!(west.x > 200.0 && (west.y - 100.0).abs() < 1e-3);
        let up = eye.place(vec3(0.0, 0.5, 0.0)).unwrap();
        assert!(up.y < 100.0);
        assert!(eye.sees(vec3(0.0, 0.0, -0.5), Vec3::NEG_Z));
        assert!(!eye.sees(vec3(0.0, 0.0, 0.5), Vec3::Z));
        assert!(eye.place(vec3(0.0, 0.0, -9.0)).is_none());
        let eye = scene(0.0, 90.0).eye().unwrap();
        assert_eq!(eye.side(vec2(200.0, 100.0)), Some(Direction::Up));
        assert_eq!(eye.side(vec2(101.0, 100.0)), None);
    }

    #[test]
    fn each_side_is_where_it_is_drawn() {
        for (yaw, pitch) in [(30.0, 20.0), (200.0, -40.0), (300.0, 60.0)] {
            let eye = scene(yaw, pitch).eye().unwrap();
            for side in Direction::VALUES {
                let middle = side.step().as_vec3() * 0.5;
                let shown = eye.place(middle).unwrap();
                let hit = eye.side(shown.truncate());
                assert_eq!(hit == Some(side), eye.sees(middle, side.step().as_vec3()));
            }
        }
    }
}
