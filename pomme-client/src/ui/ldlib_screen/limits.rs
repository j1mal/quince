//! What may be written in a field: LDLib corrects it while one types, tells
//! the range to the mouse, and has the wheel change a number.

use serde_json::{Value, json};

use super::{Spans, WHITE, spans};

const NUMBER: &str = "ldlib.gui.text_field.number.";
/// The mod writes numbers from here on with commas, and can't read those back.
const COMMAS: i64 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Limits {
    /// What it says to the mouse.
    pub hint: Spans,
    /// The least and the most, for a whole number.
    range: Option<[i64; 2]>,
}

impl Limits {
    /// By the words of the hint, which name the numbers.
    pub fn new(hint: &Value) -> Option<Self> {
        let name = hint.get("translate")?.as_str()?;
        let with = hint.get("with").and_then(Value::as_array);
        let numbers = with.into_iter().flatten().take(2).map(|number| {
            let text = number.as_str().map(str::to_owned);
            text.unwrap_or_else(|| number.to_string())
                .parse::<i64>()
                .ok()
        });
        let numbers = numbers.collect::<Option<Vec<_>>>();
        let (least, most) = (i64::from(i32::MIN), i64::from(i32::MAX));
        let range = match (name.strip_prefix(NUMBER), numbers.as_deref()) {
            (Some("0"), Some(&[least, most])) => Some([least, most]),
            (Some("1"), Some(&[least])) => Some([least, most]),
            (Some("2"), Some(&[most])) => Some([least, most]),
            (Some("3"), _) => Some([least, most]),
            _ => None,
        };
        Some(Self {
            hint: spans(hint, WHITE),
            range: range.filter(|[least, most]| least <= most),
        })
    }

    /// What the field holds when `text` is written in it, which held `before`.
    pub fn held(&self, text: &str, before: &str) -> String {
        let Some([least, most]) = self.range else {
            return text.to_owned();
        };
        if text.is_empty() {
            return least.to_string();
        }
        match text.parse::<i32>().map(i64::from) {
            Ok(number) if number < least => least.to_string(),
            Ok(number) if number > most => most.to_string(),
            Ok(_) => text.to_owned(),
            Err(_) => before.to_owned(),
        }
    }

    /// The number `by` further on.
    pub fn turned(&self, text: &str, by: i64) -> Option<String> {
        self.range?;
        let number = text.parse::<i64>().ok()?;
        let next = number.checked_add(by)?;
        (next.abs() < COMMAS).then(|| self.held(&next.to_string(), text))
    }
}

/// What a field that is typed in says of the wheel.
pub(super) fn wheel_hint() -> Spans {
    let hint = json!({"translate": "ldlib.gui.text_field.number.wheel", "with": ["1"]});
    spans(&hint, WHITE)
}

/// How far a notch of the wheel changes an amount of fluid, by the keys held.
pub(super) fn amount_step(shift: bool, control: bool, alt: bool) -> i32 {
    let by = if shift { 10 } else { 1 } * if control { 100 } else { 1 };
    by * if alt { 1 } else { 1000 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits(name: &str, with: &[&str]) -> Limits {
        Limits::new(&json!({"translate": format!("{NUMBER}{name}"), "with": with})).unwrap()
    }

    #[test]
    fn a_number_is_kept_in_its_range() {
        let limits = limits("0", &["1", "8"]);
        let held = |text| limits.held(text, "5");
        assert_eq!(held("3"), "3");
        assert_eq!(held("100"), "8");
        assert_eq!(held("0"), "1");
        assert_eq!(held(""), "1");
        for wrong in ["x", "1.5", "99999999999999"] {
            assert_eq!(held(wrong), "5");
        }
    }

    #[test]
    fn a_range_can_be_open() {
        assert_eq!(limits("1", &["0"]).held("-4", "1"), "0");
        assert_eq!(limits("1", &["0"]).held("2000000000", "1"), "2000000000");
        assert_eq!(limits("2", &["9"]).held("-4", "1"), "-4");
        // Only numbers have a range, and a wrong one is none.
        let other = Limits::new(&json!({"translate": "ldlib.gui.text_field.compound_tag"}));
        assert_eq!(other.unwrap().held("{a:1}", ""), "{a:1}");
        assert_eq!(limits("0", &["9", "1"]).held("70", ""), "70");
        assert_eq!(limits("0", &["9"]).held("70", ""), "70");
    }

    #[test]
    fn keys_change_how_much_fluid_the_wheel_adds() {
        assert_eq!(amount_step(false, false, false), 1000);
        assert_eq!(amount_step(true, true, false), 1_000_000);
        assert_eq!(amount_step(false, false, true), 1);
        assert_eq!(amount_step(true, false, true), 10);
        assert_eq!(amount_step(true, true, true), 1000);
    }

    #[test]
    fn the_wheel_goes_one_on() {
        let limits = limits("0", &["1", "2000"]);
        assert_eq!(limits.turned("7", 1).as_deref(), Some("8"));
        assert_eq!(limits.turned("1", -1).as_deref(), Some("1"));
        assert_eq!(limits.turned("999", 1), None);
        assert_eq!(limits.turned("x", 1), None);
    }
}
