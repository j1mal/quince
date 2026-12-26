//! Getting a server's pack from PrismLauncher: which one it is, how to
//! install it there, and the start of its recording.

use std::path::{Path, PathBuf};

use pomme_forge::status::ServerMod;

use super::*;
use crate::mod_packs::Fit;
use crate::prism::{self, Instance, Watch};
use crate::restart;

/// Packs on one page, and missing mods named.
const ROWS: usize = 4;
const NAMED: usize = 3;
const ROW_W: f32 = 310.0;
const BTN_W: f32 = 150.0;
const LINE: f32 = 12.0;

pub(super) struct Setup {
    /// Empty if the server doesn't name them.
    server: Vec<ServerMod>,
    watch: Watch,
    view: View,
    page: usize,
}

enum View {
    List,
    /// Installing one, these being there already.
    Install(Vec<String>),
    Ready(Instance),
}

pub(super) enum Outcome {
    Cancel,
    /// Joins without the pack.
    Join,
    Record {
        instance: String,
        dir: PathBuf,
    },
}

#[derive(Clone)]
enum Press {
    Do(fn()),
    Page,
    Pick(Instance),
    Install,
    List,
    End(EndBy),
}

/// Lines of text, the buttons under them, and those at the bottom.
type Contents = (
    Vec<String>,
    Vec<(String, Press)>,
    Vec<(&'static str, Press)>,
);

#[derive(Clone)]
enum EndBy {
    Cancel,
    Join,
    Record,
}

impl Setup {
    pub fn new(server: Vec<ServerMod>) -> Self {
        Self::with(server, Watch::start())
    }

    fn with(server: Vec<ServerMod>, watch: Watch) -> Self {
        Self {
            server,
            watch,
            view: View::List,
            page: 0,
        }
    }

    /// Prism's packs, the likeliest first; `None` until they were read.
    fn packs(&self) -> Option<Vec<(Instance, Fit)>> {
        let mut packs: Vec<_> = (self.watch.get()?.into_iter())
            .map(|pack| {
                let fit = Fit::of(&pack.mods, &self.server);
                (pack, fit)
            })
            .collect();
        packs
            .sort_by_key(|(pack, fit)| std::cmp::Reverse((fit.shared, fit.same, !pack.mods.len())));
        Some(packs)
    }

    /// What the open view shows.
    fn contents(&mut self) -> Contents {
        let cancel = ("Cancel", Press::End(EndBy::Cancel));
        let join = ("Join Anyway", Press::End(EndBy::Join));
        let packs = self.packs();
        if let (View::Install(before), Some(packs)) = (&self.view, &packs)
            && let Some((new, _)) = packs.iter().find(|(pack, _)| !before.contains(&pack.id))
        {
            self.view = View::Ready(new.clone());
        }
        // Mods may have been added to it since.
        if let (View::Ready(pack), Some(packs)) = (&mut self.view, &packs)
            && let Some((now, _)) = packs.iter().find(|(other, _)| other.id == pack.id)
        {
            *pack = now.clone();
        }
        match &self.view {
            _ if prism::program().is_none() && !cfg!(test) => (
                vec![
                    "Quince gets modpacks from PrismLauncher, a free launcher.".into(),
                    "Install it, sign in with Microsoft there, then come back here.".into(),
                ],
                vec![(
                    "Get PrismLauncher".into(),
                    Press::Do(|| crate::util::open_url("https://prismlauncher.org/download/")),
                )],
                vec![join, cancel],
            ),
            View::List => {
                let Some(packs) = packs else {
                    let text = vec!["Looking for PrismLauncher's modpacks...".into()];
                    return (text, Vec::new(), vec![join, cancel]);
                };
                let text = match packs.is_empty() {
                    true => "PrismLauncher has no Forge 1.20.1 modpack yet.",
                    false => "Which of PrismLauncher's modpacks does this server use?",
                };
                let pages = packs.len().div_ceil(ROWS).max(1);
                self.page %= pages;
                let label = |pack: &Instance, fit: &Fit| match fit.wanted() {
                    0 => pack.title.clone(),
                    wanted => format!("{} ({} of {wanted} mods)", pack.title, fit.same + fit.other),
                };
                let mut rows: Vec<_> = (packs.into_iter())
                    .skip(self.page * ROWS)
                    .take(ROWS)
                    .map(|(pack, fit)| (label(&pack, &fit), Press::Pick(pack)))
                    .collect();
                if pages > 1 {
                    let label = format!("More ({} of {pages})", self.page + 1);
                    rows.push((label, Press::Page));
                }
                rows.push(("Install a New One".into(), Press::Install));
                (vec![text.into()], rows, vec![join, cancel])
            }
            View::Install(_) => (
                [
                    "1. In PrismLauncher, press Add Instance.",
                    "2. Find the server's modpack and install it, in the server's version.",
                    "3. If it lists missing mods, press Open Missing and download each.",
                    "Press it again until none are left. Don't press Skip.",
                    "",
                    "The next step opens here by itself once it is installed.",
                ]
                .map(str::to_owned)
                .to_vec(),
                vec![("Open PrismLauncher".into(), Press::Do(prism::open))],
                vec![("Back", Press::List), cancel],
            ),
            View::Ready(pack) => {
                let fit = Fit::of(&pack.mods, &self.server);
                let mut text = vec![match &pack.version {
                    Some(version) => format!("{} ({version})", pack.title),
                    None => pack.title.clone(),
                }];
                text.extend(verdict(&fit));
                text.extend(
                    [
                        "",
                        "Quince closes, and the real game opens once to record the pack.",
                        "Leave its window alone. A big pack can take 10 minutes or more.",
                        "Then Quince opens again and joins.",
                    ]
                    .map(str::to_owned),
                );
                let start = match fit.missing.is_empty() {
                    true => "Start",
                    false => "Start Anyway",
                };
                (
                    text,
                    vec![(start.into(), Press::End(EndBy::Record))],
                    vec![("Back", Press::List), cancel],
                )
            }
        }
    }

    fn press(&mut self, press: Press) -> Option<Outcome> {
        match press {
            Press::Do(run) => run(),
            Press::Page => self.page += 1,
            Press::Pick(pack) => self.view = View::Ready(pack),
            Press::List => self.view = View::List,
            Press::Install => {
                let known = self.watch.get().unwrap_or_default();
                self.view = View::Install(known.into_iter().map(|pack| pack.id).collect());
                if !cfg!(test) {
                    prism::open();
                }
            }
            Press::End(EndBy::Cancel) => return Some(Outcome::Cancel),
            Press::End(EndBy::Join) => return Some(Outcome::Join),
            Press::End(EndBy::Record) => {
                let View::Ready(pack) = &self.view else {
                    return None;
                };
                return Some(Outcome::Record {
                    dir: free(&restart::recordings()?, pack),
                    instance: pack.id.clone(),
                });
            }
        }
        None
    }
}

/// What the player should know about a pack's mods before recording it.
fn verdict(fit: &Fit) -> Vec<String> {
    if fit.wanted() == 0 {
        return vec![
            "The server doesn't say which mods it has, so check that it's the right one.".into(),
        ];
    }
    let mut lines = vec![format!(
        "It has {} of the server's {} mods.",
        fit.same + fit.other,
        fit.wanted()
    )];
    if !fit.missing.is_empty() {
        let mut named = fit.missing[..fit.missing.len().min(NAMED)].join(", ");
        if fit.missing.len() > NAMED {
            named += &format!(" and {} more", fit.missing.len() - NAMED);
        }
        lines.push(format!("Missing: {named}."));
        lines.push(match fit.enough() {
            true => "Add them in PrismLauncher first, or joining may fail.".into(),
            false => "This looks like another modpack.".into(),
        });
    }
    if fit.outdated() {
        lines.push(format!(
            "{} have another version than the server's: check the pack's version.",
            fit.other
        ));
    }
    lines
}

/// A folder in `packs` for `pack` that isn't there yet.
fn free(packs: &Path, pack: &Instance) -> PathBuf {
    let mut name = pack.title.clone();
    if let Some(version) = &pack.version
        && !name.contains(version.as_str())
    {
        name += &format!(" {version}");
    }
    // Quotes and the like can't be in a folder's name, nor a dot at its end.
    let name: String = (name.chars())
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .take(80)
        .collect();
    let name = match name.trim_matches([' ', '.', '-']) {
        "" => "Modpack",
        name => name,
    };
    let names = std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name} ({n})")));
    let mut dirs = names.map(|name| packs.join(name));
    dirs.find(|dir| !dir.exists())
        .unwrap_or_else(|| packs.join(name))
}

