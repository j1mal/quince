//! Joining with the mod pack a server needs. A run has one pack, so another
//! one takes a restart, which the player is asked about first.

use std::path::PathBuf;

use super::pack_setup::{Outcome, Setup};
use super::*;
use crate::mod_packs::{Choice, Needed, Packs};
use crate::restart::{self, Target};

/// How long a join waits for the server's ping to tell its mods.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

pub(super) struct Modpacks {
    pub packs: Packs,
    /// The add or edit server screen's choice.
    pub edited: Choice,
    /// The join that [`Screen::Modpack`] is about.
    held: Option<Held>,
}

struct Held {
    action: MenuAction,
    back: Screen,
    step: Step,
}

enum Step {
    /// Waiting for the ping since then.
    Checking(Instant),
    /// Another pack is needed, or none.
    Restart(Option<(String, PathBuf)>),
    /// Why the pack isn't known.
    Problem(String),
    /// Getting the pack from PrismLauncher.
    SetUp(Setup),
}

impl Modpacks {
    pub fn new() -> Self {
        Self {
            packs: Packs::scan(),
            edited: Choice::Auto,
            held: None,
        }
    }
}

impl MainMenu {
    /// Holds a join back in `result` that this run's pack doesn't fit.
    pub(super) fn check_modpack(
        &mut self,
        mut result: MainMenuResult,
        key_bindings: &KeyBindings,
    ) -> MainMenuResult {
        let joins = matches!(
            result.action,
            MenuAction::Connect { .. } | MenuAction::PlayWorld { .. }
        );
        if !joins || cfg!(mobile) {
            return result;
        }
        let Some(step) = self.modpack_step(&result.action, None) else {
            return result;
        };
        if let (Step::Checking(_), MenuAction::Connect { server, .. }) = (&step, &result.action)
            && !self.ping_results.read().contains_key(&server.address)
        {
            self.ping_address(&server.address);
        }
        self.modpack.held = Some(Held {
            action: std::mem::replace(&mut result.action, MenuAction::None),
            back: self.screen.clone_screen(),
            step,
        });
        self.set_screen(Screen::Modpack, key_bindings);
        result
    }

    /// What stands between `action` and its join, `None` if nothing does.
    /// `since` is when waiting for the ping began.
    fn modpack_step(&self, action: &MenuAction, since: Option<Instant>) -> Option<Step> {
        let packs = &self.modpack.packs;
        let vanilla = || packs.any_active().then_some(Step::Restart(None));
        let MenuAction::Connect { server, .. } = action else {
            return vanilla();
        };
        let entry = (self.server_list.servers.iter())
            .find(|entry| entry.address == server.address && entry.name == server.name);
        let pings = self.ping_results.read();
        let ping = pings.get(&server.address);
        match packs.needed(entry, ping) {
            Needed::Vanilla => vanilla(),
            Needed::Pack(pack) if pack.is_active() => None,
            Needed::Pack(pack) => Some(Step::Restart(Some((pack.name.clone(), pack.dir.clone())))),
            Needed::Gone(name) => Some(Step::Problem(format!("\"{name}\" isn't installed."))),
            Needed::Unmatched => Some(Step::Problem(
                "None of your modpacks matches this server.".to_owned(),
            )),
            Needed::Hidden => Some(Step::Problem(
                "This server doesn't say which mods it has.".to_owned(),
            )),
            // One that can't be reached fails to join as usual, and without
            // packs or a way to set one up there is nothing to wait for.
            Needed::Unknown => {
                let since = since.unwrap_or_else(Instant::now);
                let waits = (!packs.is_empty() || restart::recordings().is_some())
                    && !matches!(ping, Some(PingState::Failed(_)))
                    && since.elapsed() < PATIENCE;
                waits.then_some(Step::Checking(since))
            }
        }
    }

