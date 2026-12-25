//! The settings a server sends of its mods while a client logs in. They stay
//! until the next login.

use std::sync::{Mutex, PoisonError};

/// What is kept of all files together.
const MAX_SIZE: usize = 4 << 20;

static CURRENT: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The files sent during one login.
#[derive(Default)]
pub(crate) struct Configs {
    files: Vec<(String, String)>,
    size: usize,
}

impl Configs {
    pub fn add(&mut self, file: &str, data: &[u8]) {
        self.size = self.size.saturating_add(file.len() + data.len());
        match std::str::from_utf8(data) {
            Ok(text) if self.size <= MAX_SIZE => self.files.push((file.into(), text.into())),
            _ => tracing::warn!("Not keeping the server's config {file}"),
        }
    }

    /// Makes these the server's.
    pub fn publish(&self) {
        *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) = self.files.clone();
    }
}

/// What the current server's config `file` has for `key`, whatever section
/// it is in, as written there.
pub fn server_setting(file: &str, key: &str) -> Option<String> {
    let files = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, text) = files.iter().find(|(name, _)| name == file)?;
    setting(text, key).map(str::to_owned)
}

fn setting<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        (name.trim().trim_matches('"') == key).then(|| value.trim())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_found_in_any_section() {
        let text = "#limit = 3\n[costs]\n\t#Range: > -1\n\tlimit = -1\n\t\"odd name\" = \"a=b\"\n";
        assert_eq!(setting(text, "limit"), Some("-1"));
        assert_eq!(setting(text, "odd name"), Some("\"a=b\""));
        assert_eq!(setting(text, "costs"), None);
    }

    #[test]
    fn a_flood_of_files_is_not_kept() {
        let mut configs = Configs::default();
        configs.add("a", b"x = 1");
        configs.add("b", &vec![b' '; MAX_SIZE]);
        configs.add("c", &[0xFF]);
        assert_eq!(configs.files.len(), 1);
    }
}