impl MainMenu {
    pub(super) fn build_pack_setup(
        &mut self,
        setup: &mut Setup,
        screen_w: f32,
        screen_h: f32,
        input: &MenuInput,
        text_width_fn: &dyn Fn(&str, f32) -> f32,
    ) -> (MainMenuResult, Option<Outcome>) {
        if input.escape {
            return (empty_result(), Some(Outcome::Cancel));
        }
        let gs = self.gui_scale(screen_w, screen_h);
        let fs = common::FONT_SIZE * gs;
        let cx = common::gui_half_width(screen_w, gs);
        let (text, rows, last) = setup.contents();

        let mut elements = vec![MenuElement::BlurBackground];
        let mut any_hovered = false;
        let mut line = |y: f32, text: String, color| {
            elements.push(MenuElement::Text {
                x: cx,
                y: y * gs,
                text,
                scale: fs,
                color,
                centered: true,
            });
        };
        line(15.0, "Set Up the Modpack".into(), WHITE);
        let mut y = 36.0;
        for text in text {
            line(y, text, WHITE);
            y += LINE;
        }
        y += 6.0;

        self.focus_advance(input);
        let mut ctx = self.make_focus_ctx(input);
        let mut pressed = None;
        let row_x = common::gui_centered(screen_w, ROW_W, gs);
        let last_x = common::gui_centered(screen_w, 2.0 * BTN_W + BTN_GAP, gs);
        let last_y = common::gui_from_bottom(screen_h, 28.0, gs);
        let rows = rows.into_iter().enumerate().map(|(i, (label, press))| {
            let y = (y + i as f32 * (common::BTN_H + BTN_GAP)) * gs;
            (row_x, y, ROW_W, label, press)
        });
        let last = last.into_iter().enumerate().map(|(i, (label, press))| {
            let x = last_x + i as f32 * (BTN_W + BTN_GAP) * gs;
            (x, last_y, BTN_W, label.to_owned(), press)
        });
        for (x, y, w, label, press) in rows.chain(last) {
            if push_button_f(
                &mut elements,
                &mut ctx,
                &mut any_hovered,
                input.cursor,
                input.clicked,
                x,
                y,
                w * gs,
                common::BTN_H * gs,
                gs,
                &label,
                true,
            ) {
                pressed = Some(press);
            }
        }
        self.finish_focus(&ctx);
        push_bottom_text(
            &mut elements,
            screen_w,
            screen_h,
            gs,
            &self.version,
            text_width_fn,
        );
        let result = MainMenuResult {
            elements,
            action: MenuAction::None,
            cursor_pointer: any_hovered,
            clicked_button: (input.clicked && any_hovered) || ctx.fired,
        };
        (result, pressed.and_then(|press| setup.press(press)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str, mods: &[&str]) -> Instance {
        Instance {
            id: id.into(),
            title: format!("{id}'s title"),
            version: None,
            mods: (mods.iter())
                .map(|id| (id.to_string(), "1".to_owned()))
                .collect(),
        }
    }

    fn setup(packs: Vec<Instance>, server: &[&str]) -> Setup {
        let server = (server.iter())
            .map(|id| ServerMod {
                id: id.to_string(),
                version: Some("1".into()),
            })
            .collect();
        Setup::with(server, Watch::fixed(packs))
    }

    #[test]
    fn the_closest_pack_comes_first_and_skipped_mods_are_named() {
        let packs = vec![pack("far", &["x"]), pack("near", &["a", "b", "x"])];
        let mut setup = setup(packs, &["a", "b", "c", "d", "e", "f"]);
        let (_, rows, _) = setup.contents();
        let labels: Vec<_> = rows.iter().map(|(label, _)| &**label).collect();
        assert_eq!(
            labels,
            [
                "near's title (2 of 6 mods)",
                "far's title (0 of 6 mods)",
                "Install a New One"
            ]
        );
        assert!(setup.press(rows[0].1.clone()).is_none());
        let (text, rows, _) = setup.contents();
        assert!(text.contains(&"Missing: c, d, e and 1 more.".to_owned()));
        assert_eq!(rows[0].0, "Start Anyway");
    }

    #[test]
    fn a_newly_installed_pack_is_picked_by_itself() {
        let mut setup = setup(vec![pack("old", &["a"])], &["a"]);
        setup.press(Press::Install);
        setup.contents();
        assert!(matches!(setup.view, View::Install(_)));
        setup.watch = Watch::fixed(vec![pack("old", &["a"]), pack("new", &["a"])]);
        let (_, rows, _) = setup.contents();
        assert!(matches!(&setup.view, View::Ready(pack) if pack.id == "new"));
        assert_eq!(rows[0].0, "Start");
    }

    #[test]
    fn many_packs_come_in_pages() {
        let names: Vec<_> = (0..9).map(|i| format!("p{i}")).collect();
        let mut setup = setup(names.iter().map(|name| pack(name, &[])).collect(), &[]);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..3 {
            let (_, rows, _) = setup.contents();
            assert!(rows.len() <= ROWS + 2);
            seen.extend(rows.into_iter().filter_map(|(_, press)| match press {
                Press::Pick(pack) => Some(pack.id),
                _ => None,
            }));
            setup.press(Press::Page);
        }
        assert_eq!(seen.len(), 9);
    }

    #[test]
    fn a_folder_is_named_by_pack_and_version_and_is_new() {
        let root = tempfile::tempdir().unwrap();
        let mut odd = pack("a", &[]);
        odd.title = "-Better: \"MC\" [FORGE]".into();
        odd.version = Some("v66.1".into());
        let first = free(root.path(), &odd);
        assert_eq!(first, root.path().join("Better MC [FORGE] v66.1"));
        std::fs::create_dir(&first).unwrap();
        let second = root.path().join("Better MC [FORGE] v66.1 (2)");
        assert_eq!(free(root.path(), &odd), second);
        odd.title = "??".into();
        odd.version = None;
        assert_eq!(free(root.path(), &odd), root.path().join("Modpack"));
    }
}
