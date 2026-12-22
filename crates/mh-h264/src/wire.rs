use serde::Deserialize;

const VIDEO: u8 = 0x01;
const VIDEO_HEADER: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoPacket<'a> {
    pub key: bool,
    pub frame: u32,
    pub data: &'a [u8],
}

pub fn video(message: &[u8]) -> Option<VideoPacket<'_>> {
    if message.len() <= VIDEO_HEADER || message[0] != VIDEO {
        return None;
    }
    Some(VideoPacket {
        key: message[1] & 1 == 1,
        frame: u32::from_be_bytes([message[2], message[3], message[4], message[5]]),
        data: &message[VIDEO_HEADER..],
    })
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerText {
    Hello,
    Ping {
        s: u64,
    },
    Close,
    #[serde(other)]
    Other,
}

pub fn ack(frame: u32) -> String {
    format!("a,{frame}")
}

pub fn pong(sent: u64) -> String {
    format!("po,{sent}")
}

pub const PLAY: &str = "v,1";
pub const KEYFRAME: &str = "kf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

impl Button {
    fn x11(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Middle => 2,
            Self::Right => 3,
            Self::Back => 8,
            Self::Forward => 9,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Move { x: i32, y: i32 },
    Button { button: Button, down: bool },
    Scroll { dx: f32, dy: f32 },
    Key { keysym: u32, down: bool },
    Paste(String),
    ReleaseAll,
}

impl Input {
    pub fn encode(&self) -> String {
        match self {
            Self::Move { x, y } => format!("m,{x},{y}"),
            Self::Button { button, down } => format!("b,{},{}", button.x11(), u8::from(*down)),
            Self::Scroll { dx, dy } => format!("sp,{dx:.1},{dy:.1}"),
            Self::Key { keysym, down } => format!("k,{keysym},{}", u8::from(*down)),
            Self::Paste(text) => format!("c,{text}"),
            Self::ReleaseAll => "r".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(kind: u8, flags: u8, frame: u32, payload: &[u8]) -> Vec<u8> {
        let mut m = vec![kind, flags];
        m.extend(frame.to_be_bytes());
        m.extend(120u32.to_be_bytes());
        m.extend([3, 0, 1, 0, 0, 0]);
        m.extend(payload);
        m
    }

    #[test]
    fn reads_the_video_header() {
        let m = message(VIDEO, 1, 0x0102_0304, &[0, 0, 1, 0x67]);
        assert_eq!(
            video(&m),
            Some(VideoPacket {
                key: true,
                frame: 0x0102_0304,
                data: &[0, 0, 1, 0x67],
            })
        );
    }

    #[test]
    fn ignores_other_messages_and_empty_frames() {
        assert_eq!(video(&message(0x02, 0, 1, &[1])), None);
        assert_eq!(video(&message(VIDEO, 0, 1, &[])), None);
        assert_eq!(video(&[]), None);
    }

    #[test]
    fn reads_server_text() {
        let parse = |s: &str| serde_json::from_str::<ServerText>(s).unwrap();
        assert_eq!(
            parse(r#"{"t":"hello","w":1440,"h":848,"os":"linux","stripes":[[0,848]]}"#),
            ServerText::Hello
        );
        assert_eq!(parse(r#"{"t":"ping","s":17}"#), ServerText::Ping { s: 17 });
        assert_eq!(parse(r#"{"t":"clip","d":"x"}"#), ServerText::Other);
    }

    #[test]
    fn encodes_input_as_voxl_commands() {
        let cases = [
            (Input::Move { x: 4, y: 9 }, "m,4,9"),
            (
                Input::Button {
                    button: Button::Right,
                    down: true,
                },
                "b,3,1",
            ),
            (Input::Scroll { dx: 0.0, dy: 12.0 }, "sp,0.0,12.0"),
            (
                Input::Key {
                    keysym: 0xff0d,
                    down: false,
                },
                "k,65293,0",
            ),
            (Input::Paste("a,b".into()), "c,a,b"),
            (Input::ReleaseAll, "r"),
        ];
        for (input, expected) in cases {
            assert_eq!(input.encode(), expected);
        }
    }
}