    /// The mods the server of `action` named, none if it doesn't.
    fn server_mods(&self, action: &MenuAction) -> Vec<pomme_forge::status::ServerMod> {
        let MenuAction::Connect { server, .. } = action else {
            return Vec::new();
        };
        match self.ping_results.read().get(&server.address) {
            Some(PingState::Success { forge_mods, .. }) => forge_mods.clone().unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn ping_address(&self, address: &str) {
        let entry = ServerEntry {
            name: String::new(),
            address: address.to_owned(),
            protocol: None,
            accept_textures: None,
            extra: Default::default(),
        };
        ping_all_servers(
            &self.rt,
            &[entry],
            &self.ping_results,
            &self.ping_generation,
        );
    }

    pub(super) fn build_modpack(
        &mut self,
        screen_w: f32,
        screen_h: f32,
        input: &MenuInput,
        text_width_fn: &dyn Fn(&str, f32) -> f32,
        key_bindings: &KeyBindings,
    ) -> MainMenuResult {
        let Some(mut held) = self.modpack.held.take() else {
            self.set_screen(Screen::ServerList, key_bindings);
            return empty_result();
        };
        if let Step::Checking(since) = held.step {
            match self.modpack_step(&held.action, Some(since)) {
                Some(step) => held.step = step,
                None => {
                    self.set_screen(held.back, key_bindings);
                    let mut result = empty_result();
                    result.action = held.action;
                    return result;
                }
            }
        }
        if let Step::SetUp(setup) = &mut held.step {
            let (mut result, outcome) =
                self.build_pack_setup(setup, screen_w, screen_h, input, text_width_fn);
            match (outcome, held.action) {
                (None, action) => {
                    held.action = action;
                    self.modpack.held = Some(held);
                }
                (Some(Outcome::Record { instance, dir }), MenuAction::Connect { server, .. }) => {
                    self.set_screen(held.back, key_bindings);
                    restart::recording(Target::Server(server.address), instance, dir);
                }
                (Some(outcome), action) => {
                    self.set_screen(held.back, key_bindings);
                    if matches!(outcome, Outcome::Join) {
                        result.action = action;
                    }
                }
            }
            return result;
        }
        let can_set_up = restart::recordings().is_some();
        let (question, detail, yes) = match &held.step {
            Step::Checking(_) => (
                "Checking which modpack the server uses...".to_owned(),
                String::new(),
                "Join Anyway",
            ),
            Step::Restart(Some((name, _))) => (
                format!("Restart to load {name}?"),
                "The game closes, opens again and joins by itself.".to_owned(),
                "Restart and Join",
            ),
            Step::Restart(None) => (
                "Restart without the modpack?".to_owned(),
                "The game closes, opens again and joins by itself.".to_owned(),
                "Restart and Join",
            ),
            Step::Problem(problem) if can_set_up => (
                problem.clone(),
                "Quince can get it from PrismLauncher and then join.".to_owned(),
                "Set Up",
            ),
            Step::SetUp(_) => return empty_result(),
            Step::Problem(problem) => (
                problem.clone(),
                "You can choose a modpack with Edit in the server list.".to_owned(),
                "Join Anyway",
            ),
        };
        let (mut result, choice) = self.build_confirm(
            screen_w,
            screen_h,
            input,
            text_width_fn,
            &question,
            &detail,
            yes,
        );
        match choice {
            None => self.modpack.held = Some(held),
            Some(false) => self.set_screen(held.back, key_bindings),
            Some(true) if can_set_up && matches!(held.step, Step::Problem(_)) => {
                held.step = Step::SetUp(Setup::new(self.server_mods(&held.action)));
                // Its buttons are others.
                self.focus = None;
                self.modpack.held = Some(held);
            }
            Some(true) => {
                self.set_screen(held.back, key_bindings);
                match (held.step, held.action) {
                    (Step::Restart(pack), MenuAction::Connect { server, .. }) => {
                        restart::with_pack(
                            Target::Server(server.address),
                            pack.map(|(_, dir)| dir),
                        );
                    }
                    (Step::Restart(pack), MenuAction::PlayWorld { folder }) => {
                        restart::with_pack(Target::World(folder), pack.map(|(_, dir)| dir));
                    }
                    (_, action) => result.action = action,
                }
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(address: &str) -> MainMenuResult {
        let mut result = empty_result();
        result.action = MenuAction::Connect {
            server: JoinedServer::unlisted(address.into()),
            username: "tester".into(),
            protocol: None,
        };
        result
    }

    /// Without packs, joining is Pomme's: at once, with no ping first.
    #[test]
    fn without_packs_a_join_goes_ahead() {
        let mut keys = KeyBindings::default();
        let mut menu = test_menu("pomme-modpack-none-test", &mut keys);
        menu.modpack.packs = Packs::default();
        let result = menu.check_modpack(join("example.com"), &keys);
        assert!(matches!(result.action, MenuAction::Connect { .. }));
        assert!(matches!(menu.screen, Screen::Main));
    }

    #[test]
    fn an_unmatched_server_asks_and_cancel_goes_back() {
        let mut keys = KeyBindings::default();
        let mut menu = test_menu("pomme-modpack-ask-test", &mut keys);
        menu.modpack.packs = Packs::default();
        menu.set_screen(Screen::ServerList, &keys);
        menu.ping_results.write().insert(
            "example.com".into(),
            PingState::Success {
                motd: Vec::new(),
                players: None,
                latency_ms: 1,
                version: "1.20.1".into(),
                protocol: 763,
                compat: Compat::Translated,
                favicon_rgba: None,
                player_names: Vec::new(),
                forge_mods: Some(vec![pomme_forge::status::ServerMod {
                    id: "somemod".into(),
                    version: None,
                }]),
            },
        );
        let result = menu.check_modpack(join("example.com"), &keys);
        assert!(matches!(result.action, MenuAction::None));
        assert!(matches!(menu.screen, Screen::Modpack));
        let width = |text: &str, scale: f32| text.len() as f32 * scale;
        let escape = MenuInput {
            escape: true,
            ..Default::default()
        };
        let result = menu.build(854.0, 480.0, &escape, &mut keys, width);
        assert!(matches!(result.action, MenuAction::None));
        assert!(matches!(menu.screen, Screen::ServerList));
    }
}
