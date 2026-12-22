use std::collections::HashMap;

use mh_h264::{Input, keysym};
use rune::{Mods, PhysicalInput, PhysicalKeyCode, dom_code};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    control: bool,
    alt: bool,
    shift: bool,
}

impl Held {
    fn of(mods: Mods, consumed: Mods) -> Self {
        Self {
            control: (mods.cmd || mods.ctrl) && !consumed.ctrl,
            alt: mods.alt && !consumed.alt,
            shift: mods.shift,
        }
    }

    fn keys(self) -> [(u32, bool); 3] {
        [
            (keysym::CONTROL, self.control),
            (keysym::ALT, self.alt),
            (keysym::SHIFT, self.shift),
        ]
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Keyboard {
    held: Held,
    down: HashMap<PhysicalKeyCode, u32>,
}

impl Keyboard {
    pub fn translate(&mut self, event: &PhysicalInput) -> Vec<Input> {
        match event {
            PhysicalInput::Modifiers(mods) => self.hold(Held::of(*mods, Mods::NONE)),
            PhysicalInput::Key {
                key,
                pressed: false,
                ..
            } => self
                .down
                .remove(key)
                .map(|keysym| stroke(keysym, false))
                .into_iter()
                .collect(),
            PhysicalInput::Key {
                key,
                mods,
                text,
                consumed_mods,
                ..
            } => {
                let symbols = symbols(*key, *mods, text.as_deref());
                if symbols.is_empty() {
                    return Vec::new();
                }
                let mut inputs = self.hold(Held::of(*mods, *consumed_mods));
                if let [keysym] = symbols[..]
                    && !mods.logo
                {
                    self.down.insert(*key, keysym);
                    inputs.push(stroke(keysym, true));
                } else {
                    inputs.extend(symbols.into_iter().flat_map(tap));
                }
                inputs
            }
            PhysicalInput::FocusLost => Vec::new(),
        }
    }

    pub fn paste(&self) -> Vec<Input> {
        let mut inputs = vec![stroke(keysym::CONTROL, true)];
        inputs.extend(tap(keysym::from_char('v')));
        inputs.push(stroke(keysym::CONTROL, self.held.control));
        inputs
    }

    fn hold(&mut self, held: Held) -> Vec<Input> {
        let before = std::mem::replace(&mut self.held, held);
        held.keys()
            .into_iter()
            .zip(before.keys())
            .filter(|(now, before)| now != before)
            .map(|((keysym, down), _)| stroke(keysym, down))
            .collect()
    }
}

pub fn is_paste(event: &PhysicalInput) -> bool {
    matches!(
        event,
        PhysicalInput::Key {
            key: PhysicalKeyCode::KeyV,
            mods: Mods {
                cmd: true,
                alt: false,
                ..
            },
            pressed: true,
            ..
        }
    )
}

fn stroke(keysym: u32, down: bool) -> Input {
    Input::Key { keysym, down }
}

fn tap(keysym: u32) -> [Input; 2] {
    [stroke(keysym, true), stroke(keysym, false)]
}

fn symbols(key: PhysicalKeyCode, mods: Mods, text: Option<&str>) -> Vec<u32> {
    if let Some(keysym) = named(key) {
        return vec![keysym];
    }
    let typed: Vec<u32> = text
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .map(keysym::from_char)
        .collect();
    if typed.is_empty() && (mods.cmd || mods.ctrl || mods.alt) {
        latin(key, mods.shift)
            .map(keysym::from_char)
            .into_iter()
            .collect()
    } else {
        typed
    }
}

fn latin(key: PhysicalKeyCode, shift: bool) -> Option<char> {
    let code = dom_code(key)?.to_ascii_lowercase();
    let letter = code.strip_prefix("key").or(code.strip_prefix("digit"))?;
    let letter = letter.chars().next()?;
    Some(if shift {
        letter.to_ascii_uppercase()
    } else {
        letter
    })
}

fn named(key: PhysicalKeyCode) -> Option<u32> {
    use PhysicalKeyCode as K;
    Some(match key {
        K::Enter | K::NumpadEnter => keysym::ENTER,
        K::Tab => keysym::TAB,
        K::Escape => keysym::ESCAPE,
        K::Backspace => keysym::BACKSPACE,
        K::Delete => keysym::DELETE,
        K::Insert => keysym::INSERT,
        K::Home => keysym::HOME,
        K::End => keysym::END,
        K::PageUp => keysym::PAGE_UP,
        K::PageDown => keysym::PAGE_DOWN,
        K::ArrowLeft => keysym::LEFT,
        K::ArrowRight => keysym::RIGHT,
        K::ArrowUp => keysym::UP,
        K::ArrowDown => keysym::DOWN,
        _ => {
            let number = dom_code(key)?.strip_prefix('F')?.parse().ok()?;
            keysym::function(number)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: PhysicalKeyCode, mods: Mods, text: Option<&str>) -> PhysicalInput {
        PhysicalInput::Key {
            key,
            mods,
            pressed: true,
            repeat: false,
            text: text.map(Into::into),
            consumed_mods: Mods::NONE,
        }
    }

    fn lift(key: PhysicalKeyCode) -> PhysicalInput {
        PhysicalInput::Key {
            key,
            mods: Mods::NONE,
            pressed: false,
            repeat: false,
            text: None,
            consumed_mods: Mods::NONE,
        }
    }

    const CONTROL: Mods = Mods {
        cmd: true,
        ctrl: true,
        ..Mods::NONE
    };

    #[test]
    fn a_key_is_released_as_it_was_pressed() {
        let mut keyboard = Keyboard::default();
        let enye = keysym::from_char('ñ');
        let down = keyboard.translate(&press(PhysicalKeyCode::Semicolon, Mods::NONE, Some("ñ")));
        assert_eq!(down, [stroke(enye, true)]);
        let up = keyboard.translate(&lift(PhysicalKeyCode::Semicolon));
        assert_eq!(up, [stroke(enye, false)]);
        assert_eq!(keyboard.translate(&lift(PhysicalKeyCode::Semicolon)), []);
    }

    #[test]
    fn shortcuts_hold_control_and_use_the_letter() {
        let mut keyboard = Keyboard::default();
        for text in [None, Some("\u{1}")] {
            let held = keyboard.translate(&PhysicalInput::Modifiers(CONTROL));
            assert_eq!(held, [stroke(keysym::CONTROL, true)]);
            let down = keyboard.translate(&press(PhysicalKeyCode::KeyA, CONTROL, text));
            assert_eq!(down, [stroke(keysym::from_char('a'), true)]);
            let free = keyboard.translate(&PhysicalInput::Modifiers(Mods::NONE));
            assert_eq!(free, [stroke(keysym::CONTROL, false)]);
        }
    }

    #[test]
    fn a_modifier_spent_on_the_text_is_not_sent() {
        let mut keyboard = Keyboard::default();
        let mut event = press(PhysicalKeyCode::KeyA, Mods::ALT, Some("å"));
        if let PhysicalInput::Key { consumed_mods, .. } = &mut event {
            *consumed_mods = Mods::ALT;
        }
        let inputs = keyboard.translate(&event);
        assert_eq!(inputs, [stroke(keysym::from_char('å'), true)]);
    }

    #[test]
    fn a_dead_key_waits_for_its_letter() {
        let mut keyboard = Keyboard::default();
        let dead = keyboard.translate(&press(PhysicalKeyCode::Quote, Mods::NONE, None));
        assert_eq!(dead, []);
        let composed = keyboard.translate(&press(PhysicalKeyCode::KeyO, Mods::NONE, Some("ó")));
        assert_eq!(composed, [stroke(keysym::from_char('ó'), true)]);
    }

    #[test]
    fn a_key_pressed_with_command_does_not_wait_for_its_release() {
        let command = Mods {
            cmd: true,
            logo: true,
            ..Mods::NONE
        };
        let mut keyboard = Keyboard::default();
        let inputs = keyboard.translate(&press(PhysicalKeyCode::KeyC, command, Some("c")));
        let copy = tap(keysym::from_char('c'));
        assert_eq!(
            inputs,
            [&[stroke(keysym::CONTROL, true)], &copy[..]].concat()
        );
        assert_eq!(keyboard.translate(&lift(PhysicalKeyCode::KeyC)), []);
    }

    #[test]
    fn named_keys_ignore_their_control_text() {
        for (key, keysym) in [
            (PhysicalKeyCode::Enter, keysym::ENTER),
            (PhysicalKeyCode::ArrowDown, keysym::DOWN),
            (PhysicalKeyCode::F5, keysym::function(5)),
        ] {
            let inputs = Keyboard::default().translate(&press(key, Mods::NONE, Some("\r")));
            assert_eq!(inputs, [stroke(keysym, true)]);
        }
    }

    #[test]
    fn a_paste_leaves_control_as_the_owner_holds_it() {
        assert!(is_paste(&press(PhysicalKeyCode::KeyV, CONTROL, None)));
        assert!(!is_paste(&lift(PhysicalKeyCode::KeyV)));
        let mut keyboard = Keyboard::default();
        for (mods, held) in [(CONTROL, true), (Mods::NONE, false)] {
            keyboard.translate(&PhysicalInput::Modifiers(mods));
            let last = keyboard.paste().pop();
            assert_eq!(last, Some(stroke(keysym::CONTROL, held)));
        }
    }
}
