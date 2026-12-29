use mh_protocol::browser::{Controller, Session, State};

pub fn demo() -> State {
    State {
        sessions: vec![
            Session {
                agent: "nico".into(),
                url: "https://app.kinal.mx/onboarding".into(),
                title: "Kinal · Onboarding".into(),
                width: 1440,
                height: 844,
                controller: Controller::Agent,
                stream_path: "demo:onboarding".into(),
            },
            Session {
                agent: "bot-sol".into(),
                url: "https://app.kinal.mx/onboarding".into(),
                title: "Sonata · Campaigns".into(),
                width: 1440,
                height: 844,
                controller: Controller::Agent,
                stream_path: "demo:onboarding".into(),
            },
        ],
        ..State::default()
    }
}
