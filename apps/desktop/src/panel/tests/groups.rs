use super::*;

#[test]
fn deployed_agents_tab_never_renders_legacy_agent_groups() {
    let ui = Harness::new(|s| {
        s.edit_offline(|state| {
            state.agents.groups.push(mh_protocol::agents::Group {
                id: "legacy-crew".into(),
                name: "Legacy crew".into(),
                members: vec!["milo".into()],
                chief: Some("milo".into()),
                rules: String::new(),
                project: Some("kinal-web".into()),
                is_bot_group: false,
                notifications: true,
                pinned: false,
                created_at: 1,
                updated_at: 1,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
            });
            agent(&mut state.agents, "milo").group = Some("legacy-crew".into());
        });
    });

    assert!(!ui.shows("group-row-legacy-crew"));
    assert!(!ui.labels().contains("Legacy crew"));
    // Deployed agents remain visible directly in Deployed agents even if a legacy group field exists.
    assert!(ui.shows(&list::row_key("milo")));
}
