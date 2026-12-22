use axum::extract::ws::Message;
use mh_protocol::browser::Controller;

const WATCHING: [&str; 5] = ["a", "v", "au", "kf", "po"];
const DRIVING: [&str; 7] = ["m", "b", "s", "sp", "k", "r", "c"];
const CLIPBOARD_IMAGE: u8 = 0x11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Watch,
    Drive,
    Drop,
}

pub fn judge(controller: Controller, message: &Message) -> Verdict {
    let drives = match message {
        Message::Text(text) => {
            let verb = text.split(',').next().unwrap_or_default();
            if WATCHING.contains(&verb) {
                return Verdict::Watch;
            }
            DRIVING.contains(&verb)
        }
        Message::Binary(data) => data.first() == Some(&CLIPBOARD_IMAGE),
        Message::Ping(_) | Message::Pong(_) | Message::Close(_) => return Verdict::Watch,
    };
    if drives && controller == Controller::Owner {
        Verdict::Drive
    } else {
        Verdict::Drop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: [&str; 9] = [
        "m,10,20",
        "b,1,1",
        "b,1,0",
        "s,0,1",
        "sp,0.0,12.0",
        "k,65,1",
        "k,65,0",
        "r",
        "c,secret",
    ];

    fn text(text: &str) -> Message {
        Message::Text(text.into())
    }

    fn image() -> Message {
        Message::Binary(vec![CLIPBOARD_IMAGE, 1, 2].into())
    }

    #[test]
    fn input_is_dropped_while_the_agent_is_in_control() {
        for frame in INPUT {
            assert_eq!(
                judge(Controller::Agent, &text(frame)),
                Verdict::Drop,
                "{frame}"
            );
        }
        assert_eq!(judge(Controller::Agent, &image()), Verdict::Drop);
    }

    #[test]
    fn input_reaches_the_browser_while_the_owner_is_in_control() {
        for frame in INPUT {
            assert_eq!(
                judge(Controller::Owner, &text(frame)),
                Verdict::Drive,
                "{frame}"
            );
        }
        assert_eq!(judge(Controller::Owner, &image()), Verdict::Drive);
    }

    #[test]
    fn watching_never_needs_control() {
        for controller in [Controller::Agent, Controller::Owner] {
            for frame in ["a,7", "v,1", "au,0", "kf", "po,12"] {
                assert_eq!(judge(controller, &text(frame)), Verdict::Watch, "{frame}");
            }
        }
    }

    #[test]
    fn display_microphone_and_unknown_commands_are_always_dropped() {
        for controller in [Controller::Agent, Controller::Owner] {
            for frame in ["sz,640,480", "mi,1", "ds,1", "new,1", "", "m\n,1,2"] {
                assert_eq!(judge(controller, &text(frame)), Verdict::Drop, "{frame:?}");
            }
            for kind in [0x12, 0x13, 0x7f] {
                let message = Message::Binary(vec![kind, 0].into());
                assert_eq!(judge(controller, &message), Verdict::Drop, "{kind:#x}");
            }
        }
    }
}
