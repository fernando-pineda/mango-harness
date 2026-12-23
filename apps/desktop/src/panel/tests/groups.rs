use super::*;
use crate::panel::texts;
use crate::shell::texts as shell_texts;

fn toast(ui: &Harness) -> String {
    ui.state()
        .toasts
        .last()
        .map(|toast| toast.text.clone())
        .unwrap_or_default()
}

fn shown_texts(ui: &Harness) -> Vec<String> {
    ui.0.elements()
        .into_iter()
        .filter_map(|element| element.text.or(element.label))
        .collect()
}

fn click_rect(ui: &mut Harness, key: &str) {
    let [x, y, w, h] =
        ui.0.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is not on screen"))
            .rect;
    ui.click_at(x + w / 2.0, y + h / 2.0);
}

fn with_group_members(ui: &mut Harness, id: &str, members: &[&str], chief: Option<&str>) {
    ui.update(|s| {
        s.edit_offline(|state| {
            let group = state
                .agents
                .groups
                .iter_mut()
                .find(|group| group.id == id)
                .unwrap();
            group.members = members.iter().map(|member| (*member).to_owned()).collect();
            group.chief = chief.map(str::to_owned);
        });
    });
}

#[test]
fn the_group_modal_requires_a_group_chief_to_create_a_group() {
    let mut ui = Harness::new(|_| ());
    ui.click("agents-new-group");
    assert!(ui.shows("group-modal"));
    ui.click("group-modal-name");
    ui.type_text("Mango Harness");
    ui.click("group-modal-save");
    assert!(ui.sent().is_empty());
    assert!(ui.shows("group-modal"));
    assert_eq!(toast(&ui), texts::NEEDS_GROUP_CHIEF.get(Lang::En));
    ui.click("group-member-milo");
    assert!(ui.shows("group-chief-milo"));
    ui.click("group-chief-milo");
    assert_eq!(ui.state().panel.group_modal.chief.as_deref(), Some("milo"));
    ui.click("group-modal-save");
    assert!(!ui.shows("group-modal"));
    let [
        Command::Agents(AgentCommand::UpsertGroup {
            id,
            name,
            members,
            chief,
        }),
    ] = ui.sent()
    else {
        panic!("not a group save: {:?}", ui.sent());
    };
    assert_eq!(id, &None);
    assert_eq!(name, "Mango Harness");
    assert!(members.iter().any(|member| member == "milo"));
    assert_eq!(chief.as_deref(), Some("milo"));
}

#[test]
fn editing_a_group_whose_chief_left_needs_another_chief() {
    let mut ui = Harness::new(|_| ());
    ui.update(|s| {
        let group = s
            .client
            .state()
            .agents
            .groups
            .iter()
            .find(|group| group.id == "release-crew")
            .unwrap()
            .clone();
        s.panel.group_modal.open_edit(&group);
    });
    assert_eq!(
        ui.state().panel.group_modal.chief.as_deref(),
        Some("reviewer")
    );
    click_rect(&mut ui, "group-member-reviewer");
    assert_eq!(ui.state().panel.group_modal.chief, None);
    ui.click("group-modal-save");
    assert!(ui.sent().is_empty());
    assert_eq!(toast(&ui), texts::NEEDS_GROUP_CHIEF.get(Lang::En));
    click_rect(&mut ui, "group-member-reviewer");
    click_rect(&mut ui, "group-chief-docs-writer");
    ui.click("group-modal-save");
    let [
        Command::Agents(AgentCommand::UpsertGroup {
            id, chief, members, ..
        }),
    ] = ui.sent()
    else {
        panic!("not a group save: {:?}", ui.sent());
    };
    assert_eq!(id.as_deref(), Some("release-crew"));
    assert_eq!(chief.as_deref(), Some("docs-writer"));
    assert!(members.iter().any(|member| member == "docs-writer"));
}

#[test]
fn a_group_row_and_its_chat_show_the_group_chief_or_its_absence() {
    let mut ui = Harness::new(|_| ());
    assert!(ui.labels().contains("Group Chief · Reviewer"));
    ui.click("group-row-release-crew");
    assert!(ui.labels().contains("Group Chief · Reviewer"));
    assert!(ui.shows("group-composer-input"));

    with_group_members(&mut ui, "release-crew", &["reviewer", "docs-writer"], None);
    let shown = shown_texts(&ui);
    assert!(shown.iter().any(|text| text.contains("No Group Chief")));
    assert!(
        shown
            .iter()
            .any(|text| text.contains(shell_texts::NO_GROUP_CHIEF_HINT.get(Lang::En)))
    );
    ui.click("group-back-to-chief");
    assert!(ui.labels().contains("No Group Chief"));
}

#[test]
fn group_agents_live_inside_the_expanded_group_not_as_loose_rows() {
    let mut ui = Harness::new(|_| ());
    with_group_members(
        &mut ui,
        "release-crew",
        &["milo", "tito", "brisa", "nori", "reviewer"],
        Some("milo"),
    );
    assert!(!ui.shows(&list::row_key("tito")));
    assert!(!ui.shows(&list::row_key("brisa")));
    assert!(!ui.shows(&list::row_key("nori")));
    assert!(!ui.shows(&list::row_key("milo")));
    assert!(ui.shows("group-expand-release-crew"));
    let shown = shown_texts(&ui);
    assert!(shown.iter().any(|text| text.contains("Milo is running")));
    ui.click("group-expand-release-crew");
    assert!(matches!(
        ui.state().nav.active_chat,
        crate::app::ActiveChat::Chief
    ));
    assert!(ui.shows("group-agents-release-crew"));
    for agent in ["milo", "tito", "brisa", "nori"] {
        assert!(ui.shows(&list::row_key(agent)), "{agent}");
    }
    let expanded = shown_texts(&ui);
    for part in ["PR #219", "Gate", "img ready", "Milo is running"] {
        assert!(
            expanded.iter().any(|text| text.contains(part)),
            "{part}: {expanded:?}"
        );
    }
    assert!(ui.state().panel.expanded_groups.contains("release-crew"));
    ui.click("group-expand-release-crew");
    assert!(!ui.shows("group-agents-release-crew"));
    assert!(!ui.shows(&list::row_key("tito")));
}

#[test]
fn a_saved_member_deployed_later_shows_working_inside_its_group() {
    let mut ui = Harness::new(|_| ());
    ui.update(|s| {
        s.edit_offline(|state| {
            let paco = state
                .agents
                .agents
                .iter_mut()
                .find(|agent| agent.id == "paco")
                .unwrap();
            paco.profile_id = Some("reviewer".into());
            paco.status = Status::Running;
            paco.finished_at = None;
            paco.activity = Some(mh_protocol::chat::ChiefActivity {
                kind: mh_protocol::chat::ActivityKind::Editing,
                target: Some("mango-harness.rs".into()),
            });
        });
    });
    assert!(!ui.shows(&list::row_key("paco")));
    ui.click("group-expand-release-crew");
    assert!(ui.shows(&list::row_key("paco")));
    let shown = shown_texts(&ui);
    assert!(
        shown
            .iter()
            .any(|text| text.contains("Paco is editing mango-harness.rs")),
        "{shown:?}"
    );
    ui.click(&list::row_key("paco"));
    assert_eq!(inspected(&ui), Some("paco"));
}
