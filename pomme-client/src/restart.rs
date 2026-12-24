//! Starting again by itself when a modded server numbers the pack's content
//! its own way. The tables built from those numbers live as long as the
//! process, and the server's have been saved for the next one.

use std::ffi::OsString;
use std::sync::Mutex;

use crate::net::connection::{ConnectionError, Transport};

/// Set to the server a restart was for, so that one failing the same way
/// again ends with its message.
const RESTARTED_FOR: &str = "QUINCE_RESTARTED_FOR";
const JOIN: &str = "--quick-access-multiplayer";

/// The server to join after a restart.
static PENDING: Mutex<Option<String>> = Mutex::new(None);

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
    if renumbered && !again && !cfg!(mobile) {
        *pending() = server;
    }
}

fn pending() -> std::sync::MutexGuard<'static, Option<String>> {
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
    let server = pending().take()?;
    tracing::info!("Starting again with {server}'s numbering");
    let child = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .args(joining(std::env::args_os().skip(1), &server))
            .env(RESTARTED_FOR, &server)
            .spawn()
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

/// `args` with the server to join set to `server`.
fn joining(args: impl Iterator<Item = OsString>, server: &str) -> Vec<OsString> {
    let mut kept = Vec::new();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        let quick = [JOIN, "--quick-access-singleplayer"];
        if quick.contains(&&*text) {
            args.next();
        } else if !quick
            .iter()
            .any(|quick| text.starts_with(&format!("{quick}=")))
        {
            kept.push(arg);
        }
    }
    kept.extend([JOIN.into(), server.into()]);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_joins_the_server_and_keeps_the_rest() {
        let args =
            |words: &str| -> Vec<OsString> { words.split(' ').map(OsString::from).collect() };
        for before in [
            "--username A --quick-access-multiplayer old:1 --no-update",
            "--username A --quick-access-singleplayer=World --no-update",
            "--username A --no-update",
        ] {
            assert_eq!(
                joining(args(before).into_iter(), "new:2"),
                args("--username A --no-update --quick-access-multiplayer new:2")
            );
        }
    }
}
