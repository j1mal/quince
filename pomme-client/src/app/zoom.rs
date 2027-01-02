//! Just Zoom: the view drawn closer while its key is held or a spyglass is
//! raised, and the wheel for how close. Its settings are the mod's own.

use std::time::{Duration, Instant};

use pomme_protocol::codec::Reader;

use super::phases::in_game::GameState;
use crate::net::NetworkEvent;
use crate::pack_features::Feature;
use crate::renderer::Renderer;
use crate::ui::text::TextSpan;

const CHANNEL: &str = "justzoom:zoom_rules";
/// The narrowest field of view, in degrees.
const MIN_FOV: f64 = 0.1;
const MAX_FOV: f64 = 170.0;
/// How far of the way to the narrowest the key alone goes.
const BASE: f64 = 0.75;
/// What a step of the wheel multiplies by.
const STEP: f64 = 1.5;
/// What the picture follows the wheel by in a tick.
const FOLLOW: f64 = 1.728;
/// Seconds from the plain view to the zoomed one, and back.
const IN: f32 = 0.3;
const OUT: f32 = 0.2;
const WARN_EVERY: Duration = Duration::from_secs(3);
const GOLD: [f32; 4] = [1.0, 2.0 / 3.0, 0.0, 1.0];

pub struct Zoom {
    /// Chosen with the wheel; kept for the next zoom.
    chosen: Option<f64>,
    /// What the picture has on its way to the chosen one.
    followed: f64,
    /// 0 for the plain view, 1 for the zoomed one.
    progress: f32,
    active: bool,
    key_down: bool,
    by_key: bool,
    /// The server lets the key zoom.
    allowed: bool,
    warned: Option<Instant>,
    /// The field of view before the zoom, in degrees.
    fov: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            chosen: None,
            followed: 1.0,
            progress: 0.0,
            active: false,
            key_down: false,
            by_key: false,
            allowed: true,
            warned: None,
            fov: 70.0,
        }
    }
}

impl Zoom {
    /// Zooming now, which hides the HUD and the hands.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_allowed(&mut self, allowed: bool) {
        self.allowed = allowed;
    }

    /// The size of a raised spyglass' tube, while it grows with the zoom.
    pub fn scope_scale(&self) -> f32 {
        0.5 + 0.625 * self.progress
    }

    /// `lines` the wheel turned, up being closer.
    pub fn scroll(&mut self, lines: f32) {
        if lines.is_finite() && lines != 0.0 {
            let wanted = self.target() * STEP.powf(f64::from(lines));
            self.chosen = Some(wanted.clamp(1.0, most(self.fov)));
        }
    }

    fn target(&self) -> f64 {
        let chosen = self.chosen.unwrap_or_else(|| base(self.fov));
        chosen.clamp(1.0, most(self.fov))
    }

    /// Moves `dt` seconds on; returns what the picture is enlarged by.
    fn advance(&mut self, active: bool, fov: f32, dt: f32) -> f32 {
        self.active = active;
        self.fov = f64::from(fov).clamp(MIN_FOV, MAX_FOV);
        let target = self.target();
        if active && self.progress > 0.0 {
            let step = FOLLOW.ln() * 20.0 * f64::from(dt.max(0.0));
            let (from, to) = (self.followed.ln(), target.ln());
            self.followed = (from + (to - from).clamp(-step, step)).exp();
        } else if self.progress <= 0.0 {
            self.followed = target;
        }
        self.followed = self.followed.clamp(1.0, most(self.fov));
        let step = dt.max(0.0) / if active { IN } else { -OUT };
        self.progress = (self.progress + step).clamp(0.0, 1.0);
        self.followed.powf(f64::from(self.progress)) as f32
    }
}

/// `fov` in degrees to the half angle's tangent.
fn half_tan(fov: f64) -> f64 {
    (fov.to_radians() * 0.5).tan()
}

fn most(fov: f64) -> f64 {
    (half_tan(fov) / half_tan(MIN_FOV)).max(1.0)
}

