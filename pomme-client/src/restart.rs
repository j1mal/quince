//! Starting again by itself, for a modded server that numbers the pack's
//! content its own way or for another pack. The tables built from a pack and
//! its numbers live as long as the process.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::net::connection::{ConnectionError, Transport};

/// Set to the server a restart was for, so that one failing the same way
/// again ends with its message.
const RESTARTED_FOR: &str = "QUINCE_RESTARTED_FOR";
const JOIN: &str = "--quick-access-multiplayer";
const OPEN: &str = "--quick-access-singleplayer";
const PACK: &str = "--mod-pack";

/// The script that records a pack, in the folder `tools` beside the program.
const HELPER: &str = "tools/add-pack.ps1";

static PENDING: Mutex<Option<Restart>> = Mutex::new(None);

/// What to open after a restart.
pub enum Target {
    Server(String),
    /// A save folder's name.
    World(String),
}

struct Restart {
    target: Target,
    pack: Pack,
}

enum Pack {
    /// The same one, with the server's numbering.
    Kept,
    Changed(Option<PathBuf>),
    /// One of PrismLauncher's, recorded into the folder first.
    Recorded {
        instance: String,
        dir: PathBuf,
    },
}

/// The address behind `transport`, if it has one.
pub fn address(transport: &Transport) -> Option<String> {
    match transport {
        Transport::Remote { server, .. } => Some(server.clone()),
        Transport::Memory { .. } => None,
    }
}

/// Asks for a restart if that is what `error`, from joining `server`, needs.
pub fn note(error: &ConnectionError, server: Option<String>) {
    let renumbered = matches!(
        error,
        ConnectionError::Forge(pomme_forge::Error::Renumbered)
    );
    let again = server.is_some() && std::env::var(RESTARTED_FOR).ok() == server;
    if let Some(server) = server
        && renumbered
        && !again
        && !cfg!(mobile)
    {
        *pending() = Some(Restart {
            target: Target::Server(server),
            pack: Pack::Kept,
        });
    }
}

/// Asks for a restart that opens `target` with the pack in folder `pack`, or
/// with none.
pub fn with_pack(target: Target, pack: Option<PathBuf>) {
    *pending() = Some(Restart {
        target,
        pack: Pack::Changed(pack),
    });
}

/// Where [`recording`] can put its packs, if it can run here.
pub fn recordings() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok()?.parent()?.to_owned();
    (cfg!(windows) && beside.join(HELPER).is_file()).then(|| beside.join("modpacks"))
}

/// Asks for a restart that first records PrismLauncher's pack `instance` into
/// `dir`, with the window closed, and then opens `target` with it.
pub fn recording(target: Target, instance: String, dir: PathBuf) {
    *pending() = Some(Restart {
        target,
        pack: Pack::Recorded { instance, dir },
    });
}

/// Runs the helper in a window of its own until it is done. It keeps that
/// window open for a failure's message.
fn record(instance: &str, dir: &Path) -> std::io::Result<bool> {
    let missing = || std::io::Error::from(std::io::ErrorKind::NotFound);
    let exe = std::env::current_exe()?;
    let mut command = std::process::Command::new("powershell");
    command
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(exe.parent().ok_or_else(missing)?.join(HELPER))
        .args(["-Yes", "-FromQuince", "-Instance", instance, "-Name"])
        .arg(dir.file_name().ok_or_else(missing)?)
        .arg("-Out")
        .arg(dir.parent().ok_or_else(missing)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        command.creation_flags(CREATE_NEW_CONSOLE);
    }
    Ok(command.status()?.success() && dir.join("pack.json").is_file())
}

fn pending() -> std::sync::MutexGuard<'static, Option<Restart>> {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether the window should close for a restart.
pub fn wanted() -> bool {
    pending().is_some()
}

