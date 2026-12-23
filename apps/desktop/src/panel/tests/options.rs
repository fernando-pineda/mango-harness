use super::*;
use crate::panel::options::{ACTION_KEY, CANCEL_KEY, CONFIRM_KEY, MENU_KEY};

fn with_menu(id: &str, status: Status) -> Harness {
    let mut ui = Harness::new(|s| {
        s.edit_offline(|state| {
            let target = agent(&mut state.agents, id);
            target.status = status;
            target.archived = false;
            target.recovered = true;
        });
    });
    ui.click(&list::row_key(id));
    ui.click(MENU_KEY);
    ui
}

fn told(ui: &Harness) -> Option<&str> {
    ui.state().toasts.last().map(|toast| toast.text.as_str())
}

#[test]
fn a_working_agent_is_stopped_from_its_menu() {
    for status in [Status::Planning, Status::Running] {
        let mut ui = with_menu("milo", status);
        ui.click(ACTION_KEY);
        let stop = AgentCommand::Stop {
            agent: "milo".into(),
        };
        assert_eq!(ui.sent(), [Command::Agents(stop)]);
        assert_eq!(told(&ui), None);
        assert_eq!(inspected(&ui), Some("milo"));
        assert!(!ui.shows(ACTION_KEY));
    }
}

#[test]
fn removing_an_agent_asks_first_and_says_what_stays() {
    for status in [Status::Gate, Status::Done, Status::Failed] {
        let mut ui = with_menu("tito", status);
        ui.click(ACTION_KEY);
        assert!(ui.sent().is_empty());
        let labels = ui.labels();
        assert!(labels.contains("Remove Tito?"));
        assert!(labels.contains("Its worktree is deleted. Its branch stays"));
        ui.click(CANCEL_KEY);
        assert!(ui.sent().is_empty() && !ui.shows(CONFIRM_KEY));

        ui.click(MENU_KEY);
        ui.click(ACTION_KEY);
        ui.click(CONFIRM_KEY);
        let dismiss = AgentCommand::Dismiss {
            agent: "tito".into(),
        };
        assert_eq!(ui.sent(), [Command::Agents(dismiss)]);
        assert_eq!(told(&ui), Some("Removing Tito. Its branch stays."));
        assert_eq!(ui.state().nav.drawer, None);
    }
}

#[test]
fn an_agent_that_starts_again_is_not_removed_by_an_open_question() {
    let mut ui = with_menu("tito", Status::Done);
    ui.click(ACTION_KEY);
    assert!(ui.shows(CONFIRM_KEY));
    ui.update(|s| {
        s.edit_offline(|state| agent(&mut state.agents, "tito").status = Status::Running);
    });
    assert!(!ui.shows(CONFIRM_KEY));
    ui.click(ACTION_KEY);
    let stop = AgentCommand::Stop {
        agent: "tito".into(),
    };
    assert_eq!(ui.sent(), [Command::Agents(stop)]);
}

#[test]
fn escape_closes_the_menu_and_then_the_drawer() {
    let mut ui = with_menu("milo", Status::Running);
    ui.escape();
    assert!(!ui.shows(ACTION_KEY));
    assert_eq!(ui.focused().as_deref(), Some(MENU_KEY));
    ui.escape();
    assert_eq!(ui.state().nav.drawer, None);
}

#[test]
fn removing_an_agent_says_that_its_subagents_go_too() {
    let mut ui = with_menu("tito", Status::Done);
    ui.click(ACTION_KEY);
    assert!(!ui.labels().contains("This also removes"));

    let mut ui = with_menu("sora", Status::Done);
    ui.click(ACTION_KEY);
    assert!(ui.labels().contains("This also removes 1 subagent."));
}

#[test]
fn a_subagent_has_no_menu_of_its_own() {
    let mut ui = opened("milo");
    assert!(ui.shows(MENU_KEY));
    ui.update(|s| s.nav.drawer = Some(Drawer::Inspector("duna".into())));
    assert!(ui.shows("drawer") && !ui.shows(MENU_KEY));
}