fn base(fov: f64) -> f64 {
    (half_tan(fov) / half_tan(fov + (MIN_FOV - fov) * BASE)).max(1.0)
}

/// The server's word on the key, for a `custom_payload` that is one.
pub fn event(payload: &[u8]) -> Option<Result<NetworkEvent, String>> {
    let mut data = Reader::new(payload);
    if data.utf(256).ok()? != CHANNEL || data.u8().ok()? != 0 {
        return None;
    }
    let allowed = data.bool().map_err(|e| e.to_string());
    Some(allowed.map(NetworkEvent::ZoomAllowed))
}

/// One frame: the key and the spyglass, the sound, and the view.
pub fn frame(
    game: &mut GameState,
    renderer: &mut Renderer,
    audio: &crate::audio::AudioEngine,
    key_down: bool,
    dt: f32,
) {
    if !Feature::Zoom.is_on() {
        return;
    }
    let free = game.input_live();
    let key_down = key_down && free;
    let zoom = &mut game.zoom;
    if key_down && !zoom.key_down && !zoom.allowed {
        let now = Instant::now();
        if zoom.warned.is_none_or(|at| now - at >= WARN_EVERY) {
            zoom.warned = Some(now);
            let key = "justzoom.server.standalone_zoom_disabled";
            let text = crate::lang::translate(key)
                .unwrap_or("This server disabled zooming with the zoom key.");
            game.chat
                .push_message(vec![TextSpan::new(text.to_owned(), GOLD)]);
        }
    }
    zoom.key_down = key_down;
    let by_key = key_down && zoom.allowed;
    if by_key != zoom.by_key {
        zoom.by_key = by_key;
        let sound = if by_key { "use" } else { "stop_using" };
        let sound = format!("item.spyglass.{sound}");
        crate::player::interaction::held::play(audio, &sound, game.player.position.into(), 1.0);
    }
    let active = by_key || (free && game.interaction.scoping());
    let scale = zoom.advance(active, renderer.unzoomed_fov_degrees(), dt);
    renderer.set_zoom(scale, active);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_goes_three_quarters_of_the_way() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.advance(false, 70.0, 0.1), 1.0);
        for _ in 0..4 {
            zoom.advance(true, 70.0, 0.1);
        }
        let scale = f64::from(zoom.advance(true, 70.0, 0.1));
        // 70 and a quarter of it, with the narrowest's share.
        let expected = half_tan(70.0) / half_tan(17.575);
        assert!((scale - expected).abs() < 1.0e-4, "{scale} {expected}");
        assert!(zoom.active());
        for _ in 0..3 {
            zoom.advance(false, 70.0, 0.1);
        }
        assert_eq!(zoom.advance(false, 70.0, 0.1), 1.0);
    }

    #[test]
    fn the_wheel_steps_and_is_kept_and_has_ends() {
        let mut zoom = Zoom::default();
        zoom.advance(true, 70.0, 1.0);
        let before = zoom.target();
        zoom.scroll(1.0);
        assert!((zoom.target() / before - STEP).abs() < 1.0e-9);
        zoom.scroll(f32::NAN);
        zoom.advance(false, 70.0, 1.0);
        assert!((zoom.target() / before - STEP).abs() < 1.0e-9);
        zoom.scroll(-1000.0);
        assert_eq!(zoom.target(), 1.0);
        zoom.scroll(1000.0);
        assert!((zoom.target() - most(70.0)).abs() < 1.0e-9);
    }

    #[test]
    fn the_servers_word_is_read() {
        let mut payload = vec![CHANNEL.len() as u8];
        payload.extend(CHANNEL.as_bytes());
        assert!(event(&payload).is_none());
        payload.push(0);
        assert!(event(&payload).unwrap().is_err());
        payload.push(0);
        assert!(matches!(
            event(&payload),
            Some(Ok(NetworkEvent::ZoomAllowed(false)))
        ));
    }
}
