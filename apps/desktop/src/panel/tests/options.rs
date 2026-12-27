use super::*;

fn open_with_status(id: &str, status: Status) -> Harness {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let target = agent(&mut state.agents, id);
            target.status = status;
            target.archived = false;
            target.recovered = true;
        });
    });
    ui.click(&list::row_key(id));
    ui
}

#[test]
fn agent_chat_header_omits_redundant_close_and_options_actions() {
    for status in [
        Status::Planning,
        Status::Running,
        Status::Gate,
        Status::Done,
        Status::Failed,
    ] {
        let mut ui = open_with_status("tito", status);
        assert!(ui.shows("drawer"));
        assert!(ui.shows(drawer::CLOSE_KEY));
        assert!(!ui.shows("drawer-manual-close"));
        assert!(!ui.shows("drawer-options"));
        assert!(!ui.shows("drawer-options-action"));

        ui.click(drawer::CLOSE_KEY);
        assert_eq!(ui.state().nav.drawer, None);
    }
}

#[test]
fn escape_closes_agent_chat_drawer_directly() {
    let mut ui = open_with_status("milo", Status::Running);
    assert!(ui.shows("drawer"));
    assert!(ui.shows(drawer::CLOSE_KEY));
    assert!(!ui.shows("drawer-options"));

    ui.escape();
    assert_eq!(ui.state().nav.drawer, None);
}

#[test]
fn agent_chat_header_keeps_browser_pill_and_close_button() {
    let ui = opened("nico");
    assert!(ui.shows("drawer"));
    assert!(ui.shows(drawer::CLOSE_KEY));
    assert!(ui.shows(&list::browser_key("nico")));
    assert!(!ui.shows("drawer-manual-close"));
    assert!(!ui.shows("drawer-options"));
}
