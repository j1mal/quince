//! What closes in on the view: the fog inside lava and powder snow and under
//! Blindness and Darkness, the spyglass' tube, frost, and the bend of portals
//! and Nausea.

use glam::{DVec3, FloatExt, Vec3};

use super::in_game::GameState;
use crate::renderer::Renderer;
use crate::renderer::pipelines::menu_overlay::{MenuElement, ViewFrame};
use crate::world::block::FluidKind;
use crate::world::block::compat::FluidFog;

/// `Entity.getTicksRequiredToFreeze`.
const TICKS_TO_FREEZE: i32 = 140;
/// `MobEffects.DARKNESS`' blend, in ticks.
const DARKNESS_BLEND: f32 = 22.0;
/// The tube's size on being raised, and where it grows to.
const SCOPE_RAISED: f32 = 0.5;
const SCOPE_FULL: f32 = 1.125;

/// The fog of what `camera` is in, or of the player's effects: `None` in
/// plain air. Water has its own.
pub fn close_fog(game: &GameState, camera: DVec3) -> Option<FluidFog> {
    if let Some(fluid) = game.player.eyes_in_mod_fluid {
        return Some(fluid.fog());
    }
    let far = (game.last_render_distance * 16) as f32;
    let spectator = crate::player::is_spectator(game.player.game_mode);
    let inside = |color, start, end| {
        let (start, end) = if spectator {
            (-8.0, far * 0.5)
        } else {
            (start, end)
        };
        Some(FluidFog { color, start, end })
    };
    // `Camera.getFluidInCamera`.
    if in_lava(game, camera) {
        let (start, end) = if game.player.effects.has("fire_resistance") {
            (0.0, 3.0)
        } else {
            (0.25, 1.0)
        };
        return inside([0.6, 0.1, 0.0], start, end);
    }
    let block = crate::position::BlockPos::containing(camera);
    let state = game.chunk_store.get_block_state(block.x, block.y, block.z);
    let table = game.block_registry.block_state_table();
    if table.block_state_data(state).id() == "powder_snow" {
        return inside([0.623, 0.734, 0.785], 0.0, 2.0);
    }
    let effect = |name| game.player.effects.duration(name);
    let fog = game.environment_probe.at(1.0).fog_color;
    if let Some(left) = effect("blindness") {
        return Some(blindness_fog(left, far, fog));
    }
    effect("darkness").map(|left| darkness_fog(left, far, fog))
}

/// How much of an effect there is with `left` ticks to go, fading over the
/// last `over`; a negative time never ends.
fn strength(left: i32, over: f32) -> f32 {
    if left < 0 {
        1.0
    } else {
        (left as f32 / over).min(1.0)
    }
}

/// `FogRenderer.BlindnessFogFunction`.
fn blindness_fog(left: i32, far: f32, color: Vec3) -> FluidFog {
    let strength = strength(left, 20.0);
    let end = far.lerp(5.0, strength);
    FluidFog {
        color: (color * (1.0 - strength).powi(2)).to_array(),
        start: end * 0.25,
        end,
    }
}

/// `FogRenderer.DarknessFogFunction`.
// TODO: its fading in, which needs the time since it began, and the pulsing
// of the light with it.
fn darkness_fog(left: i32, far: f32, color: Vec3) -> FluidFog {
    let strength = strength(left, DARKNESS_BLEND);
    let end = far.lerp(15.0, strength);
    FluidFog {
        color: (color * (1.0 - strength).powi(2)).to_array(),
        start: end * 0.75,
        end,
    }
}

/// `LocalPlayer.spinningEffectIntensity`, from a portal or Nausea.
fn spin(game: &GameState, partial_tick: f32) -> f32 {
    let player = &game.player;
    (player.prev_portal_effect_intensity).lerp(player.portal_effect_intensity, partial_tick)
}

/// How much of a portal lies over the screen: none under Nausea.
pub fn portal(game: &GameState, partial_tick: f32) -> f32 {
    if game.player.effects.has("nausea") {
        return 0.0;
    }
    spin(game, partial_tick)
}

