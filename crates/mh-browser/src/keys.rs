use serde_json::{Value, json};

use crate::error::{Error, Result};

const NAMED: [(&str, &str, u32); 14] = [
    ("Enter", "Enter", 13),
    ("Tab", "Tab", 9),
    ("Escape", "Escape", 27),
    ("Backspace", "Backspace", 8),
    ("Delete", "Delete", 46),
    ("Insert", "Insert", 45),
    ("Home", "Home", 36),
    ("End", "End", 35),
    ("PageUp", "PageUp", 33),
    ("PageDown", "PageDown", 34),
    ("ArrowLeft", "ArrowLeft", 37),
    ("ArrowUp", "ArrowUp", 38),
    ("ArrowRight", "ArrowRight", 39),
    ("ArrowDown", "ArrowDown", 40),
];

#[derive(Debug, PartialEq, Eq)]
pub struct Key {
    key: String,
    code: String,
    virtual_code: u32,
    modifiers: u8,
    text: Option<String>,
}

impl Key {
    pub fn parse(chord: &str) -> Result<Self> {
        let (held, name) = match chord.rsplit_once('+') {
            Some((held, "")) => (held.strip_suffix('+').unwrap_or_default(), "+"),
            Some((held, name)) => (held, name),
            None => ("", chord),
        };
        let mut modifiers = 0;
        for modifier in held.split('+').filter(|m| !m.is_empty()) {
            modifiers |= match modifier {
                "Alt" => 1,
                "Control" => 2,
                "Meta" => 4,
                "Shift" => 8,
                _ => return Err(unknown()),
            };
        }
        let printable = modifiers & !8 == 0;
        if let Some((key, code, virtual_code)) = NAMED.into_iter().find(|(key, ..)| *key == name) {
            return Ok(Self {
                key: key.into(),
                code: code.into(),
                virtual_code,
                modifiers,
                text: (key == "Enter" && printable).then(|| "\r".into()),
            });
        }
        if let Some(n) = function_key(name) {
            return Ok(Self {
                key: name.into(),
                code: name.into(),
                virtual_code: 111 + n,
                modifiers,
                text: None,
            });
        }
        let name = if name == "Space" { " " } else { name };
        let mut chars = name.chars();
        let (Some(char), None) = (chars.next(), chars.next()) else {
            return Err(unknown());
        };
        let upper = char.to_ascii_uppercase();
        let code = match upper {
            'A'..='Z' => format!("Key{upper}"),
            '0'..='9' => format!("Digit{upper}"),
            ' ' => "Space".into(),
            _ => String::new(),
        };
        Ok(Self {
            key: char.into(),
            virtual_code: if code.is_empty() { 0 } else { upper.into() },
            code,
            modifiers,
            text: printable.then(|| char.into()),
        })
    }

    pub fn event(&self, kind: &str, commands: &[&str]) -> Value {
        let mut event = json!({
            "type": if kind == "keyDown" && self.text.is_none() { "rawKeyDown" } else { kind },
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.virtual_code,
            "modifiers": self.modifiers,
        });
        if kind == "keyDown" {
            event["commands"] = json!(commands);
            if let Some(text) = &self.text {
                event["text"] = text.as_str().into();
            }
        }
        event
    }
}

fn function_key(name: &str) -> Option<u32> {
    let n = name.strip_prefix('F')?.parse().ok()?;
    (1..=12).contains(&n).then_some(n)
}

fn unknown() -> Error {
    Error::Page("unknown key; use names such as Enter, ArrowDown, F5 or Control+a".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_types_a_line_break() {
        let event = Key::parse("Enter").unwrap().event("keyDown", &[]);
        assert_eq!(event["type"], "keyDown");
        assert_eq!(event["text"], "\r");
        assert_eq!(event["windowsVirtualKeyCode"], 13);
    }

    #[test]
    fn chords_hold_their_modifiers_and_type_nothing() {
        let event = Key::parse("Control+Shift+k").unwrap().event("keyDown", &[]);
        assert_eq!(event["type"], "rawKeyDown");
        assert_eq!(event["modifiers"], 10);
        assert_eq!(event["code"], "KeyK");
        assert!(event.get("text").is_none());
    }

    #[test]
    fn single_characters_type_themselves() {
        for (chord, text, code) in [
            ("a", "a", "KeyA"),
            ("ñ", "ñ", ""),
            ("+", "+", ""),
            ("Space", " ", "Space"),
        ] {
            let event = Key::parse(chord).unwrap().event("keyDown", &[]);
            assert_eq!(event["text"], text);
            assert_eq!(event["code"], code);
        }
    }

    #[test]
    fn a_modified_plus_and_function_keys_parse() {
        assert_eq!(
            Key::parse("Control++").unwrap().event("keyDown", &[])["key"],
            "+"
        );
        assert_eq!(
            Key::parse("F5").unwrap().event("keyUp", &[])["windowsVirtualKeyCode"],
            116
        );
    }

    #[test]
    fn unknown_names_are_refused() {
        for chord in ["Entr", "Hyper+a", "F13", ""] {
            assert!(Key::parse(chord).is_err(), "{chord}");
        }
    }
}
