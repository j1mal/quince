use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, RwLock};

use pomme_registry::builtin::ItemKind;

use crate::player::inventory::item_resource_name;
use crate::resources::{ResourceId, ResourceManager};

const LANG_PATH: &str = "lang/en_us.json";

/// Values are interned, so strings handed out before a reload stay valid.
static LANG: RwLock<Option<HashMap<String, &'static str>>> = RwLock::new(None);

static GENERATION: AtomicU32 = AtomicU32::new(0);

/// Grows only by strings no earlier load had.
static INTERNED: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(Default::default);

/// Vanilla `ClientLanguage.loadFrom` for `en_us`: every namespace's stack,
/// lowest pack first. With no file at all (before a first-run download) the
/// previous table stays.
pub fn load(resources: &dyn ResourceManager) {
    let Some(map) = read(resources) else {
        return;
    };
    let mut interned = INTERNED.lock().unwrap_or_else(|e| e.into_inner());
    let table = map
        .into_iter()
        .map(|(key, value)| {
            let value = match interned.get(value.as_str()) {
                Some(existing) => *existing,
                None => {
                    let leaked: &'static str = Box::leak(value.into_boxed_str());
                    interned.insert(leaked);
                    leaked
                }
            };
            (key, value)
        })
        .collect();
    *LANG.write().unwrap_or_else(|e| e.into_inner()) = Some(table);
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Another number after each load, for whoever keeps translated text.
pub fn generation() -> u32 {
    GENERATION.load(Ordering::Relaxed)
}

fn read(resources: &dyn ResourceManager) -> Option<HashMap<String, String>> {
    let mut namespaces: Vec<String> = match resources.get_namespaces() {
        Ok(namespaces) => namespaces.into_iter().collect(),
        Err(error) => {
            tracing::warn!(%error, "Couldn't list namespaces for translations");
            return None;
        }
    };
    // Vanilla walks a HashSet; a fixed order keeps cross-namespace overrides
    // the same from run to run. Others may rename the game's own things.
    namespaces.sort_unstable_by(|a, b| {
        let own = |name: &str| name != "minecraft";
        (own(a), a).cmp(&(own(b), b))
    });
    let mut translations = HashMap::new();
    let mut found = false;
    for namespace in namespaces {
        let Ok(id) = ResourceId::from_parts(&namespace, LANG_PATH) else {
            continue;
        };
        let stack = match resources.get_resource_stack(&id) {
            Ok(stack) => stack,
            Err(error) => {
                tracing::warn!(%id, %error, "Couldn't look up translations");
                continue;
            }
        };
        found |= !stack.is_empty();
        // `ClientLanguage.appendFrom`: a file that fails skips only itself.
        for resource in stack {
            let parsed = resource
                .content()
                .open()
                .map_err(|e| e.to_string())
                .and_then(|reader| {
                    serde_json::from_reader::<_, HashMap<String, String>>(reader)
                        .map_err(|e| e.to_string())
                });
            match parsed {
                Ok(entries) => translations.extend(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key, plain_placeholders(value))),
                ),
                Err(error) => tracing::warn!(%id, %error, "Failed to load translations"),
            }
        }
    }
    found.then_some(translations)
}

