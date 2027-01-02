//! Waybound's mark over a villager whose request can be handed in: an
//! exclamation mark over what lies between, as its `OfferMarkers` draws it.

use glam::DVec3;

use super::common::rgb;
use crate::entity::LivingEntity;
use crate::net::waybound::requests::Request;
use crate::renderer::pipelines::menu_overlay::MenuElement;
use crate::world::waypoints::{WaypointCamera, project_point_to_screen};

/// In blocks: the farthest, and where it starts to fade.
const RANGE: f64 = 24.0;
const FADES: f64 = 4.0;
/// Ticks between two looks for villagers.
const PAUSE: u64 = 10;
const ABOVE: f64 = 0.55;

const EDGE: u32 = 0x30_291F;
const LIGHT: u32 = 0xFF_F0B3;
const GOLD: u32 = 0xFF_D85A;

#[derive(Default)]
pub struct Ready {
    /// Entity ids of those in sight.
    villagers: Vec<i32>,
    next: u64,
}

impl Ready {
    /// Looks for the givers of `requests` among the entities near `feet`.
    pub fn look<'a>(
        &mut self,
        now: u64,
        requests: &[Request],
        feet: DVec3,
        entities: impl Iterator<Item = (i32, &'a LivingEntity)>,
        in_sight: impl Fn(&LivingEntity) -> bool,
    ) {
        if now < self.next && self.next - now <= PAUSE {
            return;
        }
        self.next = now + PAUSE;
        self.villagers.clear();
        let asks = |entity: &LivingEntity| {
            (requests.iter()).any(|ask| ask.ready && !ask.board_only && ask.villager == entity.uuid)
        };
        if !requests.iter().any(|ask| ask.ready) {
            return;
        }
        let near = |entity: &LivingEntity| {
            let way = (*entity.position - feet).abs();
            way.max_element() < RANGE
        };
        self.villagers.extend(
            entities
                .filter(|(_, entity)| asks(entity) && near(entity) && in_sight(entity))
                .map(|(id, _)| id),
        );
    }

    /// When `scoping`, only inside the spyglass' picture.
    pub fn draw<'a>(
        &self,
        elements: &mut Vec<MenuElement>,
        (sw, sh, gs): (f32, f32, f32),
        camera: &WaypointCamera,
        scoping: bool,
        find: impl Fn(i32) -> Option<&'a LivingEntity>,
    ) {
        for entity in self.villagers.iter().filter_map(|id| find(*id)) {
            let height = crate::entity::living_entity_dimensions(entity).height;
            let top = *entity.position + DVec3::Y * (f64::from(height) + ABOVE);
            let way = top - camera.position;
            if (camera.view_rot_proj * way.as_vec3().extend(1.0)).w <= 0.5 {
                continue;
            }
            let at = project_point_to_screen(camera, top);
            let alpha = ((RANGE - way.length()) / FADES).clamp(0.0, 1.0);
            let alpha = (alpha * 255.0).floor() as f32;
            if entity.health <= 0.0 || alpha < 16.0 {
                continue;
            }
            let (half_w, half_h) = (sw / gs / 2.0, sh / gs / 2.0);
            let (dx, dy) = ((at.x * half_w).round(), (-at.y * half_h).round());
            if scoping {
                let reach = (half_w.min(half_h) * 0.94).floor();
                if dx.abs() + 10.0 > reach || dy.abs() + 10.0 > reach {
                    continue;
                }
            }
            let at = ((half_w + dx).round(), (half_h + dy).round() - 10.0);
            part(elements, at, 12.0, gs, alpha / 255.0);
            part(elements, (at.0, at.1 + 14.0), 6.0, gs, alpha / 255.0);
        }
    }
}

/// A stroke of the mark, eight wide, with an edge.
fn part(elements: &mut Vec<MenuElement>, (x, y): (f32, f32), h: f32, gs: f32, alpha: f32) {
    let mut fill = |[x0, y0, x1, y1]: [f32; 4], color: u32| {
        let [r, g, b, _] = rgb(color);
        elements.push(MenuElement::Rect {
            x: x0 * gs,
            y: y0 * gs,
            w: (x1 - x0) * gs,
            h: (y1 - y0) * gs,
            corner_radius: 0.0,
            color: [r, g, b, alpha],
        });
    };
    let (left, right, bottom) = (x - 4.0, x + 4.0, y + h);
    fill([left, y, right, y + 1.0], EDGE);
    fill([left, bottom - 1.0, right, bottom], EDGE);
    fill([left, y + 1.0, left + 1.0, bottom - 1.0], EDGE);
    fill([right - 1.0, y + 1.0, right, bottom - 1.0], EDGE);
    fill([left + 1.0, y + 1.0, left + 2.0, bottom - 1.0], LIGHT);
    fill([left + 2.0, y + 1.0, right - 1.0, bottom - 1.0], GOLD);
}
