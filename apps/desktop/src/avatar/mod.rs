use mh_protocol::settings::Avatar;
use rune::{El, el};

pub fn chief(_avatar: &Avatar, size: f32) -> El {
    el().size(size, size)
}