/// Vanilla `Language.loadFromJson`'s `%(\d+\$)?[\d.]*[df]` to `%$1s`: a text
/// only fills in `%s`, so a mod's `%d` or `%.1f` becomes one.
fn plain_placeholders(text: String) -> String {
    if !text.contains('%') {
        return text;
    }
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find('%') {
        let (before, tail) = rest.split_at(at + 1);
        out.push_str(before);
        let index = digits(tail);
        let position = if index > 0 && tail[index..].starts_with('$') {
            index + 1
        } else {
            0
        };
        let kind = tail[position..].trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        rest = match kind.strip_prefix(['d', 'f']) {
            Some(after) => {
                out.push_str(&tail[..position]);
                out.push('s');
                after
            }
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

pub fn translate(key: &str) -> Option<&'static str> {
    LANG.read()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(key)
        .copied()
}

/// One of the texts whose key starts with `prefix`, at random, but not
/// `except`'s.
pub fn any_under(prefix: &str, except: &str) -> Option<&'static str> {
    let lang = LANG.read().unwrap_or_else(|e| e.into_inner());
    let texts = lang.as_ref()?.iter();
    let texts: Vec<_> = texts
        .filter(|(key, _)| key.starts_with(prefix) && *key != except)
        .map(|(_, text)| *text)
        .collect();
    fastrand::choice(texts)
}

pub fn item_display_name(kind: ItemKind) -> String {
    let bare = item_resource_name(kind);
    let (namespace, path) = bare.split_once(':').unwrap_or(("minecraft", &bare));
    let id = format!("{namespace}.{}", path.replace('/', "."));
    let block_key = format!("block.{id}");
    if let Some(name) = translate(&block_key) {
        return name.to_string();
    }
    let item_key = format!("item.{id}");
    if let Some(name) = translate(&item_key) {
        return name.to_string();
    }
    title_case_snake(path)
}

pub(crate) fn title_case_snake(s: &str) -> String {
    s.split('_')
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(first) => first.to_uppercase().chain(c).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{plain_placeholders, read};
    use crate::resources::test_dir::TempDir;
    use crate::test_util::test_resources;

    fn write(root: &std::path::Path, namespace: &str, body: &str) {
        let lang = root.join(format!("assets/{namespace}/lang"));
        std::fs::create_dir_all(&lang).unwrap();
        std::fs::write(lang.join("en_us.json"), body).unwrap();
    }

    #[test]
    fn nothing_to_read_without_a_file() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.0.join("assets/minecraft")).unwrap();
        assert_eq!(read(&test_resources(std::slice::from_ref(&dir.0))), None);
    }

    #[test]
    fn number_placeholders_become_plain_ones() {
        for (text, expected) in [
            ("X: %d / Y: %d / %s", "X: %s / Y: %s / %s"),
            ("%2$d of %1$.1f", "%2$s of %1$s"),
            ("%.2f%% done, %05d", "%s%% done, %s"),
            ("50% faster, 5%", "50% faster, 5%"),
            ("%1$s %é", "%1$s %é"),
        ] {
            assert_eq!(plain_placeholders(text.to_owned()), expected);
        }
        let dir = TempDir::new().unwrap();
        write(&dir.0, "yigd", r#"{"grave": "X: %d"}"#);
        let read = read(&test_resources(std::slice::from_ref(&dir.0))).unwrap();
        assert_eq!(read["grave"], "X: %s");
    }

    /// A mod that renames one of the game's blocks wins, whatever its name.
    #[test]
    fn a_mod_may_rename_what_the_game_named() {
        let dir = TempDir::new().unwrap();
        write(&dir.0, "minecraft", r#"{"a": "the game's"}"#);
        write(&dir.0, "friends", r#"{"a": "the mod's"}"#);
        let read = read(&test_resources(std::slice::from_ref(&dir.0))).unwrap();
        assert_eq!(read["a"], "the mod's");
    }

    /// A pack's partial file overrides only its own keys; the base keeps the
    /// rest, and a corrupt layer drops only itself.
    #[test]
    fn merges_every_layer_and_namespace() {
        let [base, pack, broken] = [(); 3].map(|()| TempDir::new().unwrap());
        write(&base.0, "minecraft", r#"{"a": "base a", "b": "base b"}"#);
        write(&base.0, "other", r#"{"c": "other c"}"#);
        write(&pack.0, "minecraft", r#"{"b": "pack b"}"#);
        write(&broken.0, "minecraft", "{");
        let roots = [&base, &pack, &broken].map(|dir| dir.0.clone());
        let map = read(&test_resources(&roots)).unwrap();
        assert_eq!(map["a"], "base a");
        assert_eq!(map["b"], "pack b");
        assert_eq!(map["c"], "other c");
    }
}
