pub const BACKSPACE: u32 = 0xff08;
pub const TAB: u32 = 0xff09;
pub const ENTER: u32 = 0xff0d;
pub const ESCAPE: u32 = 0xff1b;
pub const HOME: u32 = 0xff50;
pub const LEFT: u32 = 0xff51;
pub const UP: u32 = 0xff52;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_UP: u32 = 0xff55;
pub const PAGE_DOWN: u32 = 0xff56;
pub const END: u32 = 0xff57;
pub const INSERT: u32 = 0xff63;
pub const DELETE: u32 = 0xffff;
pub const SHIFT: u32 = 0xffe1;
pub const CONTROL: u32 = 0xffe3;
pub const ALT: u32 = 0xffe9;

const F1: u32 = 0xffbe;
const UNICODE: u32 = 0x0100_0000;

pub fn function(n: u8) -> u32 {
    F1 + u32::from(n) - 1
}

pub fn from_char(c: char) -> u32 {
    match u32::from(c) {
        code @ (0x20..=0x7e | 0xa0..=0xff) => code,
        code => UNICODE | code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin1_maps_to_itself_and_the_rest_to_unicode_keysyms() {
        assert_eq!(from_char('a'), 0x61);
        assert_eq!(from_char('ñ'), 0xf1);
        assert_eq!(from_char('€'), 0x0100_20ac);
    }

    #[test]
    fn function_keys_count_from_f1() {
        assert_eq!(function(1), 0xffbe);
        assert_eq!(function(12), 0xffc9);
    }
}
