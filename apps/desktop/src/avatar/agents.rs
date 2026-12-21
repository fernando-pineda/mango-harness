use rune::Icon;

macro_rules! agent {
    ($id:literal, $body:literal) => {
        Agent {
            id: $id,
            art: Icon {
                name: concat!("agent-", $id),
                view: 44.0,
                body: $body,
            },
        }
    };
}

pub struct Agent {
    pub id: &'static str,
    pub art: Icon,
}

pub static AGENTS: [Agent; 13] = [
    agent!(
        "tito",
        r##"<g transform="translate(1.7 1.7)"><path d="M22 3.6C27.7 3.6 31.8 8.2 32.4 14.6 33.1 22.5 31.4 33.2 26.9 37.5 24.5 39.7 19.5 39.7 17.1 37.5 12.6 33.2 10.9 22.5 11.6 14.6 12.2 8.2 16.3 3.6 22 3.6Z" fill="#5da678"/></g><path d="M22 3.6C27.7 3.6 31.8 8.2 32.4 14.6 33.1 22.5 31.4 33.2 26.9 37.5 24.5 39.7 19.5 39.7 17.1 37.5 12.6 33.2 10.9 22.5 11.6 14.6 12.2 8.2 16.3 3.6 22 3.6Z" fill="#8ecda3"/><path d="M18.2 8.2C16 10.8 14.9 15.2 15 20.4 15.1 23.3 15.6 25.8 16.4 28 13.7 22.1 13.8 13.9 18.2 8.2Z" fill="#fff" opacity=".22"/><path d="M16.3 22.4Q18.2 19.6 20.1 22.4M24.5 22.4Q26.4 19.6 28.3 22.4" fill="none" stroke="#171717" stroke-width="2.1" stroke-linecap="round"/><path d="M20.1 27.2Q22.3 29.5 24.5 27.2" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "brisa",
        r##"<g transform="translate(1.7 1.7)"><path d="M13.2 35C8.2 35 4.9 31.7 4.9 27.5 4.9 23.6 7.7 20.5 11.4 19.8 12.3 13.3 17 8.4 23.2 8.4 28.8 8.4 33.1 12.1 34.4 17.3 38.5 17.9 41.1 21 40.9 25.2 40.7 30.6 36.4 35 31.1 35Z" fill="#d67d6e"/></g><path d="M13.2 35C8.2 35 4.9 31.7 4.9 27.5 4.9 23.6 7.7 20.5 11.4 19.8 12.3 13.3 17 8.4 23.2 8.4 28.8 8.4 33.1 12.1 34.4 17.3 38.5 17.9 41.1 21 40.9 25.2 40.7 30.6 36.4 35 31.1 35Z" fill="#f2a18f"/><path d="M13.8 14.2C16.2 11.1 19.4 9.6 23 9.7 19.1 10.6 16.2 13 14.8 16.5 14 15.8 13.6 15 13.8 14.2Z" fill="#fff" opacity=".22"/><circle cx="16.8" cy="25.2" r="2.25" fill="#171717"/><circle cx="27.2" cy="25.2" r="2.25" fill="#171717"/><circle cx="16.1" cy="24.5" r=".65" fill="#fff" opacity=".85"/><circle cx="26.5" cy="24.5" r=".65" fill="#fff" opacity=".85"/><path d="M18.4 29.4Q22 32.4 25.6 29.4" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "nori",
        r##"<g transform="translate(1.7 1.7)"><path d="M22 5.2C26.3 8 31.2 9.5 36.3 10.1 36.7 14.5 36.6 19.5 35.5 24.7 34.2 31.1 29.4 36 22 39 14.6 36 9.8 31.1 8.5 24.7 7.4 19.5 7.3 14.5 7.7 10.1 12.8 9.5 17.7 8 22 5.2Z" fill="#4d9f97"/></g><path d="M22 5.2C26.3 8 31.2 9.5 36.3 10.1 36.7 14.5 36.6 19.5 35.5 24.7 34.2 31.1 29.4 36 22 39 14.6 36 9.8 31.1 8.5 24.7 7.4 19.5 7.3 14.5 7.7 10.1 12.8 9.5 17.7 8 22 5.2Z" fill="#78c4bc"/><path d="M22 5.2C17.7 8 12.8 9.5 7.7 10.1 7.3 14.5 7.4 19.5 8.5 24.7 9.8 31.1 14.6 36 22 39 17 34.8 13.4 28.8 12.5 21.8 11.8 16.5 12.5 12.1 15.2 9.4 17.6 8.2 20 6.7 22 5.2Z" fill="#fff" opacity=".14"/><rect x="15.4" y="20.8" width="3.7" height="6.2" rx="1.85" fill="#171717"/><rect x="24.9" y="20.8" width="3.7" height="6.2" rx="1.85" fill="#171717"/><rect x="16.1" y="22" width="1" height="1.9" rx=".5" fill="#fff" opacity=".65"/><rect x="25.6" y="22" width="1" height="1.9" rx=".5" fill="#fff" opacity=".65"/><path d="M14.8 18.5 19.3 16.9M24.7 16.9 29.2 18.5" fill="none" stroke="#171717" stroke-width="1.8" stroke-linecap="round"/><path d="M19.6 30.6Q22 29.2 24.4 30.6" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "milo",
        r##"<g transform="translate(1.8 1.8)" fill="#58a0c8" stroke="#58a0c8" stroke-width="3.4" stroke-linejoin="round"><path d="M22 5.6 26.9 15.2 37.5 16.8 29.8 24.4 31.7 35 22 30 12.3 35 14.2 24.4 6.5 16.8 17.1 15.2Z"/></g><path d="M22 5.6 26.9 15.2 37.5 16.8 29.8 24.4 31.7 35 22 30 12.3 35 14.2 24.4 6.5 16.8 17.1 15.2Z" fill="#86c6e8" stroke="#86c6e8" stroke-width="3.4" stroke-linejoin="round"/><path d="M22 6.2 19.4 14.8 21.2 16.8 23.3 14.8Z" fill="#fff" opacity=".22"/><rect x="16.8" y="20.6" width="3.4" height="5.6" rx="1.7" fill="#171717"/><rect x="23.8" y="20.6" width="3.4" height="5.6" rx="1.7" fill="#171717"/><rect x="17.5" y="21.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="24.5" y="21.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M15.7 18.4 20.3 19.5M28.3 18.4 23.7 19.5" fill="none" stroke="#171717" stroke-width="1.8" stroke-linecap="round"/><path d="M20.5 29.1H23.5" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "sora",
        r##"<g transform="translate(1.7 1.7)" fill="#8b76c0"><circle cx="22" cy="12.2" r="7.6"/><circle cx="29.6" cy="16.6" r="7.6"/><circle cx="29.6" cy="27" r="7.6"/><circle cx="22" cy="31.4" r="7.6"/><circle cx="14.4" cy="27" r="7.6"/><circle cx="14.4" cy="16.6" r="7.6"/><circle cx="22" cy="21.8" r="10.2"/></g><g fill="#b4a0e2"><circle cx="22" cy="12.2" r="7.6"/><circle cx="29.6" cy="16.6" r="7.6"/><circle cx="29.6" cy="27" r="7.6"/><circle cx="22" cy="31.4" r="7.6"/><circle cx="14.4" cy="27" r="7.6"/><circle cx="14.4" cy="16.6" r="7.6"/><circle cx="22" cy="21.8" r="10.2"/></g><ellipse cx="16.6" cy="13.3" rx="3.1" ry="1.8" transform="rotate(-32 16.6 13.3)" fill="#fff" opacity=".2"/><rect x="15.9" y="20.5" width="3.3" height="5.4" rx="1.65" fill="#171717"/><rect x="24.1" y="19.4" width="3.3" height="5.4" rx="1.65" fill="#171717"/><rect x="16.6" y="21.5" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="24.8" y="20.4" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M15.2 18.5 19.2 18.2M24 17.2 28.2 17.8" fill="none" stroke="#171717" stroke-width="1.8" stroke-linecap="round"/><circle cx="22.2" cy="29.2" r="1.35" fill="#171717"/>"##
    ),
    agent!(
        "paco",
        r##"<g transform="translate(1.7 1.7)"><rect x="6.2" y="6.2" width="31.4" height="31.4" rx="11.5" fill="#d38862"/></g><rect x="6.2" y="6.2" width="31.4" height="31.4" rx="11.5" fill="#f1ae87"/><path d="M12 13.8C13.3 11.5 15.3 10.2 17.8 10 15.3 11.5 13.8 13.9 13.4 17.2 12.4 16.3 11.9 15.1 12 13.8Z" fill="#fff" opacity=".2"/><rect x="14.5" y="19.2" width="4" height="5.7" rx="2" fill="#171717"/><rect x="15.3" y="20.3" width="1.1" height="1.9" rx=".55" fill="#fff" opacity=".65"/><path d="M24.4 22.4Q27 19.8 29.6 22.4" fill="none" stroke="#171717" stroke-width="2.1" stroke-linecap="round"/><path d="M18.7 27.4Q23 31.2 27.3 27.4" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "kira",
        r##"<g transform="translate(1.7 1.7)"><path d="M22 37.2C15.2 32.2 7.2 26.2 7.2 17.8 7.2 12.2 11.2 8.6 16.1 8.6 19 8.6 21.2 10 22 12.1 22.8 10 25 8.6 27.9 8.6 32.8 8.6 36.8 12.2 36.8 17.8 36.8 26.2 28.8 32.2 22 37.2Z" fill="#d57c99"/></g><path d="M22 37.2C15.2 32.2 7.2 26.2 7.2 17.8 7.2 12.2 11.2 8.6 16.1 8.6 19 8.6 21.2 10 22 12.1 22.8 10 25 8.6 27.9 8.6 32.8 8.6 36.8 12.2 36.8 17.8 36.8 26.2 28.8 32.2 22 37.2Z" fill="#f1a0bb"/><path d="M12 12.4C13.2 10.5 15 9.5 17.3 9.4 14.8 10.8 13.4 13 12.8 16 11.4 15.1 11.2 13.7 12 12.4Z" fill="#fff" opacity=".22"/><rect x="14.8" y="19.6" width="3.9" height="5.8" rx="1.95" fill="#171717"/><rect x="25.2" y="19.6" width="3.9" height="5.8" rx="1.95" fill="#171717"/><rect x="15.6" y="20.8" width="1.1" height="1.9" rx=".55" fill="#fff" opacity=".65"/><rect x="26" y="20.8" width="1.1" height="1.9" rx=".55" fill="#fff" opacity=".65"/><path d="M18.7 27.7Q22 31 25.3 27.7" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "beto",
        r##"<g transform="translate(1.7 1.7)"><path d="M22 7.2C30.2 7.2 35.6 13.8 35.8 23.2L36.2 30.2C36.4 33.2 34 35.4 31 35.4L13 35.4C10 35.4 7.6 33.2 7.8 30.2L8.2 23.2C8.4 13.8 13.8 7.2 22 7.2Z" fill="#cfb163"/></g><path d="M22 7.2C30.2 7.2 35.6 13.8 35.8 23.2L36.2 30.2C36.4 33.2 34 35.4 31 35.4L13 35.4C10 35.4 7.6 33.2 7.8 30.2L8.2 23.2C8.4 13.8 13.8 7.2 22 7.2Z" fill="#eed38a"/><path d="M13.8 25.8C13.8 17.2 16.5 11.4 21 8.6 17 12.4 15.6 18.6 15.8 25.8Z" fill="#fff" opacity=".2"/><rect x="15.9" y="20.4" width="3.5" height="5.7" rx="1.75" fill="#171717"/><rect x="24.6" y="20.4" width="3.5" height="5.7" rx="1.75" fill="#171717"/><rect x="16.7" y="21.5" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="25.4" y="21.5" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M20.1 29.6H23.9" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "luma",
        r##"<g transform="translate(1.7 1.7)"><rect x="9.3" y="9.3" width="25.4" height="25.4" rx="6.2" transform="rotate(45 22 22)" fill="#4dafb5"/></g><rect x="9.3" y="9.3" width="25.4" height="25.4" rx="6.2" transform="rotate(45 22 22)" fill="#7cd5d7"/><path d="M22 6.6 10.3 18.3 13.2 18.3 22 9.5Z" fill="#fff" opacity=".22"/><rect x="16.1" y="20.1" width="3.4" height="5.5" rx="1.7" fill="#171717"/><rect x="24.4" y="20.1" width="3.4" height="5.5" rx="1.7" fill="#171717"/><rect x="16.8" y="21.2" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="25.1" y="21.2" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M19 28.1Q22 31 25 28.1" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "nico",
        r##"<g transform="translate(1.7 1.7)"><path d="M22 5.2C25.8 9.4 29.8 12.6 31.8 18.6 34.6 26.8 29.8 35.8 22 38 14.2 35.8 9.4 26.8 12.2 18.6 14.2 12.6 18.2 9.4 22 5.2Z" fill="#96b65b"/></g><path d="M22 5.2C25.8 9.4 29.8 12.6 31.8 18.6 34.6 26.8 29.8 35.8 22 38 14.2 35.8 9.4 26.8 12.2 18.6 14.2 12.6 18.2 9.4 22 5.2Z" fill="#c4dd85"/><path d="M20.6 9C16.4 13 14.4 18 14.6 23.6 14.7 27.6 15.8 31 17.8 33.6 12.4 29.2 11.2 21 14.1 15.2 15.8 12 18 9.8 20.6 9Z" fill="#fff" opacity=".2"/><path d="M22 7.2C21.2 15 21 25 22 36.4" fill="none" stroke="#96b65b" stroke-width="1.2" stroke-linecap="round" opacity=".5"/><rect x="16.2" y="20.3" width="3.4" height="5.6" rx="1.7" fill="#171717"/><rect x="24.4" y="20.3" width="3.4" height="5.6" rx="1.7" fill="#171717"/><rect x="16.9" y="21.4" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="25.1" y="21.4" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M15.3 18.3 20 19.3M28.7 18.3 24 19.3" fill="none" stroke="#171717" stroke-width="1.8" stroke-linecap="round"/><path d="M20.5 29.4H23.5" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "duna",
        r##"<g transform="translate(1.6 1.6)"><path d="M22 5.2C31 5.2 37 11.4 36.2 20.2 35.5 28.8 29.4 36.4 22 36.4 14.6 36.4 8.5 28.8 7.8 20.2 7 11.4 13 5.2 22 5.2Z" fill="#cfa459"/></g><path d="M22 5.2C31 5.2 37 11.4 36.2 20.2 35.5 28.8 29.4 36.4 22 36.4 14.6 36.4 8.5 28.8 7.8 20.2 7 11.4 13 5.2 22 5.2Z" fill="#f0c97a"/><path d="M14.2 13.2C16.6 9.9 19.8 8.2 23.4 8.2 19.4 9.3 16.5 12 15 15.8 14.2 15.1 13.9 14.2 14.2 13.2Z" fill="#fff" opacity=".22"/><rect x="15.6" y="19.6" width="3.6" height="5.4" rx="1.8" fill="#171717"/><rect x="24.8" y="19.6" width="3.6" height="5.4" rx="1.8" fill="#171717"/><rect x="16.4" y="20.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="25.6" y="20.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M18.6 27.4Q22 30.4 25.4 27.4" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "rolo",
        r##"<g transform="translate(1.6 1.6)"><path d="M22 5.2 36.4 15.8C37.4 16.6 37.8 17.8 37.4 19L34.2 32.4C33.8 34.2 32.2 35.4 30.3 35.4L13.7 35.4C11.8 35.4 10.2 34.2 9.8 32.4L6.6 19C6.2 17.8 6.6 16.6 7.6 15.8L22 5.2Z" fill="#6dab7d"/></g><path d="M22 5.2 36.4 15.8C37.4 16.6 37.8 17.8 37.4 19L34.2 32.4C33.8 34.2 32.2 35.4 30.3 35.4L13.7 35.4C11.8 35.4 10.2 34.2 9.8 32.4L6.6 19C6.2 17.8 6.6 16.6 7.6 15.8L22 5.2Z" fill="#9ccfa9"/><path d="M13.8 15.8C17 12 20.6 9.8 25.2 9.4 21.2 11.4 18.2 14.4 16.4 18.6 15.2 17.9 14.4 17 13.8 15.8Z" fill="#fff" opacity=".22"/><circle cx="16.8" cy="23.2" r="2.15" fill="#171717"/><circle cx="27.2" cy="23.2" r="2.15" fill="#171717"/><circle cx="16.1" cy="22.5" r=".65" fill="#fff" opacity=".8"/><circle cx="26.5" cy="22.5" r=".65" fill="#fff" opacity=".8"/><path d="M19 28.4Q22 30.8 25 28.4" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
    agent!(
        "vera",
        r##"<g transform="translate(1.6 1.6)"><path d="M22 5.6C29.2 9.8 35.2 15.4 34.4 24.2 33.6 31.4 27.8 36.8 22 38 16.2 36.8 10.4 31.4 9.6 24.2 8.8 15.4 14.8 9.8 22 5.6Z" fill="#9f7cc3"/></g><path d="M22 5.6C29.2 9.8 35.2 15.4 34.4 24.2 33.6 31.4 27.8 36.8 22 38 16.2 36.8 10.4 31.4 9.6 24.2 8.8 15.4 14.8 9.8 22 5.6Z" fill="#c9a6e6"/><path d="M20.8 8.4C16.6 11.2 14.1 15.4 14 21 14 25.2 15.4 29 18 32 12.8 28.8 11.4 21.8 14 16 15.5 12.7 17.8 10.1 20.8 8.4Z" fill="#fff" opacity=".2"/><rect x="15.8" y="20.6" width="3.5" height="5.5" rx="1.75" fill="#171717"/><rect x="24.9" y="20.6" width="3.5" height="5.5" rx="1.75" fill="#171717"/><rect x="16.6" y="21.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><rect x="25.7" y="21.7" width="1" height="1.8" rx=".5" fill="#fff" opacity=".65"/><path d="M15 18.6 19.2 19.4M29 18.6 24.8 19.4" fill="none" stroke="#171717" stroke-width="1.8" stroke-linecap="round"/><path d="M20.2 29.2H23.8" fill="none" stroke="#171717" stroke-width="1.9" stroke-linecap="round"/>"##
    ),
];
