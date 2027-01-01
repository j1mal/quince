//! A tag written out as text, as `CompoundTag.toString` does and some mods
//! send it.

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

const MAX_TEXT: usize = 1 << 14;
const MAX_DEPTH: usize = 32;

/// The compound `text` says, if it is one.
pub fn read(text: &str) -> Option<NbtCompound> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let mut reader = Reader { left: text };
    let tag = reader.value(0)?;
    match (tag, reader.next()) {
        (NbtTag::Compound(tag), None) => Some(tag),
        _ => None,
    }
}

struct Reader<'a> {
    left: &'a str,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        self.left = self.left.trim_start();
        self.left.chars().next()
    }

    fn take(&mut self, wanted: char) -> Option<()> {
        self.next()?;
        self.left = self.left.strip_prefix(wanted)?;
        Some(())
    }

    /// Goes past a comma, or past the end; whether it was the end.
    fn ends(&mut self, end: char) -> Option<bool> {
        match self.take(',') {
            Some(()) => Some(false),
            None => self.take(end).map(|()| true),
        }
    }

    /// A word, and whether it was in quotes.
    fn word(&mut self) -> Option<(String, bool)> {
        let quote = self.next()?;
        if quote != '"' && quote != '\'' {
            let plain = |c: char| c.is_ascii_alphanumeric() || "_-.+".contains(c);
            let end = self.left.find(|c| !plain(c)).unwrap_or(self.left.len());
            let (word, left) = self.left.split_at(end);
            self.left = left;
            return (!word.is_empty()).then(|| (word.to_owned(), false));
        }
        let mut word = String::new();
        let mut chars = self.left.char_indices().skip(1);
        while let Some((at, c)) = chars.next() {
            match c {
                '\\' => word.push(chars.next()?.1),
                c if c == quote => {
                    self.left = &self.left[at + c.len_utf8()..];
                    return Some((word, true));
                }
                c => word.push(c),
            }
        }
        None
    }

    /// The numbers of an array, from its letter on.
    fn array(&mut self, kind: char) -> Option<NbtTag> {
        self.left = self.left.get(kind.len_utf8() + 1..)?;
        let mut numbers = Vec::new();
        let mut done = self.take(']').is_some();
        while !done {
            let (word, _) = self.word()?;
            let word = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            numbers.push(word.parse::<i64>().ok()?);
            done = self.ends(']')?;
        }
        let numbers = numbers.into_iter();
        Some(match kind {
            'B' => NbtTag::ByteArray(numbers.map(|n| n as u8).collect()),
            'I' => NbtTag::IntArray(numbers.map(|n| n as i32).collect()),
            'L' => NbtTag::LongArray(numbers.collect()),
            _ => return None,
        })
    }

    fn value(&mut self, depth: usize) -> Option<NbtTag> {
        if depth > MAX_DEPTH {
            return None;
        }
        match self.next()? {
            '{' => {
                self.take('{')?;
                let mut tag = NbtCompound::new();
                let mut done = self.take('}').is_some();
                while !done {
                    let (key, _) = self.word()?;
                    self.take(':')?;
                    tag.insert(key, self.value(depth + 1)?);
                    done = self.ends('}')?;
                }
                Some(NbtTag::Compound(tag))
            }
            '[' => {
                self.take('[')?;
                if let Some(kind) = self.left.chars().next()
                    && self.left[kind.len_utf8()..].starts_with(';')
                {
                    return self.array(kind);
                }
                let mut tags = Vec::new();
                let mut done = self.take(']').is_some();
                while !done {
                    tags.push(self.value(depth + 1)?);
                    done = self.ends(']')?;
                }
                list(tags).map(NbtTag::List)
            }
            _ => {
                let (word, quoted) = self.word()?;
                Some(match quoted {
                    true => NbtTag::String(word.into()),
                    false => number(&word).unwrap_or_else(|| NbtTag::String(word.into())),
                })
            }
        }
    }
}

fn number(word: &str) -> Option<NbtTag> {
    let last = word.chars().next_back()?.to_ascii_lowercase();
    let body = &word[..word.len() - usize::from(last.is_ascii_alphabetic())];
    match last {
        'b' => body.parse().ok().map(NbtTag::Byte),
        's' => body.parse().ok().map(NbtTag::Short),
        'l' => body.parse().ok().map(NbtTag::Long),
        'f' => body.parse().ok().map(NbtTag::Float),
        'd' => body.parse().ok().map(NbtTag::Double),
        '0'..='9' => word.parse().ok().map(NbtTag::Int),
        _ => match word {
            "true" => Some(NbtTag::Byte(1)),
            "false" => Some(NbtTag::Byte(0)),
            _ => None,
        },
    }
}

/// A list has one kind of tag.
fn list(tags: Vec<NbtTag>) -> Option<NbtList> {
    macro_rules! all {
        ($kind:ident) => {{
            let tags = tags.into_iter().map(|tag| match tag {
                NbtTag::$kind(tag) => Some(tag),
                _ => None,
            });
            tags.collect::<Option<_>>().map(NbtList::$kind)
        }};
    }
    match tags.first() {
        None => Some(NbtList::Empty),
        Some(NbtTag::Compound(_)) => all!(Compound),
        Some(NbtTag::String(_)) => all!(String),
        Some(NbtTag::List(_)) => all!(List),
        Some(NbtTag::Int(_)) => all!(Int),
        Some(NbtTag::Float(_)) => all!(Float),
        Some(NbtTag::Double(_)) => all!(Double),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_enchanted_books_tag_is_read() {
        let tag = read(r#"{StoredEnchantments:[{lvl:1s,id:"minecraft:mending"}],Damage:0}"#);
        let tag = tag.unwrap();
        assert_eq!(tag.int("Damage"), Some(0));
        let Some(NbtList::Compound(list)) = tag.list("StoredEnchantments") else {
            panic!("{tag:?}");
        };
        assert_eq!(list[0].short("lvl"), Some(1));
        assert_eq!(
            list[0].string("id").map(ToString::to_string).as_deref(),
            Some("minecraft:mending")
        );
    }

    #[test]
    fn quotes_and_odd_words_are_kept() {
        let tag = read(r#"{ "a b" : 'it\'s "é"', c: [], d: hello, e: 1.5f }"#).unwrap();
        let text = |key: &str| tag.string(key).map(ToString::to_string);
        assert_eq!(text("a b").as_deref(), Some("it's \"é\""));
        assert_eq!(text("d").as_deref(), Some("hello"));
        assert_eq!(tag.float("e"), Some(1.5));
    }

    #[test]
    fn arrays_of_numbers_are_read() {
        let tag = read("{b:[B;1b,-1b],i:[I;-7,8],l:[L;5L],none:[I;]}").unwrap();
        assert_eq!(tag.byte_array("b"), Some(&[1, 255][..]));
        assert_eq!(
            tag.int_array("i").map(|all| all.to_vec()),
            Some(vec![-7, 8])
        );
        assert_eq!(tag.long_array("l").map(|all| all.to_vec()), Some(vec![5]));
        assert_eq!(tag.int_array("none").map(|all| all.len()), Some(0));
        assert!(read("{a:[X;1]}").is_none());
        assert!(read("{a:[B;1b").is_none());
    }

    #[test]
    fn what_is_no_compound_is_refused() {
        let deep = "[".repeat(1000);
        for text in [
            "",
            "{",
            "{a}",
            "{a:1",
            "{a:1}}",
            "3",
            "{a:[1,b]}",
            "{a:'x",
            &deep,
        ] {
            assert!(read(text).is_none(), "{text}");
        }
    }
}