/// Bends the view in a portal and under Nausea.
pub fn warp(renderer: &mut Renderer, game: &GameState, partial_tick: f32) {
    let nauseous = game.player.effects.has("nausea");
    let speed = if nauseous { 7.0 } else { 20.0 };
    // Turned all the way after 360 ticks at either speed.
    let ticks = (game.tick_count % 360) as f32 + partial_tick;
    renderer.set_view_warp(spin(game, partial_tick), ticks * speed);
}

/// Whether `eye` is below the surface of lava.
pub fn in_lava(game: &GameState, eye: DVec3) -> bool {
    let at = crate::position::BlockPos::containing(eye);
    let table = game.block_registry.block_state_table();
    let state = game.chunk_store.get_block_state(at.x, at.y, at.z);
    let fluid = table.block_state_data(state).fluid();
    fluid.kind == FluidKind::Lava
        && eye.y
            < f64::from(at.y)
                + crate::player::water_height(&game.chunk_store, table, at.x, at.y, at.z, fluid)
}

/// The spyglass and frost over the world, `dt` seconds after the last frame.
pub fn push(
    elements: &mut Vec<MenuElement>,
    game: &mut GameState,
    first_person: bool,
    (w, h): (f32, f32),
    dt: f32,
) {
    if first_person {
        let scale = &mut game.interaction.scope_scale;
        let shown = *scale;
        *scale = scale.lerp(SCOPE_FULL, (0.5 * dt * 20.0).min(1.0));
        if game.interaction.scoping() {
            push_scope(elements, w, h, shown);
        } else {
            game.interaction.scope_scale = SCOPE_RAISED;
        }
    }
    let frozen = game.player.frozen_ticks.clamp(0, TICKS_TO_FREEZE);
    if frozen > 0 {
        elements.push(MenuElement::ViewFrame {
            frame: ViewFrame::Frost,
            rect: [0.0, 0.0, w, h],
            alpha: frozen as f32 / TICKS_TO_FREEZE as f32,
        });
    }
}

/// A raised spyglass' tube while a zoom mod hides the rest of the HUD.
pub fn push_zoomed_scope(elements: &mut Vec<MenuElement>, game: &GameState, (w, h): (f32, f32)) {
    if game.interaction.scoping() {
        push_scope(elements, w, h, game.zoom.scope_scale());
    }
}

/// `Gui.renderSpyglassOverlay`: the tube, and black around it.
fn push_scope(elements: &mut Vec<MenuElement>, w: f32, h: f32, scale: f32) {
    let size = (w.min(h) * scale).floor();
    let (x, y) = (((w - size) / 2.0).floor(), ((h - size) / 2.0).floor());
    elements.push(MenuElement::ViewFrame {
        frame: ViewFrame::Spyglass,
        rect: [x, y, size, size],
        alpha: 1.0,
    });
    let (right, bottom) = (x + size, y + size);
    for [x, y, w, h] in [
        [0.0, bottom, w, h - bottom],
        [0.0, 0.0, w, y],
        [0.0, y, x, size],
        [right, y, w - right, size],
    ] {
        if w > 0.0 && h > 0.0 {
            elements.push(MenuElement::Rect {
                x,
                y,
                w,
                h,
                corner_radius: 0.0,
                color: [0.0, 0.0, 0.0, 1.0],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blindness_closes_in_and_lifts() {
        let fog = blindness_fog(400, 160.0, Vec3::ONE);
        assert_eq!((fog.start, fog.end, fog.color), (1.25, 5.0, [0.0; 3]));
        assert_eq!(blindness_fog(-1, 160.0, Vec3::ONE).end, 5.0);
        let lifting = blindness_fog(10, 160.0, Vec3::ONE);
        assert_eq!((lifting.end, lifting.color), (82.5, [0.25; 3]));
        assert_eq!(darkness_fog(400, 160.0, Vec3::ONE).end, 15.0);
    }

    /// Nothing of the world shows beside the tube.
    #[test]
    fn the_scope_covers_the_screen() {
        let mut elements = Vec::new();
        push_scope(&mut elements, 1280.0, 720.0, 1.0);
        let area: f32 = elements
            .iter()
            .map(|element| match element {
                MenuElement::Rect { w, h, .. } => w * h,
                MenuElement::ViewFrame { rect, .. } => rect[2] * rect[3],
                _ => 0.0,
            })
            .sum();
        assert_eq!(area, 1280.0 * 720.0);
    }
}