/// Starts the client again if that was asked for, this one having ended.
/// With `wait`, returns the new one's exit code once it ends.
pub fn restart(wait: bool) -> Option<i32> {
    let mut restart = pending().take()?;
    if let Pack::Recorded { instance, dir } = &restart.pack {
        tracing::info!(
            "Recording PrismLauncher's {instance:?} into {}",
            dir.display()
        );
        let done = record(instance, dir)
            .inspect_err(|error| tracing::error!("Couldn't record a pack: {error}"))
            .unwrap_or(false);
        if done {
            restart.pack = Pack::Changed(Some(dir.clone()));
        }
    }
    let child = std::env::current_exe().and_then(|exe| {
        let mut command = std::process::Command::new(exe);
        command.args(arguments(std::env::args_os().skip(1), &restart));
        match (&restart.target, &restart.pack) {
            (Target::Server(server), Pack::Kept) => {
                tracing::info!("Starting again with {server}'s numbering");
                command.env(RESTARTED_FOR, server);
            }
            // The new pack may still need the server's numbering.
            (_, Pack::Changed(pack)) => {
                tracing::info!("Starting again with the mod pack {pack:?}");
                command.env_remove(RESTARTED_FOR);
            }
            (_, Pack::Recorded { .. }) => {
                tracing::warn!("The pack wasn't recorded; starting again without joining");
                command.env_remove(RESTARTED_FOR);
            }
            (Target::World(_), Pack::Kept) => {}
        }
        command.spawn()
    });
    match child {
        Ok(mut child) if wait => Some(child.wait().ok()?.code().unwrap_or(1)),
        Ok(_) => None,
        Err(error) => {
            tracing::error!("Couldn't start again: {error}");
            Some(1)
        }
    }
}

/// `args` with what `restart` opens, and its pack.
fn arguments(args: impl Iterator<Item = OsString>, restart: &Restart) -> Vec<OsString> {
    let mut replaced = vec![JOIN, OPEN];
    if let Pack::Changed(_) = restart.pack {
        replaced.push(PACK);
    }
    let mut kept = Vec::new();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if replaced.contains(&&*text) {
            args.next();
        } else if !replaced
            .iter()
            .any(|flag| text.starts_with(&format!("{flag}=")))
        {
            kept.push(arg);
        }
    }
    if let Pack::Changed(Some(dir)) = &restart.pack {
        kept.extend([PACK.into(), dir.into()]);
    }
    // Still so after a failure: back to the menu, as it was.
    if let Pack::Recorded { .. } = restart.pack {
        return kept;
    }
    let (flag, value) = match &restart.target {
        Target::Server(server) => (JOIN, server),
        Target::World(folder) => (OPEN, folder),
    };
    kept.extend([flag.into(), value.into()]);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &str) -> Vec<OsString> {
        words.split(' ').map(OsString::from).collect()
    }

    #[test]
    fn a_restart_joins_the_server_and_keeps_the_rest() {
        for before in [
            "--username A --quick-access-multiplayer old:1 --mod-pack P --no-update",
            "--username A --quick-access-singleplayer=World --mod-pack P --no-update",
            "--username A --mod-pack P --no-update",
        ] {
            let restart = Restart {
                target: Target::Server("new:2".into()),
                pack: Pack::Kept,
            };
            assert_eq!(
                arguments(args(before).into_iter(), &restart),
                args("--username A --mod-pack P --no-update --quick-access-multiplayer new:2")
            );
        }
    }

    #[test]
    fn a_failed_recording_joins_nothing() {
        let restart = Restart {
            target: Target::Server("s:1".into()),
            pack: Pack::Recorded {
                instance: "I".into(),
                dir: "D".into(),
            },
        };
        let before = "--mod-pack P --quick-access-multiplayer old:1 --no-update";
        assert_eq!(
            arguments(args(before).into_iter(), &restart),
            args("--mod-pack P --no-update")
        );
    }

    #[test]
    fn a_restart_changes_the_pack() {
        for before in [
            "--mod-pack old --no-update",
            "--mod-pack=old --no-update",
            "--no-update",
        ] {
            let after = |target, pack: Option<&str>| {
                let restart = Restart {
                    target,
                    pack: Pack::Changed(pack.map(PathBuf::from)),
                };
                arguments(args(before).into_iter(), &restart)
            };
            assert_eq!(
                after(Target::Server("s:1".into()), Some("new")),
                args("--no-update --mod-pack new --quick-access-multiplayer s:1")
            );
            assert_eq!(
                after(Target::World("World".into()), None),
                args("--no-update --quick-access-singleplayer World")
            );
        }
    }
}
