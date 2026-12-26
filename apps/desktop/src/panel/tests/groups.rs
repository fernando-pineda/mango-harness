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

fn open_new_group(ui: &mut Harness) {
    assert!(!ui.shows("agents-new-group"));
    ui.update(|s| {
        let default_project = s
            .client
            .state()
            .settings
            .projects
            .first()
            .map(|p| p.id.clone());
        s.panel.group_modal.open_new(None, default_project);
    });
}

#[test]
fn the_group_modal_requires_a_group_chief_to_create_a_group() {
    let mut ui = Harness::new(|_| ());
    open_new_group(&mut ui);
    assert!(ui.shows("group-modal"));
    assert!(!ui.shows("group-member-milo"));
    assert!(ui.shows("group-member-reviewer"));
    ui.click("group-modal-name");
    ui.type_text("Mango Harness");
    ui.click("group-modal-rules");
    ui.type_text("Coordinate releases");
    ui.click("group-modal-save");
    assert!(ui.sent().is_empty());
    assert!(ui.shows("group-modal"));
    assert_eq!(toast(&ui), texts::NEEDS_GROUP_CHIEF.get(Lang::En));
    ui.click("group-member-reviewer");
    assert!(ui.shows("group-chief-reviewer"));
    ui.click("group-chief-reviewer");
    assert_eq!(
        ui.state().panel.group_modal.chief.as_deref(),
        Some("reviewer")
    );
    ui.click("group-modal-save");
    assert!(!ui.shows("group-modal"));
    let [
        Command::Agents(AgentCommand::UpsertGroup {
            id,
            name,
            rules,
            members,
            chief,
            project,
            ..
        }),
    ] = ui.sent()
    else {
        panic!("not a group save: {:?}", ui.sent());
    };
    assert_eq!(id, &None);
    assert_eq!(name, "Mango Harness");
    assert_eq!(rules.as_deref(), Some("Coordinate releases"));
    assert!(members.iter().any(|member| member == "reviewer"));
    assert_eq!(chief.as_deref(), Some("reviewer"));
    assert!(project.is_some());
}

#[test]
fn clicking_inside_the_group_modal_keeps_it_open_and_scrim_closes_it() {
    let mut ui = Harness::new(|_| ());
    open_new_group(&mut ui);
    assert!(ui.shows("group-modal"));

    let [x, y, w, h] =
        ui.0.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("group-modal"))
            .unwrap()
            .rect;
    ui.click_at(x + 12.0, y + 12.0);
    assert!(ui.shows("group-modal"));
    ui.click_at(x + w - 20.0, y + h / 2.0);
    assert!(ui.shows("group-modal"));

    ui.click_at(x - 40.0, y + h / 2.0);
    assert!(!ui.shows("group-modal"));
}

#[test]
fn group_modal_project_selector_persists_choice() {
    let mut ui = Harness::new(|_| ());
    open_new_group(&mut ui);
    assert!(ui.shows("group-modal-project"));
    let second = ui
        .state()
        .client
        .state()
        .settings
        .projects
        .get(1)
        .unwrap()
        .id
        .clone();
    ui.click("group-modal-project");
    ui.click(&format!("group-modal-project-{second}"));
    assert!(ui.shows("group-modal"));
    assert_eq!(
        ui.state().panel.group_modal.project.as_deref(),
        Some(second.as_str())
    );
    ui.click("group-modal-name");
    ui.type_text("Medstone Crew");
    ui.click("group-member-reviewer");
    ui.click("group-chief-reviewer");
    ui.click("group-modal-save");
    let [Command::Agents(AgentCommand::UpsertGroup { project, .. })] = ui.sent() else {
        panic!("not a group save: {:?}", ui.sent());
    };
    assert_eq!(project.as_deref(), Some(second.as_str()));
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
        &["milo", "sora", "beto", "nori", "reviewer"],
        Some("milo"),
    );
    ui.update(|s| {
        s.edit_offline(|state| {
            for agent in &mut state.agents.agents {
                if ["milo", "sora", "beto", "nori"].contains(&agent.id.as_str()) {
                    agent.group = Some("release-crew".into());
                }
            }
        });
    });
    assert!(!ui.shows(&list::row_key("sora")));
    assert!(!ui.shows(&list::row_key("beto")));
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
    for agent in ["milo", "sora", "beto", "nori"] {
        assert!(ui.shows(&list::row_key(agent)), "{agent}");
    }
    assert!(!ui.shows(&list::row_key("duna")));
    assert!(!ui.shows(&list::row_key("rolo")));
    assert!(!ui.shows("agent-subs-milo"));
    assert!(!ui.shows("agent-children-milo"));
    let expanded = shown_texts(&ui);
    for part in [
        "Milo is running",
        "Android release build",
        "Query index optimization",
    ] {
        assert!(
            expanded.iter().any(|text| text.contains(part)),
            "{part}: {expanded:?}"
        );
    }
    assert!(ui.state().panel.expanded_groups.contains("release-crew"));
    ui.click("agents-search");
    ui.type_text("duna");
    assert!(!ui.shows("group-row-release-crew"));
    ui.click("agents-search-clear-empty");
    assert!(ui.shows("group-row-release-crew"));
    ui.click("group-expand-release-crew");
    assert!(!ui.shows("group-agents-release-crew"));
    assert!(!ui.shows(&list::row_key("sora")));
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
            paco.group = Some("release-crew".into());
            paco.status = Status::Running;
            paco.archived = false;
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

#[test]
fn a_loose_agent_sharing_a_group_recipe_stays_outside_the_group() {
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
            paco.group = None;
            paco.status = Status::Running;
            paco.archived = false;
            paco.finished_at = None;
        });
    });
    assert!(ui.shows(&list::row_key("paco")));
    assert!(!ui.shows("group-expand-release-crew"));
    assert!(!ui.shows("group-agents-release-crew"));
}

#[test]
fn group_chat_renders_inline_file_media_and_audio_attachments() {
    let png = include_bytes!("../assets/rls.png");
    let img_path = "/home/demo/mockups/group-sheet.png";
    let ui = Harness::new(|s| {
        s.shell.attachments.stage_demo(img_path, png.to_vec());
        s.edit_offline(|state| {
            let group = state
                .agents
                .groups
                .iter_mut()
                .find(|g| g.id == "release-crew")
                .unwrap();
            group.messages.push(mh_protocol::agents::GroupMessage {
                id: "gm-media".into(),
                sender: mh_protocol::agents::GroupSender::Chief,
                text: format!("Creative sheet:\n![](file://{img_path})"),
                at: 1,
                attachments: vec![mh_protocol::chat::Attachment {
                    id: "g-audio.mp3".into(),
                    kind: mh_protocol::chat::AttachmentKind::File,
                    name: "sync-recap.mp3".into(),
                    mime: "audio/mpeg".into(),
                    size: 120_000,
                    path: "/v1/chat/attachments/g-audio.mp3".into(),
                }],
                error: None,
                scheduled_run: None,
            });
        });
        s.nav.active_chat = crate::app::ActiveChat::Group("release-crew".into());
    });
    let texts = shown_texts(&ui);
    assert!(!texts.iter().any(|t| t.contains("file://")));
    assert!(ui.shows("chat-audio-g-audio.mp3"));
    assert!(ui.0.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|k| k.starts_with("chat-file-img-"))
    }));
}
